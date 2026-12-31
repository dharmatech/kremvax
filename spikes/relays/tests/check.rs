//! Checks against relays on this machine: rust-nostr's, which offers
//! negentropy, and a scripted one that misbehaves in ways real relays do.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use kremvax_client::{Kremvax, Paths};
use kremvax_core::{GroupName, reply, thread};
use kremvax_relays::ask::{self, Failure, How, Outcome, Waits};
use kremvax_relays::local::Local;
use kremvax_relays::report;
use kremvax_relays::results::Results;
use nostr_sdk::prelude::*;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const GROUP: &str = "comp.lang.lisp";

fn waits() -> Waits {
    Waits {
        answer: Duration::from_secs(2),
        negentropy: Duration::from_millis(300),
        between: (Duration::from_millis(1), Duration::from_millis(1)),
    }
}

fn group(name: &str) -> GroupName {
    GroupName::parse(name).unwrap()
}

/// `n` threads in [`GROUP`], a minute apart, the last an hour ago.
fn threads(keys: &Keys, n: usize) -> Vec<Event> {
    let start = Timestamp::now().as_secs() - 3_600 - 60 * n as u64;
    (0..n)
        .map(|i| {
            thread(&group(GROUP), &format!("Thread {i}"), "Hello")
                .custom_created_at(Timestamp::from(start + 60 * i as u64))
                .finalize(keys)
                .unwrap()
        })
        .collect()
}

async fn relay_with(events: &[Event]) -> LocalRelay {
    let relay = LocalRelay::builder()
        .rate_limit(RateLimit {
            max_reqs: 500,
            notes_per_minute: 100_000,
        })
        .build();
    relay.run().await.unwrap();
    for event in events {
        relay.add_event(event.clone()).await.unwrap();
    }
    relay
}

/// A Kremvax home that follows [`GROUP`] and has synced `events`.
async fn home(events: &[Event]) -> (TempDir, Paths, Kremvax) {
    let (dir, paths, k, _source) = home_and_source(events).await;
    (dir, paths, k)
}

/// The same, with the relay it syncs with.
async fn home_and_source(events: &[Event]) -> (TempDir, Paths, Kremvax, LocalRelay) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let source = relay_with(events).await;
    let url = source.url().await;
    let k = Kremvax::init(paths.clone(), &[url]).await.unwrap();
    k.subscribe(&group(GROUP)).unwrap();
    k.sync().await.unwrap();
    (dir, paths, k, source)
}

async fn check(url: &RelayUrl, local: &Local) -> Outcome {
    ask::check(url, local, true, &waits(), |_, _| {}).await
}

fn ids<'a>(events: impl IntoIterator<Item = &'a Event>) -> HashSet<EventId> {
    events.into_iter().map(|e| e.id).collect()
}

/// How the scripted relay behaves.
#[derive(Clone, Default)]
struct Script {
    events: Vec<Event>,
    /// Its answer to `NEG-OPEN`. `SUB` stands for the subscription id.
    negentropy: Option<Value>,
    /// The most posts it sends to one request, without saying so.
    cap: Option<usize>,
    /// Refuse requests, with this reason.
    closed: Option<&'static str>,
    /// Hang up after this many posts.
    drop_after: Option<usize>,
    /// Never say that the answer is complete.
    no_end: bool,
}

/// Run a scripted relay. Returns its URL and every message it receives.
async fn scripted(script: Script) -> (RelayUrl, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (script, log) = (script.clone(), log.clone());
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                while let Some(Ok(message)) = ws.next().await {
                    let Message::Text(text) = message else {
                        continue;
                    };
                    let message: Value = serde_json::from_str(&text).unwrap();
                    log.lock().unwrap().push(message.clone());
                    let sub = message[1].clone();
                    let mut out: Vec<Value> = Vec::new();
                    match message[0].as_str() {
                        Some("NEG-OPEN") => {
                            if let Some(answer) = &script.negentropy {
                                let answer = answer.to_string();
                                let answer = answer.replace("\"SUB\"", &sub.to_string());
                                out.push(serde_json::from_str(&answer).unwrap());
                            }
                        }
                        Some("REQ") => {
                            if let Some(why) = script.closed {
                                out.push(json!(["CLOSED", sub, why]));
                            } else {
                                let asked: HashSet<&str> = message[2]["ids"]
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect();
                                let has = script
                                    .events
                                    .iter()
                                    .filter(|e| asked.contains(e.id.to_hex().as_str()))
                                    .take(script.cap.unwrap_or(usize::MAX));
                                for (i, event) in has.enumerate() {
                                    if script.drop_after == Some(i) {
                                        return;
                                    }
                                    let event: Value =
                                        serde_json::from_str(&event.as_json()).unwrap();
                                    let line = json!(["EVENT", sub, event]).to_string();
                                    ws.send(Message::text(line)).await.unwrap();
                                }
                                if !script.no_end {
                                    out.push(json!(["EOSE", sub]));
                                }
                            }
                        }
                        _ => {}
                    }
                    for line in out {
                        ws.send(Message::text(line.to_string())).await.unwrap();
                    }
                }
            });
        }
    });
    (RelayUrl::parse(&url).unwrap(), seen)
}

/// What Primal's relay says, with negentropy switched off.
fn switched_off() -> Option<Value> {
    Some(json!(["NOTICE", "ERROR: bad msg: negentropy disabled"]))
}

fn count(seen: &Mutex<Vec<Value>>, what: &str) -> usize {
    seen.lock().unwrap().iter().filter(|m| m[0] == what).count()
}

#[tokio::test]
async fn negentropy_finds_what_each_side_lacks() {
    let keys = Keys::generate();
    let events = threads(&keys, 30);
    // We have all but the last two, and the relay all but the first three.
    let (_dir, paths, _k) = home(&events[..28]).await;
    let relay = relay_with(&events[3..]).await;
    let local = Local::load(&paths).unwrap();
    assert_eq!(local.posts.len(), 28);

    let outcome = check(&relay.url().await, &local).await;
    let answer = outcome.result.unwrap();
    assert_eq!(answer.how, How::Negentropy);
    assert_eq!(answer.lacks, ids(&events[..3]));
    assert_eq!(answer.extra, Some(ids(&events[28..])));
    assert_eq!((outcome.negentropy, outcome.questions), (Some(true), 1));
    assert!(outcome.bytes_down < 2_000, "{}", outcome.bytes_down);
    // It didn't hand over what the relay lacks, or fetch what we lack.
    let after = check(&relay.url().await, &local).await.result.unwrap();
    assert_eq!(after.lacks.len(), 3);
    assert_eq!(Local::load(&paths).unwrap().posts.len(), 28);
}

#[tokio::test]
async fn both_ways_agree() {
    let events = threads(&Keys::generate(), 40);
    let (_dir, paths, _k) = home(&events).await;
    let relay = relay_with(&events[5..]).await;
    let (local, url) = (Local::load(&paths).unwrap(), relay.url().await);
    let compared = check(&url, &local).await.result.unwrap();
    let listed = ask::check(&url, &local, false, &waits(), |_, _| {}).await;
    let listed = listed.result.unwrap();
    assert_eq!((compared.how, listed.how), (How::Negentropy, How::ById));
    assert_eq!(compared.lacks, listed.lacks);
    assert_eq!(listed.extra, None);
}

#[tokio::test]
async fn a_relay_without_negentropy_is_asked_by_id() {
    let events = threads(&Keys::generate(), 12);
    let (_dir, paths, _k) = home(&events).await;
    let local = Local::load(&paths).unwrap();
    // One that says so, one that says it oddly, and one that says nothing.
    for answer in [
        switched_off(),
        Some(json!([
            "NOTICE",
            "failed to parse envelope: unknown envelope label"
        ])),
        None,
    ] {
        let (url, seen) = scripted(Script {
            events: events.clone(),
            negentropy: answer,
            ..Script::default()
        })
        .await;
        let outcome = check(&url, &local).await;
        assert_eq!(outcome.negentropy, Some(false));
        let answer = outcome.result.unwrap();
        assert_eq!(answer.how, How::ById);
        assert!(answer.lacks.is_empty());
        // One comparison and one request, and never a post of ours.
        assert_eq!(outcome.questions, 2);
        assert_eq!((count(&seen, "NEG-OPEN"), count(&seen, "REQ")), (1, 1));
        assert_eq!(count(&seen, "EVENT"), 0);
    }
}

#[tokio::test]
async fn many_posts_go_in_batches_and_only_gaps_are_asked_again() {
    let events = threads(&Keys::generate(), 450);
    let (_dir, paths, _k) = home(&events).await;
    let local = Local::load(&paths).unwrap();
    assert_eq!(local.posts.len(), 450);
    let mut some = events.clone();
    some.remove(300);
    let (url, seen) = scripted(Script {
        events: some,
        negentropy: switched_off(),
        ..Script::default()
    })
    .await;
    let mut steps = Vec::new();
    let outcome = ask::check(&url, &local, false, &waits(), |n, of| steps.push((n, of))).await;
    assert_eq!(outcome.result.unwrap().lacks, ids([&events[300]]));
    assert_eq!(steps, [(1, 3), (2, 3), (3, 3), (1, 1)]);
    assert_eq!(ask::cost_by_id(&local.posts, &waits()).requests, 3);
    let seen = seen.lock().unwrap();
    let sizes: Vec<usize> = seen
        .iter()
        .filter(|m| m[0] == "REQ")
        .map(|m| m[2]["ids"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, [200, 200, 50, 1]);
    assert!(
        seen.iter()
            .filter(|m| m[0] == "REQ")
            .all(|m| m[2]["limit"] == 500)
    );
}

#[tokio::test]
async fn a_short_answer_does_not_make_posts_look_missing() {
    let events = threads(&Keys::generate(), 100);
    let (_dir, paths, _k) = home(&events).await;
    let local = Local::load(&paths).unwrap();
    let relay = |cap| {
        scripted(Script {
            events: events[1..].to_vec(),
            negentropy: switched_off(),
            cap: Some(cap),
            ..Script::default()
        })
    };
    let (url, _) = relay(40).await;
    let answer = check(&url, &local).await.result.unwrap();
    assert_eq!(answer.lacks, ids(&events[..1]));
    // One that sends hardly anything isn't asked forever.
    let (url, seen) = relay(5).await;
    let result = check(&url, &local).await.result;
    assert!(matches!(result, Err(Failure::Unfinished(_))), "{result:?}");
    assert_eq!(count(&seen, "REQ"), 5);
}

#[tokio::test]
async fn no_answer_is_not_the_same_as_missing_posts() {
    let events = threads(&Keys::generate(), 20);
    let (_dir, paths, _k) = home(&events).await;
    let local = Local::load(&paths).unwrap();
    let script = Script {
        events: events.clone(),
        negentropy: switched_off(),
        ..Script::default()
    };

    // It refuses: it isn't asked again.
    let (url, seen) = scripted(Script {
        closed: Some("rate-limited: slow down"),
        ..script.clone()
    })
    .await;
    let result = check(&url, &local).await.result;
    assert!(
        matches!(&result, Err(Failure::Refused(why)) if why.contains("slow down")),
        "{result:?}"
    );
    assert_eq!(count(&seen, "REQ"), 1);

    // It refuses the comparison, and isn't then asked for everything.
    let (url, seen) = scripted(Script {
        negentropy: Some(json!(["NEG-ERR", "SUB", "blocked: too many of these"])),
        ..script.clone()
    })
    .await;
    let outcome = check(&url, &local).await;
    assert!(matches!(outcome.result, Err(Failure::Refused(_))));
    assert_eq!((outcome.negentropy, count(&seen, "REQ")), (None, 0));

    // It hangs up halfway.
    let (url, _) = scripted(Script {
        drop_after: Some(10),
        ..script.clone()
    })
    .await;
    let result = check(&url, &local).await.result;
    assert!(matches!(result, Err(Failure::NotReached(_))), "{result:?}");

    // It never finishes.
    let (url, _) = scripted(Script {
        no_end: true,
        ..script
    })
    .await;
    let result = check(&url, &local).await.result;
    assert!(matches!(result, Err(Failure::Unfinished(_))), "{result:?}");

    // Nobody is there.
    let gone = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = RelayUrl::parse(&format!("ws://{}", gone.local_addr().unwrap())).unwrap();
    drop(gone);
    let result = check(&url, &local).await.result;
    assert!(matches!(result, Err(Failure::NotReached(_))), "{result:?}");
}

#[tokio::test]
async fn deleted_muted_and_one_word_posts_do_not_count() {
    let (ann, bob) = (Keys::generate(), Keys::generate());
    let mut events = threads(&ann, 3);
    let gone = events[1].clone();
    let deletion = EventBuilder::new(Kind::EventDeletion, "")
        .tags([Tag::parse(["e", &gone.id.to_hex()]).unwrap()])
        .finalize(&ann)
        .unwrap();
    let rude = reply(&events[0], &events[0], "Rude", None, None)
        .unwrap()
        .finalize(&bob)
        .unwrap();
    events.push(rude.clone());
    // The deletion comes later, or the relay would never serve the post.
    let (_dir, paths, k, source) = home_and_source(&events).await;
    source.add_event(deletion).await.unwrap();
    k.sync().await.unwrap();
    k.subscribe(&group("lisp")).unwrap();
    k.mute(kremvax_client::Mute::Author(bob.public_key()))
        .await
        .unwrap();

    let local = Local::load(&paths).unwrap();
    assert_eq!(local.groups, [group(GROUP)]);
    assert_eq!(ids(&local.posts), ids([&events[0], &events[2]]));
    assert_eq!(local.everything.len(), 4);

    // A relay that obeyed the deletion lacks nothing, and one that has the
    // muted post has nothing new.
    let relay = relay_with(&[events[0].clone(), events[2].clone(), rude]).await;
    let answer = check(&relay.url().await, &local).await.result.unwrap();
    assert!(answer.lacks.is_empty());
    assert_eq!(answer.extra, Some(HashSet::new()));
}

#[tokio::test]
async fn kremvax_files_stay_as_they_are() {
    let events = threads(&Keys::generate(), 5);
    let (_dir, paths, k) = home(&events).await;
    drop(k);
    let read = || {
        [
            paths.events_db(),
            paths.state_db(),
            paths.config_file.clone(),
        ]
        .map(|p| std::fs::read(p).unwrap())
    };
    let before = read();
    let local = Local::load(&paths).unwrap();
    let relay = relay_with(&events[..2]).await;
    check(&relay.url().await, &local).await.result.unwrap();
    assert!(before == read());
}

#[tokio::test]
async fn the_report_follows_what_happened() {
    let events = threads(&Keys::generate(), 14);
    let (dir, paths, k) = home(&events).await;
    let relay = relay_with(&events[12..]).await;
    let url = relay.url().await;
    k.add_relay(&url).unwrap();
    let file = Results::path(Some(dir.path())).unwrap();
    let now = Timestamp::now();
    let show = |local: &Local, results: &Results, later: u64| {
        report::relay(
            local,
            &results.relay(&url),
            now + Duration::from_secs(later),
        )
        .join("\n")
    };

    let local = Local::load(&paths).unwrap();
    let mut results = Results::load(&file).unwrap();
    assert_eq!(show(&local, &results, 0), "not checked yet");
    let plan = report::plan(&url, &local, &results.relay(&url), &waits(), now);
    assert!(plan.contains("first: 1 comparison"), "{plan}");
    assert!(plan.contains("last checked: never"), "{plan}");

    results.record(&url, &local, &check(&url, &local).await, now);
    results.save(&file).unwrap();
    let mut results = Results::load(&file).unwrap();
    let shown = show(&local, &results, 7_300);
    assert!(
        shown.starts_with("has 2 of 14 (checked 2 hours ago)"),
        "{shown}"
    );
    // Nobody has replied to the user, so which posts are theirs isn't known.
    assert!(!shown.contains("yours"), "{shown}");
    assert!(shown.contains("Thread 11 · npub1"), "{shown}");
    assert!(shown.contains("and 2 more"), "{shown}");
    assert!(shown.contains("has none that you lack"), "{shown}");
    assert!(shown.ends_with("negentropy: works"), "{shown}");

    // A post of the user's own, written since.
    k.post_thread(&group(GROUP), "Newer", "Hello")
        .await
        .unwrap();
    let local = Local::load(&paths).unwrap();
    let shown = show(&local, &results, 0);
    assert!(
        shown
            .starts_with("has 2 of 14, and 1 you got since then is not checked (checked just now)"),
        "{shown}"
    );

    // A failure says so, and keeps the last answer.
    relay.shutdown();
    tokio::time::sleep(Duration::from_millis(100)).await;
    results.record(&url, &local, &check(&url, &local).await, now);
    let shown = show(&local, &results, 0);
    assert!(
        shown.starts_with("last tried just now: not reached: "),
        "{shown}"
    );
    assert!(shown.contains("\nhas 2 of 14"), "{shown}");
}

#[tokio::test]
async fn the_users_own_posts_are_counted_once_someone_replied() {
    let (dir, paths, k, source) = home_and_source(&threads(&Keys::generate(), 3)).await;
    let mine = k.post_thread(&group(GROUP), "Mine", "Hello").await.unwrap();
    k.sync().await.unwrap();
    let answer = reply(&mine, &mine, "Welcome", None, None)
        .unwrap()
        .finalize(&Keys::generate())
        .unwrap();
    source.add_event(answer).await.unwrap();
    k.sync().await.unwrap();

    let local = Local::load(&paths).unwrap();
    assert_eq!(local.me, Some(mine.pubkey));
    let relay = relay_with(&[local.posts[0].clone(), mine]).await;
    let (url, now) = (relay.url().await, Timestamp::now());
    k.add_relay(&url).unwrap();
    let local = Local::load(&paths).unwrap();
    let mut results = Results::default();
    results.record(&url, &local, &check(&url, &local).await, now);
    let shown = report::status(&local, &results, now);
    assert!(
        shown.starts_with("5 posts in the group you follow, 1 of them yours\n"),
        "{shown}"
    );
    assert!(shown.contains("all of yours are there"), "{shown}");
    drop(dir);
}
