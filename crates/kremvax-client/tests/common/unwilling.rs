//! Relays that refuse questions, send little at once, answer late, or hang
//! up.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use nostr_sdk::prelude::*;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tokio_tungstenite::tungstenite::Message;

/// Which questions to refuse.
pub type Refuses = fn(&Filter) -> bool;

/// Refuses some questions, for as long as it is told to, and writes down all
/// of them.
#[derive(Debug, Clone, Default)]
pub struct Doorman {
    rule: Arc<Mutex<Option<(MachineReadablePrefix, Refuses)>>>,
    cap: Arc<AtomicUsize>,
    allowance: Arc<Mutex<Option<usize>>>,
    heard: Arc<Mutex<Vec<Filter>>>,
}

impl Doorman {
    pub fn refuse(&self, prefix: MachineReadablePrefix, which: Refuses) {
        *self.rule.lock().unwrap() = Some((prefix, which));
    }

    pub fn relent(&self) {
        *self.rule.lock().unwrap() = None;
    }

    /// Send at most `cap` events at once, and only a quarter of that when a
    /// question asks for more, as khatru does.
    pub fn cap(&self, cap: usize) {
        self.cap.store(cap, Ordering::SeqCst);
    }

    /// Answer so many more questions, and say "slow down" to the rest.
    pub fn allow(&self, questions: usize) {
        *self.allowance.lock().unwrap() = Some(questions);
    }

    /// Questions asked since the last time.
    pub fn asked(&self) -> usize {
        self.heard().len()
    }

    /// The same, in full.
    pub fn heard(&self) -> Vec<Filter> {
        std::mem::take(&mut self.heard.lock().unwrap())
    }
}

impl QueryPolicy for Doorman {
    fn admit_query<'a>(
        &'a self,
        query: &'a mut Filter,
        _addr: &'a SocketAddr,
    ) -> Pin<Box<dyn Future<Output = QueryPolicyResult> + Send + 'a>> {
        self.heard.lock().unwrap().push(query.clone());
        // As khatru: when a question names ids, it looks at nothing else.
        if query.ids.is_some() {
            (query.since, query.until) = (None, None);
        }
        let cap = self.cap.load(Ordering::SeqCst);
        if cap > 0 && query.limit.is_none_or(|limit| limit > cap) {
            query.limit = Some(cap / 4);
        }
        let rule = self.rule.lock().unwrap().clone();
        let mut refusal = rule.filter(|(_, which)| which(query)).map(|(why, _)| why);
        if let Some(left) = self.allowance.lock().unwrap().as_mut() {
            if *left == 0 {
                refusal = Some(MachineReadablePrefix::RateLimited);
            }
            *left = left.saturating_sub(1);
        }
        Box::pin(async move {
            match refusal {
                Some(prefix) => QueryPolicyResult::reject(prefix, "not now"),
                None => QueryPolicyResult::Accept,
            }
        })
    }
}

pub fn for_replies(filter: &Filter) -> bool {
    filter
        .generic_tags
        .contains_key(&SingleLetterTag::UPPERCASE_E)
}

pub fn for_groups(filter: &Filter) -> bool {
    filter
        .generic_tags
        .contains_key(&SingleLetterTag::UPPERCASE_I)
}

pub fn everything(_: &Filter) -> bool {
    true
}

pub async fn guarded() -> (LocalRelay, RelayUrl, Doorman) {
    let doorman = Doorman::default();
    let relay = LocalRelay::builder().query_policy(doorman.clone()).build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    (relay, url, doorman)
}

pub async fn add(relay: &LocalRelay, events: &[&Event]) {
    for event in events {
        relay.add_event((*event).clone()).await.unwrap();
    }
}

/// Stand between Kremvax and `relay`. The first connection is cut after
/// `events` events; later ones aren't. Returns the address to use, and how
/// many questions the first one got.
pub async fn cut_after(relay: &RelayUrl, events: usize) -> (RelayUrl, Arc<AtomicUsize>) {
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

/// Stand between Kremvax and `relay`, as if it were far away: everything it
/// says arrives `by` later. Returns the address to use.
pub async fn late(relay: &RelayUrl, by: Duration) -> RelayUrl {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let relay = relay.to_string();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let relay = relay.clone();
            tokio::spawn(async move {
                let client = tokio_tungstenite::accept_async(stream).await.unwrap();
                let (server, _) = tokio_tungstenite::connect_async(&relay).await.unwrap();
                let (mut to_client, mut from_client) = client.split();
                let (mut to_server, mut from_server) = server.split();
                let (delay, mut delayed) = mpsc::unbounded_channel();
                tokio::spawn(async move {
                    while let Some((at, message)) = delayed.recv().await {
                        sleep_until(at).await;
                        if to_client.send(message).await.is_err() {
                            break;
                        }
                    }
                });
                loop {
                    tokio::select! {
                        Some(Ok(message)) = from_client.next() => {
                            if message.is_close() || to_server.send(message).await.is_err() {
                                break;
                            }
                        }
                        Some(Ok(message)) = from_server.next() => {
                            if message.is_text()
                                && delay.send((Instant::now() + by, message)).is_err()
                            {
                                break;
                            }
                        }
                        else => break,
                    }
                }
            });
        }
    });
    RelayUrl::parse(&url).unwrap()
}
