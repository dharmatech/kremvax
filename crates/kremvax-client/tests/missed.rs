//! Posts that one relay accepted and another missed: they are offered to
//! it again at later syncs.

mod common;

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use common::*;
use kremvax_client::kremvax_core::thread;
use kremvax_client::{Kremvax, Missed, ProfileUpdate, SyncOptions, SyncReport};
use nostr_sdk::prelude::*;

/// A relay that refuses posts until told otherwise, and counts how many it
/// was offered.
#[derive(Debug, Clone, Default)]
struct Doorman {
    open: Arc<AtomicBool>,
    asked: Arc<AtomicUsize>,
}

impl Doorman {
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl WritePolicy for Doorman {
    fn admit_event<'a>(
        &'a self,
        _event: &'a Event,
        _addr: &'a SocketAddr,
    ) -> Pin<Box<dyn Future<Output = WritePolicyResult> + Send + 'a>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let open = self.open.load(Ordering::SeqCst);
        Box::pin(async move {
            if open {
                WritePolicyResult::Accept
            } else {
                WritePolicyResult::reject(MachineReadablePrefix::Blocked, "not today")
            }
        })
    }
}

/// A relay that is down: nothing listens on its port until
/// [`Down::start`].
struct Down {
    port: u16,
    url: RelayUrl,
}

impl Down {
    fn new() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = RelayUrl::parse(&format!("ws://127.0.0.1:{port}")).unwrap();
        Self { port, url }
    }

    async fn start(&self) -> LocalRelay {
        let relay = LocalRelay::builder().port(self.port).build();
        relay.run().await.unwrap();
        relay
    }
}

/// Sync as if the time to leave a relay alone had passed.
async fn sync_a_day_later(k: &Kremvax) -> SyncReport {
    let opts = SyncOptions {
        ask_again_after: Duration::ZERO,
        ..opts()
    };
    k.sync_with(&opts).await.unwrap()
}

fn missed(relay: &RelayUrl, items: usize, last_error: Option<&str>) -> Missed {
    Missed {
        relay: relay.clone(),
        items,
        last_error: last_error.map(str::to_string),
    }
}

#[tokio::test]
async fn a_relay_that_was_down_gets_what_it_missed() {
    let up = MockRelay::run().await.unwrap();
    let down = Down::new();
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &[up.url().await, down.url.clone()]).await;
    let t = alice
        .post_thread(&lisp(), "Anyone here?", "Hello.")
        .await
        .unwrap();

    // One relay has them, so they are sent, but the other is remembered.
    let report = sync(&alice).await;
    assert_eq!(report.sent.len(), 2, "the thread and the profile");
    assert!(!report.relays[1].connected);
    assert!(alice.outbox().unwrap().is_empty());
    assert!(!alice.thread(&t.id).await.unwrap().posts[0].pending);
    assert_eq!(alice.missed().unwrap(), [missed(&down.url, 2, None)]);

    // Still down: nothing changes.
    sync(&alice).await;
    assert_eq!(alice.missed().unwrap(), [missed(&down.url, 2, None)]);

    // Back up: it gets both, at the next sync, without waiting a day.
    let _relay = down.start().await;
    let report = sync(&alice).await;
    assert!(report.sent.is_empty(), "they were sent before");
    assert_eq!(report.relays[0].accepted, 0, "it had them");
    assert_eq!(report.relays[1].accepted, 2);
    assert!(alice.missed().unwrap().is_empty());
    let report = sync(&alice).await;
    assert_eq!(report.relays[1].accepted, 0, "sent once");

    // Someone who uses only that relay reads the thread.
    let bob = person(&dir, "bob", std::slice::from_ref(&down.url)).await;
    sync(&bob).await;
    let threads = bob.threads(&lisp()).await.unwrap();
    assert_eq!(threads[0].id, t.id);
    assert_eq!(threads[0].author.name, "alice");
}

#[tokio::test]
async fn a_relay_that_refuses_is_asked_gently() {
    let up = MockRelay::run().await.unwrap();
    let door = Doorman::default();
    let picky = LocalRelay::builder().write_policy(door.clone()).build();
    picky.run().await.unwrap();
    let picky_url = picky.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &[up.url().await, picky_url.clone()]).await;
    alice
        .post_thread(&lisp(), "Anyone here?", "Hello.")
        .await
        .unwrap();

    let report = sync(&alice).await;
    assert_eq!(report.sent.len(), 2, "the thread and the profile");
    assert_eq!(report.relays[1].accepted, 0);
    assert_eq!(door.asked(), 2);
    let found = alice.missed().unwrap();
    assert_eq!((found.len(), found[0].items), (1, 2));
    let why = found[0].last_error.as_deref().unwrap();
    assert!(why.contains("not today"), "{why}");

    // Syncs in the next day leave it alone.
    sync(&alice).await;
    sync(&alice).await;
    assert_eq!(door.asked(), 2);

    // After that, one refusal is enough for one sync.
    sync_a_day_later(&alice).await;
    assert_eq!(door.asked(), 3);
    assert_eq!(alice.missed().unwrap()[0].items, 2);

    // It takes posts again: new ones at once, and those it missed when
    // their day has passed.
    door.open.store(true, Ordering::SeqCst);
    let t = alice
        .post_thread(&lisp(), "And now?", "Hello again.")
        .await
        .unwrap();
    let report = sync(&alice).await;
    assert_eq!(report.sent, [t.id]);
    assert_eq!(report.relays[1].accepted, 1);
    assert_eq!(alice.missed().unwrap()[0].items, 2);
    let report = sync_a_day_later(&alice).await;
    assert_eq!(report.relays[1].accepted, 2);
    assert!(alice.missed().unwrap().is_empty());
}

#[tokio::test]
async fn what_was_deleted_or_replaced_is_not_sent_late() {
    let up = MockRelay::run().await.unwrap();
    let up_url = up.url().await;
    let down = Down::new();
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &[up_url.clone(), down.url.clone()]).await;
    let carol = Keys::generate();
    let theirs = aged(thread(&lisp(), "Carol's", "Hi."), &carol, HOUR);
    publish(&up_url, std::slice::from_ref(&theirs)).await;
    sync(&alice).await;

    // The other relay misses a thread, a like, a trust list and a profile.
    let t = alice
        .post_thread(&lisp(), "A mistake", "Never mind.")
        .await
        .unwrap();
    assert!(alice.like(&theirs.id).await.unwrap());
    alice.trust(carol.public_key()).await.unwrap();
    sync(&alice).await;
    assert_eq!(alice.missed().unwrap()[0].items, 4);

    // Then each is taken back or replaced.
    alice.delete(&t.id).await.unwrap();
    assert!(alice.unlike(&theirs.id).await.unwrap());
    alice.untrust(carol.public_key()).await.unwrap();
    // A profile written in the same second could lose to the one before.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    alice
        .set_profile(&ProfileUpdate {
            name: Some("Alice".into()),
            ..ProfileUpdate::default()
        })
        .await
        .unwrap();
    sync(&alice).await;
    assert_eq!(
        alice.missed().unwrap()[0].items,
        4,
        "two deletion requests, the new trust list and the new profile"
    );

    let _relay = down.start().await;
    let report = sync(&alice).await;
    assert_eq!(report.relays[1].accepted, 4);
    assert!(alice.missed().unwrap().is_empty());
    let there = fetch(&down.url, Filter::new().author(alice.public_key())).await;
    let mut kinds: Vec<u16> = there.iter().map(|e| e.kind.as_u16()).collect();
    kinds.sort_unstable();
    assert_eq!(kinds, [0, 5, 5, 30000]);
    let profile = there.iter().find(|e| e.kind == Kind::Metadata).unwrap();
    assert!(profile.content.contains("Alice"), "{}", profile.content);
}

#[tokio::test]
async fn a_relay_is_given_up_on_after_a_while_or_when_removed() {
    let up = MockRelay::run().await.unwrap();
    let down = Down::new();
    let dir = tempfile::tempdir().unwrap();
    let relays = [up.url().await, down.url.clone()];
    let alice = person(&dir, "alice", &relays).await;
    let bob = person(&dir, "bob", &relays).await;
    let late = SyncOptions {
        give_up_after: Duration::ZERO,
        ..opts()
    };
    for k in [&alice, &bob] {
        sync(k).await;
        assert_eq!(k.missed().unwrap(), [missed(&down.url, 1, None)]);
    }
    tokio::time::sleep(Duration::from_millis(1100)).await;

    // It never came back in time.
    alice.sync_with(&late).await.unwrap();
    assert!(alice.missed().unwrap().is_empty());

    // Bob's computer was off for that long, and the relay is back: it is
    // offered what it missed before Kremvax gives up.
    let relay = down.start().await;
    let report = bob.sync_with(&late).await.unwrap();
    assert_eq!(report.relays[1].accepted, 1);
    relay.shutdown();

    // A relay taken out of the settings has nothing to catch up on, even
    // if it is put back.
    alice.post_thread(&lisp(), "Hi", "Hello.").await.unwrap();
    sync(&alice).await;
    assert_eq!(alice.missed().unwrap()[0].items, 1);
    assert!(alice.remove_relay(&down.url).unwrap());
    assert!(alice.missed().unwrap().is_empty());
    assert!(alice.add_relay(&down.url).unwrap());
    assert!(alice.missed().unwrap().is_empty());
}
