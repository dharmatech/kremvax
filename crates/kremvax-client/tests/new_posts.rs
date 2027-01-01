//! How many new posts a sync says there are to read, through rust-nostr's
//! in-process relay.

mod common;

use common::*;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::{GroupName, Mute, ReadingMode};
use nostr_sdk::prelude::*;

/// Posts count as `groups` counts them. Likes, profiles, muted people and
/// threads, and people the reading mode hides don't.
#[tokio::test]
async fn a_sync_counts_the_posts_to_read() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let [bob, spammer, stranger, dave] = std::array::from_fn(|_| Keys::generate());
    alice.trust(bob.public_key()).await.unwrap();
    alice
        .mute(Mute::Author(spammer.public_key()))
        .await
        .unwrap();
    alice.set_reading_mode(ReadingMode::Collapse).unwrap();

    let start =
        |subject: &str, keys: &Keys, ago: u64| aged(thread(&lisp(), subject, "Text."), keys, ago);
    let answer = |to: &Event, keys: &Keys, ago: u64| {
        aged(reply(to, to, "Text.", None, None).unwrap(), keys, ago)
    };
    let t = start("Macros", &bob, 9 * HOUR);
    let events = [
        t.clone(),
        answer(&t, &bob, 8 * HOUR),
        answer(&t, &spammer, 7 * HOUR),
        answer(&t, &stranger, 6 * HOUR),
        start("Watches", &stranger, 5 * HOUR),
        start("Cheap watches", &spammer, 4 * HOUR),
        aged(like(&t, None, None), &dave, 3 * HOUR),
        aged(
            EventBuilder::new(Kind::Metadata, Metadata::new().name("bob").as_json()),
            &bob,
            DAY,
        ),
    ];
    publish(&url, &events).await;
    let report = sync(&alice).await;
    assert_eq!(report.new_events(), 8, "all of it is stored");
    assert_eq!(report.new_posts, 2, "bob's thread and his reply");
    assert_eq!(alice.groups().await.unwrap()[0].unread, 2);

    // Nothing new, though they are still unread.
    let report = sync(&alice).await;
    assert_eq!((report.new_events(), report.new_posts), (0, 0));

    // One more, and one in a thread that is muted by then.
    let quiet = start("Quiet", &bob, 2 * HOUR);
    publish(&url, std::slice::from_ref(&quiet)).await;
    assert_eq!(sync(&alice).await.new_posts, 1);
    alice.mute(Mute::Thread(quiet.id)).await.unwrap();
    publish(&url, &[answer(&quiet, &bob, HOUR), answer(&t, &bob, HOUR)]).await;
    assert_eq!(sync(&alice).await.new_posts, 1);
}

/// Replies to you count in any group. What else is there doesn't, though
/// the posts above a reply are fetched with it.
#[tokio::test]
async fn replies_to_you_count_in_groups_you_dont_follow() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let [bob, carol] = std::array::from_fn(|_| Keys::generate());
    let music = GroupName::parse("rec.music").unwrap();

    // Carol answers Alice there, and mentions her in a thread of Bob's.
    // In the group Alice follows, Carol answers her too.
    let mine = alice.post_thread(&music, "Bach", "Which?").await.unwrap();
    let here = alice.post_thread(&lisp(), "Macros", "Why?").await.unwrap();
    assert_eq!(sync(&alice).await.new_posts, 0, "your own are read");
    let theirs = aged(thread(&music, "Brahms", "Text."), &bob, 2 * HOUR);
    let call = format!("Ask nostr:{}.", alice.npub());
    let me = Tag::public_key(alice.public_key());
    let events = [
        theirs.clone(),
        aged(
            reply(&mine, &mine, "BWV 140.", None, None).unwrap(),
            &carol,
            0,
        ),
        aged(
            reply(&theirs, &theirs, &call, None, None)
                .unwrap()
                .tags([me]),
            &carol,
            HOUR,
        ),
        aged(
            reply(&here, &here, "Why not?", None, None).unwrap(),
            &carol,
            0,
        ),
    ];
    publish(&url, &events).await;
    let report = sync(&alice).await;
    assert_eq!((report.replies.len(), report.mentions.len()), (2, 1));
    assert_eq!(report.new_posts, 3, "each once, and not Bob's");
}
