//! Relays that refuse a question, or hang up before the answer is complete:
//! what they had for the user must still arrive at a later sync.

mod common;

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::*;
use futures::{SinkExt, StreamExt};
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::{Error, Kremvax, Paths, ProfileUpdate, ScanOptions, lookup_profile};
use nostr_sdk::prelude::*;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

/// Which questions to refuse.
type Refuses = fn(&Filter) -> bool;

/// Refuses some questions, for as long as it is told to, and counts all of
/// them.
#[derive(Debug, Clone, Default)]
struct Doorman {
    rule: Arc<Mutex<Option<(MachineReadablePrefix, Refuses)>>>,
    asked: Arc<AtomicUsize>,
}

impl Doorman {
    fn refuse(&self, prefix: MachineReadablePrefix, which: Refuses) {
        *self.rule.lock().unwrap() = Some((prefix, which));
    }

    fn relent(&self) {
        *self.rule.lock().unwrap() = None;
    }

    /// Questions asked since the last time.
    fn asked(&self) -> usize {
        self.asked.swap(0, Ordering::SeqCst)
    }
}

impl QueryPolicy for Doorman {
    fn admit_query<'a>(
        &'a self,
        query: &'a mut Filter,
        _addr: &'a SocketAddr,
    ) -> Pin<Box<dyn Future<Output = QueryPolicyResult> + Send + 'a>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let rule = self.rule.lock().unwrap().clone();
        let refusal = rule.filter(|(_, which)| which(query));
        Box::pin(async move {
            match refusal {
                Some((prefix, _)) => QueryPolicyResult::reject(prefix, "not now"),
                None => QueryPolicyResult::Accept,
            }
        })
    }
}

fn for_replies(filter: &Filter) -> bool {
    filter
        .generic_tags
        .contains_key(&SingleLetterTag::UPPERCASE_E)
}

fn for_groups(filter: &Filter) -> bool {
    filter
        .generic_tags
        .contains_key(&SingleLetterTag::UPPERCASE_I)
}

fn everything(_: &Filter) -> bool {
    true
}

async fn guarded() -> (LocalRelay, RelayUrl, Doorman) {
    let doorman = Doorman::default();
    let relay = LocalRelay::builder().query_policy(doorman.clone()).build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    (relay, url, doorman)
}

async fn add(relay: &LocalRelay, events: &[&Event]) {
    for event in events {
        relay.add_event((*event).clone()).await.unwrap();
    }
}

async fn bodies(k: &Kremvax, post: &Event) -> Vec<String> {
    shape(&k.thread(&post.id).await.unwrap().posts)
}

/// Two threads: the first with a reply from an hour ago, so that syncs ask
/// about it from then on, and the second with an older reply.
fn two_threads(keys: &Keys) -> [Event; 4] {
    let one = aged(thread(&lisp(), "One", "One"), keys, 5 * DAY);
    let late = aged(reply(&one, &one, "Late", None, None).unwrap(), keys, HOUR);
    let two = aged(thread(&lisp(), "Two", "Two"), keys, 3 * HOUR);
    let early = aged(
        reply(&two, &two, "Early", None, None).unwrap(),
        keys,
        2 * HOUR,
    );
    [one, late, two, early]
}

/// A relay that says "slow down" is left alone for the rest of the sync,
/// and asked everything again at the next one.
#[tokio::test]
async fn a_relay_that_says_slow_down_is_asked_again_later() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let [one, late, two, early] = two_threads(&Keys::generate());
    add(&relay, &[&one, &late]).await;
    sync(&k).await;
    add(&relay, &[&two, &early]).await;
    doorman.asked();

    doorman.refuse(MachineReadablePrefix::RateLimited, for_replies);
    let report = sync(&k).await;
    assert_eq!(
        report.relays[0].problems,
        ["asked Kremvax to slow down (not now); the rest will be asked for next time"]
    );
    // For new threads, and for their replies.
    assert_eq!(doorman.asked(), 2);
    assert_eq!(bodies(&k, &two).await.len(), 1);

    doorman.relent();
    let report = sync(&k).await;
    assert!(report.relays[0].problems.is_empty());
    assert_eq!(bodies(&k, &two).await.len(), 2, "the reply arrives");
}

/// A relay that refuses one kind of question is still asked the others. It
/// is said once, however many it refuses, and none is taken for answered.
#[tokio::test]
async fn one_refused_question_does_not_stop_the_others() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let other = kremvax_client::GroupName::parse("comp.lang.rust").unwrap();
    k.subscribe(&other).unwrap();
    let keys = Keys::generate();
    let [one, late, two, early] = two_threads(&keys);
    let elsewhere = aged(thread(&other, "Rust", "Rust"), &keys, DAY);
    add(&relay, &[&one, &late, &elsewhere]).await;
    sync(&k).await;
    add(&relay, &[&two, &early]).await;
    let to_me = k.post_thread(&lisp(), "Mine", "Mine").await.unwrap();

    doorman.refuse(MachineReadablePrefix::Restricted, for_replies);
    let answer = aged(
        reply(&to_me, &to_me, "Yes", None, None).unwrap(),
        &keys,
        HOUR,
    );
    add(&relay, &[&answer]).await;
    let report = sync(&k).await;
    assert_eq!(
        report.relays[0].problems,
        ["refused a question (restricted: not now); it will be asked again"]
    );
    assert_eq!(report.replies, [answer.id], "found by asking who it is to");

    doorman.relent();
    sync(&k).await;
    assert_eq!(bodies(&k, &two).await.len(), 2, "the reply arrives");
}

/// In a scan too, a refused question is asked again from the same time.
#[tokio::test]
async fn a_refused_scan_finds_the_groups_later() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = Kremvax::init(Paths::in_dir(dir.path()), &[url])
        .await
        .unwrap();
    let t = aged(thread(&lisp(), "One", "One"), &Keys::generate(), DAY);
    add(&relay, &[&t]).await;
    let opts = ScanOptions {
        timeout: opts().timeout,
        ..ScanOptions::default()
    };
    doorman.refuse(MachineReadablePrefix::RateLimited, everything);
    let report = k.scan_with(None, &opts).await.unwrap();
    assert_eq!(report.relays[0].problems.len(), 1);
    assert_eq!(doorman.asked(), 1);
    doorman.relent();
    assert_eq!(k.scan_with(None, &opts).await.unwrap().new_events(), 1);
}

/// After a key is imported, its profile and trust list can't change until
/// a relay has said what they are. "Slow down" doesn't say it.
#[tokio::test]
async fn a_refusal_is_not_an_empty_profile() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let keys = Keys::generate();
    let profile = Metadata::new().name("alice").about("Lisp since 1985.");
    let profile = aged(
        EventBuilder::new(Kind::Metadata, profile.as_json()),
        &keys,
        DAY,
    );
    add(&relay, &[&profile]).await;
    doorman.refuse(MachineReadablePrefix::RateLimited, everything);

    let timeout = opts().timeout;
    let relays = [url];
    let found = lookup_profile(&relays, keys.public_key(), timeout).await;
    assert!(matches!(&found, Err(Error::Relay(why)) if why.contains("not now")));

    let Ok(nsec) = keys.secret_key().to_bech32();
    let k = Kremvax::import(Paths::in_dir(dir.path()), &nsec, &relays)
        .await
        .unwrap();
    sync(&k).await;
    let change = ProfileUpdate {
        name: Some("alice2".into()),
        ..ProfileUpdate::default()
    };
    assert!(matches!(
        k.set_profile(&change).await,
        Err(Error::OwnEventsNotFetched)
    ));

    doorman.relent();
    let found = lookup_profile(&relays, keys.public_key(), timeout).await;
    assert_eq!(found.unwrap().unwrap().name.as_deref(), Some("alice"));
    sync(&k).await;
    k.set_profile(&change).await.unwrap();
    let after = k.profile(&k.public_key()).await.unwrap().unwrap();
    assert_eq!(after.about.as_deref(), Some("Lisp since 1985."));
}

/// Stand between Kremvax and `relay`. The first connection is cut after
/// `events` events; later ones aren't. Returns the address to use, and how
/// many questions the first one got.
async fn cut_after(relay: &RelayUrl, events: usize) -> (RelayUrl, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (relay, asked) = (relay.to_string(), Arc::new(AtomicUsize::new(0)));
    let count = asked.clone();
    tokio::spawn(async move {
        let mut left = Some(events);
        while let Ok((stream, _)) = listener.accept().await {
            let mut client = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut server, _) = tokio_tungstenite::connect_async(&relay).await.unwrap();
            let mut left = left.take();
            loop {
                tokio::select! {
                    Some(Ok(message)) = client.next() => {
                        if left.is_some() && message.to_string().starts_with("[\"REQ\"") {
                            count.fetch_add(1, Ordering::SeqCst);
                        }
                        if message.is_close() || server.send(message).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(message)) = server.next() => {
                        if message.is_text() && message.to_string().starts_with("[\"EVENT\"") {
                            match &mut left {
                                Some(0) => break,
                                Some(n) => *n -= 1,
                                None => {}
                            }
                        }
                        if matches!(message, Message::Text(_))
                            && client.send(message).await.is_err()
                        {
                            break;
                        }
                    }
                    else => break,
                }
            }
        }
    });
    (RelayUrl::parse(&url).unwrap(), asked)
}

/// Relays send the newest first. When one hangs up after a few, the older
/// ones are asked for again.
#[tokio::test]
async fn a_relay_that_hangs_up_is_asked_for_the_rest_later() {
    let relay = MockRelay::run().await.unwrap();
    let keys = Keys::generate();
    for n in 1..=5 {
        let t = aged(thread(&lisp(), &format!("T{n}"), "Hello"), &keys, n * DAY);
        relay.add_event(t).await.unwrap();
    }
    let (url, asked) = cut_after(&relay.url().await, 2).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let report = sync(&k).await;
    assert_eq!(
        report.relays[0].problems,
        ["hung up before it was done; the rest will be asked for next time"]
    );
    assert_eq!(asked.load(Ordering::SeqCst), 1, "and asked nothing more");
    let counted = report.relays[0].traffic.total();
    assert_eq!((counted.count, counted.failed, counted.items), (1, 1, 2));
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 2);

    let report = sync(&k).await;
    assert!(report.relays[0].problems.is_empty());
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 5);
}

/// The other relays aren't held up by one that refuses.
#[tokio::test]
async fn the_other_relays_are_asked_all_the_same() {
    let (_busy, busy_url, doorman) = guarded().await;
    doorman.refuse(MachineReadablePrefix::RateLimited, for_groups);
    let good = MockRelay::run().await.unwrap();
    let keys = Keys::generate();
    let [one, late, ..] = two_threads(&keys);
    for event in [&one, &late] {
        good.add_event(event.clone()).await.unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[busy_url, good.url().await]).await;
    let report = sync(&k).await;
    assert_eq!(report.relays[0].problems.len(), 1);
    assert!(report.relays[1].problems.is_empty());
    assert_eq!(bodies(&k, &one).await.len(), 2);
}
