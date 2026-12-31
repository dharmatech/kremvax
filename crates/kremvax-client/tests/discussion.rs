//! End-to-end tests through rust-nostr's in-process relay (`MockRelay`).
//!
//! Each person is a separate identity with its own directory, as two
//! users on one machine would be.

mod common;

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::time::Duration;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::{Kremvax, Paths, SyncOptions, compose};
use nostr_sdk::prelude::*;

#[tokio::test]
async fn two_people_hold_a_threaded_discussion_and_read_it_offline() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let bob = person(&dir, "bob", std::slice::from_ref(&url)).await;

    // Alice starts a thread. It shows locally before any sync.
    let t = alice
        .post_thread(
            &lisp(),
            "Macros vs. functions",
            "Macros or functions for a DSL?",
        )
        .await
        .unwrap();
    let local = alice.thread(&t.id).await.unwrap();
    assert!(local.posts[0].pending);
    assert!(local.posts[0].mine);
    assert!(!local.posts[0].unread);

    let report = sync(&alice).await;
    assert_eq!(report.groups, [lisp()]);
    assert_eq!(report.sent.len(), 2, "the thread and alice's profile");
    assert!(report.unsent.is_empty());
    assert!(alice.outbox().unwrap().is_empty());
    assert!(!alice.thread(&t.id).await.unwrap().posts[0].pending);

    // Bob fetches it, sees alice's name, and answers.
    sync(&bob).await;
    let threads = bob.threads(&lisp()).await.unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].subject, "Macros vs. functions");
    assert_eq!(threads[0].author.name, "alice");
    assert_eq!(threads[0].unread, 1);
    let r1 = bob
        .post_reply(&t.id, None, "Functions first.")
        .await
        .unwrap();
    sync(&bob).await;

    // Alice answers bob through the editor format.
    sync(&alice).await;
    let template = alice.reply_draft(&r1.id).await.unwrap();
    assert!(
        template.starts_with("Subject: Macros vs. functions\n\nbob wrote:\n> Functions first.\n")
    );
    let draft = compose::parse(&format!("{template}Agreed. Test them by expanding?\n")).unwrap();
    let r2 = alice.post_draft(&draft, Some(&r1.id)).await.unwrap().event;
    sync(&alice).await;

    // Bob answers alice, and starts a side branch with a new subject.
    sync(&bob).await;
    let r4 = bob
        .post_reply(&r2.id, None, "Yes, with macroexpand-1.")
        .await
        .unwrap();
    // Siblings are ordered by created_at, which has one-second resolution.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let r3 = bob
        .post_reply(
            &t.id,
            Some("Hygiene (was: Macros)"),
            "Hygiene matters more.",
        )
        .await
        .unwrap();
    sync(&bob).await;
    sync(&alice).await;

    let expected = [
        "alice: Macros or functions for a DSL?",
        "├─ bob: Functions first.",
        "│  └─ alice: bob wrote:",
        "│     └─ bob: Yes, with macroexpand-1.",
        "└─ bob: Hygiene matters more.",
    ];
    let seen_by_alice = alice.thread(&t.id).await.unwrap();
    let seen_by_bob = bob.thread(&r4.id).await.unwrap();
    assert_eq!(shape(&seen_by_alice.posts), expected);
    assert_eq!(shape(&seen_by_bob.posts), expected);
    let ids: Vec<EventId> = seen_by_alice.posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, [t.id, r1.id, r2.id, r4.id, r3.id]);
    let parents: Vec<Option<EventId>> = seen_by_alice.posts.iter().map(|p| p.parent).collect();
    assert_eq!(
        parents,
        [None, Some(t.id), Some(r1.id), Some(r2.id), Some(t.id)]
    );
    assert_eq!(
        seen_by_alice.posts[4].changed_subject.as_deref(),
        Some("Hygiene (was: Macros)")
    );
    assert!(
        seen_by_alice.posts[..4]
            .iter()
            .all(|p| p.changed_subject.is_none())
    );
    assert_eq!(seen_by_alice.unread(), 3, "bob's three replies");

    // The relay goes away. Alice reopens her store and reads offline.
    relay.shutdown();
    drop(alice);
    let alice = Kremvax::open(Paths::in_dir(dir.path().join("alice")))
        .await
        .unwrap();
    let threads = alice.threads(&lisp()).await.unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].replies, 4);
    assert_eq!(threads[0].unread, 3);
    let offline = alice.thread(&t.id).await.unwrap();
    assert_eq!(shape(&offline.posts), expected);
    let unread: Vec<EventId> = offline.posts.iter().map(|p| p.id).collect();
    alice.mark_read(&unread).unwrap();
    assert_eq!(alice.threads(&lisp()).await.unwrap()[0].unread, 0);
    let groups = alice.groups().await.unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(
        (groups[0].threads, groups[0].posts, groups[0].unread),
        (1, 5, 0)
    );

    // Short ids work for lookups.
    let short = &t.id.to_hex()[..8];
    assert_eq!(alice.resolve(short).await.unwrap(), t.id);
}

/// Rejects every event, like a relay that does not allow posting.
#[derive(Debug)]
struct RejectAll;

impl WritePolicy for RejectAll {
    fn admit_event<'a>(
        &'a self,
        _event: &'a Event,
        _addr: &'a SocketAddr,
    ) -> Pin<Box<dyn Future<Output = WritePolicyResult> + Send + 'a>> {
        Box::pin(async {
            WritePolicyResult::reject(MachineReadablePrefix::Blocked, "posting is closed")
        })
    }
}

/// The URL of a local port nothing listens on.
fn closed_port_url() -> RelayUrl {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    RelayUrl::parse(&format!("ws://127.0.0.1:{port}")).unwrap()
}

#[tokio::test]
async fn outbox_keeps_posts_until_a_relay_accepts_them() {
    let refusing = LocalRelay::builder().write_policy(RejectAll).build();
    refusing.run().await.unwrap();
    let refusing_url = refusing.url().await;
    let gone_url = closed_port_url();

    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &[refusing_url, gone_url]).await;
    let t = alice
        .post_thread(&lisp(), "Anyone here?", "Hello.")
        .await
        .unwrap();

    let report = sync(&alice).await;
    assert!(report.sent.is_empty());
    assert_eq!(report.unsent.len(), 2, "the thread and the profile");
    assert!(report.relays[0].connected);
    assert!(!report.relays[1].connected);
    let (_, reason) = report.unsent.iter().find(|(id, _)| *id == t.id).unwrap();
    assert!(reason.contains("posting is closed"), "{reason}");

    let report = sync(&alice).await;
    assert_eq!(report.unsent.len(), 2);
    let outbox = alice.outbox().unwrap();
    assert_eq!(outbox.len(), 2);
    assert!(outbox.iter().all(|e| e.attempts == 2));
    assert!(alice.thread(&t.id).await.unwrap().posts[0].pending);

    // A relay that accepts posts is added: the outbox empties.
    let open = MockRelay::run().await.unwrap();
    let open_url = open.url().await;
    assert!(alice.add_relay(&open_url).unwrap());
    let report = sync(&alice).await;
    assert_eq!(report.sent.len(), 2);
    assert!(report.unsent.is_empty());
    assert_eq!(report.relays[2].accepted, 2);
    assert!(alice.outbox().unwrap().is_empty());
    assert!(!alice.thread(&t.id).await.unwrap().posts[0].pending);

    // The added relay was saved to the config file.
    let reopened = Kremvax::open(alice.paths().clone()).await.unwrap();
    assert_eq!(reopened.relays().len(), 3);

    // Bob can read the thread from the accepting relay.
    let bob = person(&dir, "bob", &[open_url]).await;
    sync(&bob).await;
    assert_eq!(bob.threads(&lisp()).await.unwrap()[0].id, t.id);
}

#[tokio::test]
async fn sync_positions_windows_and_duplicates() {
    let one = MockRelay::run().await.unwrap();
    let two = MockRelay::run().await.unwrap();
    let urls = [one.url().await, two.url().await];
    let carol = Keys::generate();

    let old = aged(thread(&lisp(), "Old", "40 days ago"), &carol, 40 * DAY);
    let t = aged(thread(&lisp(), "Recent", "two hours ago"), &carol, 2 * HOUR);
    let r = aged(
        reply(&t, &t, "an hour ago", None, None).unwrap(),
        &carol,
        HOUR,
    );
    for relay in [&one, &two] {
        for e in [&old, &t, &r] {
            relay.add_event(e.clone()).await.unwrap();
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &urls).await;
    let report = sync(&alice).await;

    // Both relays return the same three posts, however old. The second
    // relay's copies are duplicates, and so is Alice's own profile, sent
    // first and fetched back at every sync.
    assert_eq!(report.relays[0].new, 3);
    assert_eq!(report.relays[1].new, 0);
    assert_eq!(report.relays[1].duplicates, 4);
    let threads = alice.threads(&lisp()).await.unwrap();
    let ids: Vec<EventId> = threads.iter().map(|t| t.id).collect();
    assert_eq!(ids, [t.id, old.id]);
    assert_eq!(threads[0].replies, 1);

    let position = |relay: &RelayUrl, filter: &str| {
        alice
            .sync_positions()
            .unwrap()
            .into_iter()
            .find(|p| p.relay == relay.as_str() && p.filter == filter)
            .map(|p| p.newest)
    };
    for url in &urls {
        assert_eq!(position(url, "threads #comp.lang.lisp"), Some(t.created_at));
        assert_eq!(position(url, "replies #comp.lang.lisp"), Some(r.created_at));
    }

    // Syncing again asks from the positions minus ten minutes: the same
    // events come back, nothing new is stored.
    let report = sync(&alice).await;
    assert_eq!(report.new_events(), 0);
    assert_eq!(report.relays[0].duplicates, 3);
    assert_eq!(alice.threads(&lisp()).await.unwrap()[0].replies, 1);

    // A new reply moves the replies position forward.
    let r2 = aged(reply(&t, &r, "just now", None, None).unwrap(), &carol, 0);
    one.add_event(r2.clone()).await.unwrap();
    let report = sync(&alice).await;
    assert_eq!(report.relays[0].new, 1);
    assert_eq!(
        position(&urls[0], "replies #comp.lang.lisp"),
        Some(r2.created_at)
    );
    assert_eq!(
        position(&urls[1], "replies #comp.lang.lisp"),
        Some(r.created_at)
    );
    assert_eq!(alice.threads(&lisp()).await.unwrap()[0].replies, 2);
}

#[tokio::test]
async fn older_thread_seen_elsewhere_gets_its_replies_from_every_relay() {
    let a = MockRelay::run().await.unwrap();
    let b = MockRelay::run().await.unwrap();
    let urls = [a.url().await, b.url().await];
    let carol = Keys::generate();

    // Relay A has a recent thread with a reply, so it gets a replies
    // position. Relay B has an older thread whose reply only A has.
    let recent = aged(thread(&lisp(), "Recent", "x"), &carol, HOUR);
    let recent_reply = aged(
        reply(&recent, &recent, "y", None, None).unwrap(),
        &carol,
        30 * 60,
    );
    let older = aged(thread(&lisp(), "Older", "only on B"), &carol, 2 * DAY);
    let older_reply = aged(
        reply(&older, &older, "only on A", None, None).unwrap(),
        &carol,
        DAY,
    );
    for e in [&recent, &recent_reply, &older_reply] {
        a.add_event(e.clone()).await.unwrap();
    }
    b.add_event(older.clone()).await.unwrap();

    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &urls).await;

    // A is asked first and does not know about the older thread yet.
    sync(&alice).await;
    assert_eq!(alice.thread(&older.id).await.unwrap().posts.len(), 1);

    // Next time, A is asked about the older thread from its creation, even
    // though A's replies position is newer than the reply.
    let report = sync(&alice).await;
    assert_eq!(report.relays[0].new, 1);
    let view = alice.thread(&older.id).await.unwrap();
    assert_eq!(view.posts.len(), 2);
    assert_eq!(view.posts[1].id, older_reply.id);
}

#[tokio::test]
async fn strict_nip22_reply_pulls_in_its_parent_and_old_thread() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let carol = Keys::generate();
    let dave = Keys::generate();

    // A thread from 40 days ago (outside the first window), a reply to it,
    // and a recent reply to that reply from a strict NIP-22 client, which
    // carries the group's I tag and names only its parent.
    let old = aged(thread(&lisp(), "Old thread", "x"), &carol, 40 * DAY);
    let mid = aged(
        reply(&old, &old, "a reply", None, None).unwrap(),
        &carol,
        39 * DAY,
    );
    let loose = aged(
        EventBuilder::new(Kind::Comment, "strict style").tags([
            Tag::parse(["I", "#comp.lang.lisp"]).unwrap(),
            Tag::parse(["K", "#"]).unwrap(),
            Tag::parse(["e", &mid.id.to_hex()]).unwrap(),
            Tag::parse(["k", "1111"]).unwrap(),
        ]),
        &dave,
        HOUR,
    );
    for e in [&old, &mid, &loose] {
        relay.add_event(e.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &[url]).await;
    sync(&alice).await;

    let view = alice.thread(&loose.id).await.unwrap();
    assert_eq!(view.id, old.id);
    let ids: Vec<EventId> = view.posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, [old.id, mid.id, loose.id]);
    assert_eq!(view.posts[2].prefix, "   └─ ");
    assert!(view.posts.iter().all(|p| !p.missing_parent));
}

#[tokio::test]
async fn deleted_post_keeps_its_place() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let bob = person(&dir, "bob", std::slice::from_ref(&url)).await;

    let t = alice
        .post_thread(&lisp(), "Subject", "Thread")
        .await
        .unwrap();
    sync(&alice).await;
    sync(&bob).await;
    let r1 = bob.post_reply(&t.id, None, "Oops").await.unwrap();
    sync(&bob).await;
    sync(&alice).await;
    let r2 = alice.post_reply(&r1.id, None, "Under oops").await.unwrap();
    sync(&alice).await;

    // Only the author can delete.
    assert!(alice.delete(&r1.id).await.is_err());
    bob.delete(&r1.id).await.unwrap();
    assert!(bob.thread(&t.id).await.unwrap().posts[1].deleted());
    sync(&bob).await;
    sync(&alice).await;

    let view = alice.thread(&t.id).await.unwrap();
    assert_eq!(
        shape(&view.posts),
        [
            "alice: Thread",
            "└─ bob: (deleted)",
            "   └─ alice: Under oops"
        ]
    );
    assert_eq!(view.posts[2].id, r2.id);
}

#[tokio::test]
async fn paging_gets_everything_from_a_relay_that_caps_results() {
    // A relay that returns at most 150 events per request, whatever limit
    // it is asked for.
    let relay = LocalRelay::builder()
        .max_filter_limit(150)
        .max_query_results(150)
        .build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let carol = Keys::generate();

    // 160 threads, and 400 replies to one of them with three replies to a
    // second, so pages are cut in the middle of a second.
    let mut threads = Vec::new();
    for i in 0..160u64 {
        let t = aged(
            thread(&lisp(), &format!("Thread {i}"), "x"),
            &carol,
            DAY + i * 60,
        );
        relay.add_event(t.clone()).await.unwrap();
        threads.push(t);
    }
    let busy = &threads[0];
    let mut newest = busy.created_at;
    for i in 0..400u64 {
        let r = aged(
            reply(busy, busy, &format!("reply {i}"), None, None).unwrap(),
            &carol,
            1000 - i / 3,
        );
        newest = newest.max(r.created_at);
        relay.add_event(r).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    // More threads at once than the relay sends for one question.
    let all = SyncOptions {
        threads_at_once: 200,
        ..opts()
    };
    let report = alice.sync_with(&all).await.unwrap();
    assert!(
        report.relays[0].problems.is_empty(),
        "{:?}",
        report.relays[0].problems
    );
    assert_eq!(report.relays[0].new, 560);

    let listed = alice.threads(&lisp()).await.unwrap();
    assert_eq!(listed.len(), 160);
    assert_eq!(alice.thread(&busy.id).await.unwrap().posts.len(), 401);
    let replies = alice
        .sync_positions()
        .unwrap()
        .into_iter()
        .find(|p| p.filter == "replies #comp.lang.lisp")
        .map(|p| p.newest);
    assert_eq!(replies, Some(newest));
}

/// A relay holding `n` replies to one thread, all dated the same second,
/// that returns at most `cap` events per request.
async fn crowded_relay(n: usize, cap: usize) -> (LocalRelay, Event, Timestamp) {
    let relay = LocalRelay::builder()
        .max_filter_limit(cap)
        .max_query_results(cap)
        .build();
    relay.run().await.unwrap();
    let carol = Keys::generate();
    let t = aged(thread(&lisp(), "Crowded", "x"), &carol, DAY);
    relay.add_event(t.clone()).await.unwrap();
    let second = Timestamp::from(Timestamp::now().as_secs() - HOUR);
    for i in 0..n {
        let r = reply(&t, &t, &format!("reply {i}"), None, None)
            .unwrap()
            .custom_created_at(second)
            .finalize(&carol)
            .unwrap();
        relay.add_event(r).await.unwrap();
    }
    (relay, t, second)
}

fn replies_position(k: &Kremvax) -> Option<Timestamp> {
    k.sync_positions()
        .unwrap()
        .into_iter()
        .find(|p| p.filter == "replies #comp.lang.lisp")
        .map(|p| p.newest)
}

#[tokio::test]
async fn many_replies_in_one_second_all_arrive() {
    // 25 replies in one second fit in one page, but are enough to make
    // sync check for more.
    let (relay, t, second) = crowded_relay(25, 150).await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &[relay.url().await]).await;
    let report = sync(&alice).await;
    assert!(
        report.relays[0].problems.is_empty(),
        "{:?}",
        report.relays[0].problems
    );
    assert_eq!(alice.thread(&t.id).await.unwrap().posts.len(), 26);
    assert_eq!(replies_position(&alice), Some(second));
}

#[tokio::test]
async fn a_second_holding_more_than_a_page_does_not_stall_sync() {
    // 45 replies in one second, and a relay that sends 30 per request: sync
    // cannot get them all, but it finishes and moves on.
    let (relay, t, second) = crowded_relay(45, 30).await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", &[relay.url().await]).await;
    let report = sync(&alice).await;
    assert!(
        report.relays[0].problems.is_empty(),
        "{:?}",
        report.relays[0].problems
    );
    let posts = alice.thread(&t.id).await.unwrap().posts.len();
    assert!((31..=46).contains(&posts), "{posts}");
    assert_eq!(replies_position(&alice), Some(second));
}
