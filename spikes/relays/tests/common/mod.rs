//! Kremvax homes and relays for the tests, all on this machine.
#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use kremvax_client::{Kremvax, Paths};
use kremvax_core::{GroupName, thread};
use kremvax_relays::ask::{self, Outcome, Waits};
use kremvax_relays::local::Local;
use nostr_sdk::prelude::*;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

pub const GROUP: &str = "comp.lang.lisp";

pub fn waits() -> Waits {
    Waits {
        answer: Duration::from_secs(2),
        negentropy: Duration::from_millis(300),
        between: (Duration::from_millis(1), Duration::from_millis(1)),
    }
}

pub fn group(name: &str) -> GroupName {
    GroupName::parse(name).unwrap()
}

/// `n` threads in [`GROUP`], a minute apart, the last an hour ago.
pub fn threads(keys: &Keys, n: usize) -> Vec<Event> {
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

pub async fn relay_with(events: &[Event]) -> LocalRelay {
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
pub async fn home(events: &[Event]) -> (TempDir, Paths, Kremvax) {
    let (dir, paths, k, _source) = home_and_source(events).await;
    (dir, paths, k)
}

/// The same, with the relay it syncs with.
pub async fn home_and_source(events: &[Event]) -> (TempDir, Paths, Kremvax, LocalRelay) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let source = relay_with(events).await;
    let url = source.url().await;
    let k = Kremvax::init(paths.clone(), &[url]).await.unwrap();
    k.subscribe(&group(GROUP)).unwrap();
    k.sync().await.unwrap();
    (dir, paths, k, source)
}

pub async fn check(url: &RelayUrl, local: &Local) -> Outcome {
    ask::check(url, &local.question(), true, &waits(), |_, _| {}).await
}

pub fn ids<'a>(events: impl IntoIterator<Item = &'a Event>) -> HashSet<EventId> {
    events.into_iter().map(|e| e.id).collect()
}

/// How the scripted relay behaves.
#[derive(Clone, Default)]
pub struct Script {
    pub events: Vec<Event>,
    /// Its answer to `NEG-OPEN`. `SUB` stands for the subscription id.
    pub negentropy: Option<Value>,
    /// The most posts it sends to one request, without saying so.
    pub cap: Option<usize>,
    /// Refuse requests, with this reason.
    pub closed: Option<&'static str>,
    /// Hang up after this many posts.
    pub drop_after: Option<usize>,
    /// Never say that the answer is complete.
    pub no_end: bool,
    /// How many posts it takes before `then`.
    pub takes: Option<usize>,
    /// What it does with the next post.
    pub then: Then,
    /// Close the connection after each post it takes.
    pub closes: bool,
}

#[derive(Clone, Default)]
pub enum Then {
    /// Refuse it, with this reason, and how many milliseconds to wait.
    Refuse(&'static str, Option<&'static str>),
    HangUp,
    #[default]
    SayNothing,
}

/// A message the scripted relay received, and when.
pub type Seen = Arc<Mutex<Vec<(Instant, Value)>>>;

/// Run a scripted relay. Returns its URL and every message it receives.
pub async fn scripted(script: Script) -> (RelayUrl, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let has = Arc::new(Mutex::new(script.events.clone()));
    let taken = Arc::new(Mutex::new(0));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (script, log) = (script.clone(), log.clone());
            let (has, taken) = (has.clone(), taken.clone());
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                while let Some(Ok(message)) = ws.next().await {
                    let Message::Text(text) = message else {
                        continue;
                    };
                    let message: Value = serde_json::from_str(&text).unwrap();
                    log.lock().unwrap().push((Instant::now(), message.clone()));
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
                                let has = has.lock().unwrap().clone();
                                let has = has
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
                        Some("EVENT") => {
                            let event = Event::from_json(message[1].to_string()).unwrap();
                            let id = event.id.to_hex();
                            let count = {
                                let mut taken = taken.lock().unwrap();
                                *taken += 1;
                                *taken
                            };
                            if script.takes.is_some_and(|n| count > n) {
                                match script.then {
                                    Then::Refuse(why, None) => {
                                        out.push(json!(["OK", id, false, why]))
                                    }
                                    Then::Refuse(why, Some(ms)) => {
                                        out.push(json!(["OK", id, false, why, ms]))
                                    }
                                    Then::HangUp => return,
                                    Then::SayNothing => {}
                                }
                            } else if has.lock().unwrap().contains(&event) {
                                let why = "duplicate: already have this event";
                                out.push(json!(["OK", id, true, why]));
                            } else {
                                has.lock().unwrap().push(event);
                                out.push(json!(["OK", id, true, ""]));
                            }
                        }
                        _ => {}
                    }
                    let took = script.closes && message[0] == "EVENT";
                    for line in out {
                        ws.send(Message::text(line.to_string())).await.unwrap();
                    }
                    if took {
                        let _ = ws.close(None).await;
                        return;
                    }
                }
            });
        }
    });
    (RelayUrl::parse(&url).unwrap(), seen)
}

/// What Primal's relay says, with negentropy switched off.
pub fn switched_off() -> Option<Value> {
    Some(json!(["NOTICE", "ERROR: bad msg: negentropy disabled"]))
}

/// The messages of one kind it received.
pub fn received(seen: &Seen, what: &str) -> Vec<(Instant, Value)> {
    let seen = seen.lock().unwrap();
    seen.iter().filter(|(_, m)| m[0] == what).cloned().collect()
}

pub fn count(seen: &Seen, what: &str) -> usize {
    received(seen, what).len()
}
