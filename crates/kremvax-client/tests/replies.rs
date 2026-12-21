//! Replies to you (issue #1), through rust-nostr's in-process relay:
//! whatever you subscribe to, sync fetches replies to your posts and new
//! posts in threads you started.

mod common;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::{
    GroupName, Kremvax, Mute, Paths, ProfileUpdate, ReadingMode, ScanOptions, identity,
};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

fn test_group() -> GroupName {
    GroupName::parse("test.kremvax").unwrap()
}

/// A new identity named `who`, with a profile and no subscriptions.
async fn reader(dir: &TempDir, who: &str, relays: &[RelayUrl]) -> Kremvax {
    let k = Kremvax::init(Paths::in_dir(dir.path().join(who)), relays)
        .await
        .unwrap();
    k.set_profile(&ProfileUpdate {
        name: Some(who.to_string()),
        ..ProfileUpdate::default()
    })
    .await
    .unwrap();
    k
}

fn scan_opts() -> ScanOptions {
    ScanOptions {
        timeout: opts().timeout,
        ..ScanOptions::default()
    }
}

/// A reply by `keys` to `parent` in the thread `root`, `secs_ago`.
fn answer(root: &Event, parent: &Event, text: &str, keys: &Keys, secs_ago: u64) -> Event {
    aged(
        reply(root, parent, text, None, None).unwrap(),
        keys,
        secs_ago,
    )
}

/// The reproduction in issue #1: nooga looks into a group from Browse
/// without subscribing, posts, and gets a reply from someone who
/// subscribes. Before replies to you, nooga's sync didn't fetch it.
#[tokio::test]
async fn someone_who_only_browses_a_group_gets_the_replies_to_their_post() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let you = person_in(&dir, "you", std::slice::from_ref(&url), &test_group()).await;
    let nooga = reader(&dir, "nooga", std::slice::from_ref(&url)).await;

    // nooga looks into test.kremvax, as Browse does, and posts there.
    nooga
        .scan_with(Some(&test_group()), &scan_opts())
        .await
        .unwrap();
    let t = nooga
        .post_thread(&test_group(), "This is a test", "Hello Kremvax!")
        .await
        .unwrap();
    let report = sync(&nooga).await;
    assert!(report.groups.is_empty(), "nooga subscribes to nothing");
    assert!(report.replies.is_empty());

    // You see the thread in a group you subscribe to, and answer.
    sync(&you).await;
    assert_eq!(you.threads(&test_group()).await.unwrap()[0].id, t.id);
    let r = you.post_reply(&t.id, None, "Hey nooga!").await.unwrap();
    sync(&you).await;
    assert!(you.replies_to_you().await.unwrap().replies.is_empty());

    // nooga's next sync brings the reply, without subscribing.
    let report = sync(&nooga).await;
    let view = nooga.thread(&t.id).await.unwrap();
    assert_eq!(
        shape(&view.posts),
        ["nooga: Hello Kremvax!", "└─ you: Hey nooga!"]
    );
    assert!(view.posts[1].unread);
    assert_eq!(report.replies, [r.id]);

    let replies = nooga.replies_to_you().await.unwrap();
    assert_eq!(replies.unread(), 1);
    assert_eq!(replies.replies.len(), 1);
    let first = &replies.replies[0];
    assert_eq!((first.id, first.thread, first.parent), (r.id, t.id, t.id));
    assert_eq!(first.group, test_group());
    assert_eq!(first.subject, "This is a test");
    assert_eq!(first.author.name, "you");
    assert!(first.to_your_post && first.unread);
    assert_eq!(replies.threads.len(), 1);
    assert_eq!(replies.threads[0].id, t.id);
    assert_eq!(replies.threads[0].replies, 1);

    // Reading the thread marks the reply read; it stays listed.
    nooga.mark_read(&[r.id]).unwrap();
    let replies = nooga.replies_to_you().await.unwrap();
    assert_eq!((replies.replies.len(), replies.unread()), (1, 0));

    // Syncing again finds nothing new.
    assert!(sync(&nooga).await.replies.is_empty());
}

#[tokio::test]
async fn replies_to_you_go_by_where_they_sit_and_follow_mutes_and_the_reading_mode() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    let [bob, carol, dave, eve] = [(); 4].map(|_| Keys::generate());
    let music = GroupName::parse("rec.music").unwrap();

    // Alice starts a thread in comp.lang.lisp, and answers Carol's thread
    // in rec.music, found by a scan. She subscribes to neither.
    let t = alice
        .post_thread(&lisp(), "Macros", "Macros or functions?")
        .await
        .unwrap();
    let u = aged(thread(&music, "Bach", "Which cantata?"), &carol, 2 * HOUR);
    publish(&url, std::slice::from_ref(&u)).await;
    alice.scan_with(Some(&music), &scan_opts()).await.unwrap();
    let a1 = alice.post_reply(&u.id, None, "BWV 140.").await.unwrap();
    sync(&alice).await;

    // Bob answers her thread, Carol answers Bob there, and Dave answers
    // her post in Carol's thread. Eve answers Carol and tags Alice, which
    // doesn't make it a reply to Alice.
    let r1 = answer(&t, &t, "Functions.", &bob, 50 * 60);
    let r2 = answer(&t, &r1, "Macros!", &carol, 40 * 60);
    let d1 = answer(&u, &a1, "Good choice.", &dave, 30 * 60);
    let e1 = aged(
        reply(&u, &u, "Look, Alice.", None, None)
            .unwrap()
            .tag(Tag::public_key(alice.public_key())),
        &eve,
        20 * 60,
    );
    publish(&url, &[r1.clone(), r2.clone(), d1.clone(), e1.clone()]).await;

    let report = sync(&alice).await;
    assert!(report.groups.is_empty());
    assert_eq!(report.replies, [d1.id, r2.id, r1.id]);
    // Alice's own reply in her thread isn't a reply to her.
    alice.post_reply(&r2.id, None, "Both.").await.unwrap();
    let replies = alice.replies_to_you().await.unwrap();
    let listed: Vec<(EventId, bool)> = replies
        .replies
        .iter()
        .map(|r| (r.id, r.to_your_post))
        .collect();
    assert_eq!(listed, [(d1.id, true), (r2.id, false), (r1.id, true)]);
    let threads: Vec<EventId> = replies.threads.iter().map(|t| t.id).collect();
    assert_eq!(threads, [u.id, t.id]);
    assert_eq!(replies.threads[0].group, music);
    assert_eq!((replies.muted, replies.unknown), (0, 0));
    // Eve's post was fetched all the same, and sits in Carol's thread.
    assert_eq!(alice.thread(&e1.id).await.unwrap().id, u.id);

    // Each query keeps its own position on the relay.
    let me = alice.public_key().to_hex();
    let filters: Vec<String> = alice
        .sync_positions()
        .unwrap()
        .into_iter()
        .map(|p| p.filter)
        .collect();
    assert!(filters.contains(&format!("p:{me}")), "{filters:?}");
    assert!(filters.contains(&format!("P:{me}")), "{filters:?}");

    // Mutes apply: muting Dave, or Alice's own thread, leaves them out.
    alice.mute(Mute::Author(dave.public_key())).await.unwrap();
    let replies = alice.replies_to_you().await.unwrap();
    assert_eq!(replies.replies.len(), 2);
    assert_eq!(replies.muted, 1);
    alice.mute(Mute::Thread(t.id)).await.unwrap();
    let replies = alice.replies_to_you().await.unwrap();
    assert!(replies.replies.is_empty() && replies.threads.is_empty());
    assert_eq!(replies.muted, 3);
    alice.unmute(Mute::Author(dave.public_key())).await.unwrap();
    alice.unmute(Mute::Thread(t.id)).await.unwrap();

    // So does the reading mode. Bob and Dave are people Alice doesn't
    // know; Carol is known in Alice's thread, where Alice answered her.
    // Answering Bob there makes him known too.
    alice.set_reading_mode(ReadingMode::Trusted).unwrap();
    let listed = |r: &kremvax_client::RepliesToYou| -> Vec<EventId> {
        r.replies.iter().map(|r| r.id).collect()
    };
    let replies = alice.replies_to_you().await.unwrap();
    assert_eq!(listed(&replies), [r2.id]);
    assert_eq!(replies.unknown, 2);
    alice.post_reply(&r1.id, None, "Why?").await.unwrap();
    let replies = alice.replies_to_you().await.unwrap();
    assert_eq!(listed(&replies), [r2.id, r1.id]);
    assert_eq!(replies.unknown, 1);
}

#[tokio::test]
async fn a_reply_to_a_post_written_elsewhere_brings_that_post_too() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    let alice_keys = identity::load(&alice.paths().secret_key_file()).unwrap();
    let [carol, dave] = [(); 2].map(|_| Keys::generate());

    // Alice answered Carol in another client; Dave answers her there.
    let u = aged(thread(&lisp(), "Lambda", "x"), &carol, 3 * HOUR);
    let a1 = answer(&u, &u, "Elsewhere.", &alice_keys, 2 * HOUR);
    let d1 = answer(&u, &a1, "To Alice.", &dave, HOUR);
    publish(&url, &[u.clone(), a1.clone(), d1.clone()]).await;

    let report = sync(&alice).await;
    assert_eq!(report.replies, [d1.id]);
    let view = alice.thread(&d1.id).await.unwrap();
    let ids: Vec<EventId> = view.posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, [u.id, a1.id, d1.id]);
    assert!(view.posts[1].mine);
    assert!(!view.posts[2].missing_parent);
    let replies = alice.replies_to_you().await.unwrap();
    assert_eq!(replies.replies[0].parent, a1.id);
    assert!(replies.replies[0].to_your_post);
}
