//! Traffic statistics, checked against a second count: a go-between that
//! sits between Kremvax and rust-nostr's in-process relay and writes down
//! every message, as `tools/relay-proxy.py` does.

mod common;

use std::collections::BTreeMap;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use common::*;
use futures::{SinkExt, StreamExt};
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::traffic::{Question, Step, Tally, Traffic};
use kremvax_client::{GroupName, Kremvax, Paths, RelayReport, ScanOptions};
use nostr_sdk::prelude::*;
use tempfile::TempDir;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// `["CLOSE","…"]`, with an id of 32 letters. The last one of a connection
/// may or may not get out before Kremvax hangs up.
const CLOSE: u64 = 44;

/// What the go-between saw.
#[derive(Debug, Default)]
struct Seen {
    connections: usize,
    up: Vec<String>,
    down: Vec<String>,
}

type Log = Arc<Mutex<Seen>>;

/// Stand between Kremvax and `relay`. Returns the address to use instead of
/// the relay's, and what goes by.
async fn between(relay: &RelayUrl) -> (RelayUrl, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (relay, log) = (relay.to_string(), Log::default());
    let seen = log.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (relay, seen) = (relay.clone(), seen.clone());
            tokio::spawn(async move {
                let client = tokio_tungstenite::accept_async(stream).await.unwrap();
                let (server, _) = tokio_tungstenite::connect_async(relay).await.unwrap();
                seen.lock().unwrap().connections += 1;
                pass_on(client, server, seen).await;
            });
        }
    });
    (RelayUrl::parse(&url).unwrap(), log)
}

/// Pass text messages on, both ways, until either side hangs up.
async fn pass_on(
    client: WebSocketStream<TcpStream>,
    server: WebSocketStream<MaybeTlsStream<TcpStream>>,
    seen: Log,
) {
    let (mut to_client, mut from_client) = client.split();
    let (mut to_server, mut from_server) = server.split();
    loop {
        tokio::select! {
            message = from_client.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    seen.lock().unwrap().up.push(text.to_string());
                    if to_server.send(Message::Text(text)).await.is_err() {
                        return;
                    }
                }
                Some(Ok(_)) => {}
                _ => return,
            },
            message = from_server.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    seen.lock().unwrap().down.push(text.to_string());
                    if to_client.send(Message::Text(text)).await.is_err() {
                        return;
                    }
                }
                Some(Ok(_)) => {}
                _ => return,
            },
        }
    }
}

/// Which kind of question a message is, told from its text alone.
fn kind_of(message: &str) -> Option<&'static str> {
    if !message.starts_with("[\"REQ\"") {
        return None;
    }
    let has = |part: &str| message.contains(part);
    Some(match () {
        _ if has("\"ids\":") => "posts_by_id",
        _ if has("\"kinds\":[0]") => "profiles",
        _ if has("\"kinds\":[30000]") => "trust_lists",
        _ if has("\"kinds\":[7]") => "likes",
        _ if has("\"kinds\":[5]") => "deletions",
        _ if has("\"#I\":") => "threads",
        _ if has("\"#E\":") => "replies",
        _ if has("\"#p\":") || has("\"#P\":") => "replies_to_you",
        _ if has("\"#t\":") => "under_name",
        _ if has("\"#K\":") => "every_group",
        _ => "other",
    })
}

impl Seen {
    fn questions(&self) -> BTreeMap<&'static str, usize> {
        let mut out = BTreeMap::new();
        for kind in self.up.iter().filter_map(|m| kind_of(m)) {
            *out.entry(kind).or_default() += 1;
        }
        out
    }

    /// Every question, by kind and size: the ids of people come in any
    /// order, so the text can differ.
    fn asked(&self) -> Vec<(&'static str, usize)> {
        let kinds = self.up.iter().filter_map(|m| Some((kind_of(m)?, m.len())));
        let mut out: Vec<_> = kinds.collect();
        out.sort();
        out
    }
}

fn events(messages: &[String]) -> usize {
    let events = messages.iter().filter(|m| m.starts_with("[\"EVENT\""));
    events.count()
}

fn bytes(messages: &[String]) -> u64 {
    messages.iter().map(|m| m.len() as u64).sum()
}

/// Take what was seen since the last time.
fn take(log: &Log) -> Seen {
    std::mem::take(&mut log.lock().unwrap())
}

/// Check Kremvax's own count against what went by. Returns it.
fn agree(report: &RelayReport, seen: &Seen) -> Traffic {
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let traffic = &report.traffic;
    let total = traffic.total();
    assert_eq!(traffic.connections, seen.connections);
    let asked = traffic.asked.iter().filter(|(_, t)| t.count > 0);
    let asked: BTreeMap<_, _> = asked.map(|(q, t)| (q.as_str(), t.count)).collect();
    assert_eq!(asked, seen.questions());
    assert_eq!(total.count, seen.questions().values().sum::<usize>());
    assert_eq!(total.failed, 0);
    assert_eq!(total.items, events(&seen.down), "items sent back");
    assert_eq!(total.new, report.new);
    assert_eq!(traffic.sent.count, events(&seen.up), "items sent");
    assert_eq!(total.bytes_down, bytes(&seen.down), "bytes down");
    let up = bytes(&seen.up);
    assert!(
        total.bytes_up.abs_diff(up) <= CLOSE,
        "{} bytes up, and {up} went by",
        total.bytes_up
    );
    traffic.clone()
}

fn asked(traffic: &Traffic, question: Question) -> Tally {
    traffic.asked.get(&question).copied().unwrap_or_default()
}

fn group(name: &str) -> GroupName {
    GroupName::parse(name).unwrap()
}

/// A relay with a thread in each of `groups`, by `author`, with a reply by
/// someone else, a like, a deletion request and the author's profile.
async fn relay_with(groups: &[&str], author: &Keys) -> (LocalRelay, Vec<Event>) {
    let relay = LocalRelay::builder()
        .rate_limit(RateLimit {
            max_reqs: 500,
            notes_per_minute: 10_000,
        })
        .build();
    relay.run().await.unwrap();
    let other = Keys::generate();
    let name = Metadata::new().name("kay").as_json();
    let mut all = vec![aged(
        EventBuilder::new(Kind::Metadata, name),
        author,
        3 * DAY,
    )];
    let mut threads = Vec::new();
    for name in groups {
        let t = aged(thread(&group(name), "Hello", "First"), author, 2 * DAY);
        let r = aged(reply(&t, &t, "Second", None, None).unwrap(), &other, DAY);
        let gone = aged(reply(&t, &t, "Oops", None, None).unwrap(), &other, DAY);
        all.push(aged(like(&r, Some(&group(name)), None), author, DAY - HOUR));
        all.push(aged(
            EventBuilder::new(Kind::EventDeletion, "").tag(Tag::event(gone.id)),
            &other,
            DAY - HOUR,
        ));
        all.extend([t.clone(), r]);
        threads.push(t);
    }
    for event in all {
        relay.add_event(event).await.unwrap();
    }
    (relay, threads)
}

async fn reader(dir: &TempDir, relay: &RelayUrl, groups: &[&str]) -> Kremvax {
    let k = Kremvax::init(
        Paths::in_dir(dir.path().join("reader")),
        std::slice::from_ref(relay),
    )
    .await
    .unwrap();
    for name in groups {
        k.subscribe(&group(name)).unwrap();
    }
    k
}

/// First, quiet and sending syncs, a scan and a download: each counts what
/// went by, and nothing else.
#[tokio::test]
async fn kremvax_counts_what_went_by() {
    let author = Keys::generate();
    let groups = ["comp.lang.lisp", "comp.lang.rust", "sci.math"];
    let (relay, threads) = relay_with(&groups, &author).await;
    let (url, log) = between(&relay.url().await).await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &url, &groups[..2]).await;

    // The first sync brings two groups.
    let report = sync(&k).await;
    let t = agree(&report.relays[0], &take(&log));
    assert_eq!(asked(&t, Question::Threads).count, 2);
    assert_eq!(asked(&t, Question::Threads).new, 2);
    assert_eq!(asked(&t, Question::Replies).new, 2);
    assert_eq!(asked(&t, Question::Likes).new, 2);
    assert_eq!(asked(&t, Question::RepliesToYou).count, 2);
    assert_eq!(asked(&t, Question::Profiles).new, 1);
    assert!(report.took.all >= report.took.connecting + t.total().waited);

    // With nothing new, it asks as much, and the likes come again.
    let report = sync(&k).await;
    let t = agree(&report.relays[0], &take(&log));
    assert_eq!(t.total().new, 0);
    assert_eq!(asked(&t, Question::Likes).items, 2);
    assert_eq!(t.sent, Tally::default());

    // Sending is counted too, apart from the questions.
    let quiet = t.total().count;
    let told = k.post_reply(&threads[0].id, None, "Third").await.unwrap();
    k.like(&threads[1].id).await.unwrap();
    let report = sync(&k).await;
    assert_eq!(report.sent.len(), 2);
    let t = agree(&report.relays[0], &take(&log));
    assert_eq!((t.sent.count, t.sent.failed), (2, 0));
    assert!(t.sent.bytes_up > told.as_json().len() as u64);
    assert!(t.total().count >= quiet);

    // A scan of everything, which also looks under each name it found.
    let opts = ScanOptions {
        timeout: opts().timeout,
        ..ScanOptions::default()
    };
    let report = k.scan_with(None, &opts).await.unwrap();
    let t = agree(&report.relays[0], &take(&log));
    assert_eq!(asked(&t, Question::EveryGroup).count, 1);
    assert_eq!(asked(&t, Question::EveryGroup).new, 1);
    assert_eq!(asked(&t, Question::UnderName).count, 2);
    assert_eq!(asked(&t, Question::UnderName).new, 1);

    // A post someone linked to, with the rest of its thread.
    let late = aged(
        reply(&threads[2], &threads[2], "Late", None, None).unwrap(),
        &author,
        HOUR,
    );
    relay.add_event(late.clone()).await.unwrap();
    let downloaded = k.download_with(&late.id, &common::opts()).await.unwrap();
    let t = agree(&downloaded.relays[0], &take(&log));
    assert_eq!(asked(&t, Question::PostsById).new, 1);
}

/// In a scan, replies wait until the threads they are in were fetched, by
/// id. They still count as found under the name.
#[tokio::test]
async fn replies_count_for_the_question_that_found_them() {
    let author = Keys::generate();
    let (relay, _) = relay_with(&[], &author).await;
    let old = aged(thread(&group("sci.math"), "Old", "Old"), &author, 120 * DAY);
    let new = aged(reply(&old, &old, "New", None, None).unwrap(), &author, DAY);
    for event in [&old, &new] {
        relay.add_event(event.clone()).await.unwrap();
    }
    let (url, log) = between(&relay.url().await).await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &url, &[]).await;
    // It takes the reply, and not the thread, which is older.
    let opts = ScanOptions {
        first_limit: 1,
        ..ScanOptions::default()
    };
    let report = k.scan_with(Some(&group("sci")), &opts).await.unwrap();
    let t = agree(&report.relays[0], &take(&log));
    assert_eq!(asked(&t, Question::UnderName).new, 1);
    assert_eq!(asked(&t, Question::PostsById).new, 1);
}

/// Nothing is written until the user asks, and keeping statistics doesn't
/// make Kremvax ask relays for more.
#[tokio::test]
async fn statistics_are_kept_only_when_asked_for() {
    let author = Keys::generate();
    let groups = ["comp.lang.lisp"];
    let (relay, _) = relay_with(&groups, &author).await;
    let (url, log) = between(&relay.url().await).await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &url, &groups).await;
    sync(&k).await;
    take(&log);

    sync(&k).await;
    let without = take(&log).asked();
    assert!(!k.paths().traffic_db().exists());
    assert_eq!(k.traffic_kept_since().unwrap(), None);
    assert!(k.traffic(Step::Hour, 24).unwrap().relays.is_empty());
    assert!(!k.keep_traffic(false).unwrap());
    assert!(!k.paths().traffic_db().exists());

    assert!(k.keep_traffic(true).unwrap());
    assert!(!k.keep_traffic(true).unwrap());
    let report = sync(&k).await;
    assert_eq!(take(&log).asked(), without);
    k.scan(Some(&group("comp"))).await.unwrap();
    // Another program with the same identity sees the same, and adds to it.
    let same = Kremvax::open(k.paths().clone()).await.unwrap();
    sync(&same).await;

    let history = k.traffic(Step::Day, 2).unwrap();
    assert!(history.kept_since.is_some());
    assert_eq!(history.relays.len(), 1);
    assert_eq!(history.relays[0].relay, url.to_string());
    let total = &history.relays[0].total;
    assert_eq!((total.syncs, total.scans, total.downloads), (2, 1, 0));
    assert_eq!(total.traffic.connections, 3);
    let once = &report.relays[0].traffic;
    for question in [Question::Threads, Question::Likes, Question::Profiles] {
        let (one, all) = (asked(once, question), asked(&total.traffic, question));
        assert!(all.count >= 2 * one.count, "{question:?}");
        assert!(all.bytes_down >= 2 * one.bytes_down, "{question:?}");
    }

    // Once they are off, the ones there stay, until they are deleted.
    assert!(k.keep_traffic(false).unwrap());
    sync(&k).await;
    let history = k.traffic(Step::Day, 2).unwrap();
    assert_eq!(history.kept_since, None);
    assert_eq!(history.relays[0].total.syncs, 2);
    k.clear_traffic().unwrap();
    assert!(k.traffic(Step::Day, 2).unwrap().relays.is_empty());
}

/// A sync that could not reach a relay is one too, with no connection.
#[tokio::test]
async fn a_relay_that_is_down_has_syncs_without_connections() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    drop(listener);
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &RelayUrl::parse(&url).unwrap(), &["comp.lang.lisp"]).await;
    k.keep_traffic(true).unwrap();
    let report = sync(&k).await;
    assert_eq!(report.relays[0].traffic.connections, 0);
    assert_eq!(report.relays[0].traffic.total(), Tally::default());
    let history = k.traffic(Step::Hour, 2).unwrap();
    let total = &history.relays[0].total;
    assert_eq!((total.syncs, total.traffic.connections), (1, 0));
}

/// Refuses every question, for this reason.
#[derive(Debug)]
struct Refusing(MachineReadablePrefix);

impl QueryPolicy for Refusing {
    fn admit_query<'a>(
        &'a self,
        _query: &'a mut Filter,
        _addr: &'a SocketAddr,
    ) -> Pin<Box<dyn Future<Output = QueryPolicyResult> + Send + 'a>> {
        Box::pin(async { QueryPolicyResult::reject(self.0.clone(), "not now") })
    }
}

/// Refused questions count, and those that weren't asked because the relay
/// was busy don't.
#[tokio::test]
async fn refused_questions_are_counted() {
    for (prefix, asked) in [
        (MachineReadablePrefix::Restricted, 5),
        (MachineReadablePrefix::RateLimited, 1),
    ] {
        let relay = LocalRelay::builder().query_policy(Refusing(prefix)).build();
        relay.run().await.unwrap();
        let (url, log) = between(&relay.url().await).await;
        let dir = tempfile::tempdir().unwrap();
        let k = reader(&dir, &url, &["comp.lang.lisp"]).await;
        let report = sync(&k).await;
        let total = report.relays[0].traffic.total();
        assert_eq!(total.count, asked);
        assert_eq!(total.count, take(&log).asked().len());
        assert_eq!(total.failed, total.count);
        assert_eq!(total.items, 0);
        assert!(total.bytes_up > 0 && total.bytes_down > 0);
    }
}
