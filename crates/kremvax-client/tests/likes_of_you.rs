//! Likes of the user's posts (`docs/likes.md`, phase 2), through
//! rust-nostr's in-process relay: in any group, subscribed or not, what is
//! news and what isn't, and a flood of them.

mod common;

use common::*;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::{
    GroupName, Kremvax, LikedPost, LikesOfYou, Mute, Paths, ProfileUpdate, ReadingMode,
    ScanOptions, SyncOptions,
};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

fn test_group() -> GroupName {
    GroupName::parse("test.kremvax").unwrap()
}

/// Someone who uses `keys`, made elsewhere, and subscribes to nothing.
async fn importer(dir: &TempDir, keys: &Keys, relays: &[RelayUrl]) -> Kremvax {
    let secret = keys.secret_key().to_secret_hex();
    Kremvax::import(Paths::in_dir(dir.path().join("importer")), &secret, relays)
        .await
        .unwrap()
}

/// Bring what is in `test.kremvax` here, as Browse does.
async fn look_into_test(k: &Kremvax) {
    let opts = ScanOptions {
        timeout: opts().timeout,
        ..ScanOptions::default()
    };
    k.scan_with(Some(&test_group()), &opts).await.unwrap();
}

fn plus(post: &Event, keys: &Keys, ago: u64) -> Event {
    aged(like(post, None, None), keys, ago)
}

fn profile(name: &str, keys: &Keys) -> Event {
    let metadata = Metadata::new().name(name);
    aged(
        EventBuilder::new(Kind::Metadata, metadata.as_json()),
        keys,
        5 * DAY,
    )
}

/// `new/count: who` of a post, those whose likes are new first.
fn line(post: &LikedPost) -> String {
    format!("{}/{}: {}", post.new, post.likes.count, post.who())
}

fn lines(likes: &LikesOfYou) -> Vec<String> {
    likes.posts.iter().map(line).collect()
}

async fn liked(k: &Kremvax) -> LikesOfYou {
    k.likes_of_you().await.unwrap()
}

/// Whether sync keeps a position for `post` of its own.
fn has_position(k: &Kremvax, post: &EventId) -> bool {
    k.sync_positions()
        .unwrap()
        .iter()
        .any(|p| p.filter == format!("reactions to {}", post.to_hex()))
}

#[tokio::test]
async fn a_like_is_news_once_whatever_you_subscribe_to() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let you = person_in(&dir, "you", std::slice::from_ref(&url), &test_group()).await;
    let nooga = person_in(&dir, "nooga", std::slice::from_ref(&url), &test_group()).await;
    nooga.unsubscribe(&test_group()).unwrap();

    let t = nooga
        .post_thread(&test_group(), "This is a test", "Hello Kremvax!")
        .await
        .unwrap();
    let report = sync(&nooga).await;
    assert!(report.groups.is_empty() && report.likes.is_empty());
    assert!(liked(&nooga).await.posts.is_empty());

    sync(&you).await;
    you.like(&t.id).await.unwrap();
    sync(&you).await;
    // Your own like isn't one of your posts being liked.
    assert!(liked(&you).await.posts.is_empty());

    let report = sync(&nooga).await;
    assert_eq!(report.likes.len(), 1);
    assert_eq!(line(&report.likes[0]), "1/1: you");
    let seen = liked(&nooga).await;
    assert_eq!(
        (seen.new_posts(), lines(&seen)),
        (1, vec!["1/1: you".into()])
    );
    let post = &seen.posts[0];
    assert_eq!((post.id, post.thread), (t.id, t.id));
    assert_eq!(post.group, test_group());
    assert_eq!(post.subject, "This is a test");
    assert_eq!(post.excerpt, "Hello Kremvax!");

    // Reading the thread doesn't clear it; seeing the list does. The post
    // stays listed.
    nooga.mark_read(&[t.id]).unwrap();
    assert_eq!(liked(&nooga).await.new_posts(), 1);
    nooga.mark_likes_seen(&seen).unwrap();
    let after = liked(&nooga).await;
    assert_eq!(
        (after.new_posts(), lines(&after)),
        (0, vec!["0/1: you".into()])
    );

    // The next sync finds nothing more.
    let report = sync(&nooga).await;
    assert_eq!(report.new_events(), 0);
    assert!(report.likes.is_empty());

    // Taking it back isn't news, and leaves nothing to list.
    you.unlike(&t.id).await.unwrap();
    sync(&you).await;
    assert!(sync(&nooga).await.likes.is_empty());
    assert!(liked(&nooga).await.posts.is_empty());

    // Liking it again is listed, but isn't news.
    you.like(&t.id).await.unwrap();
    sync(&you).await;
    assert!(sync(&nooga).await.likes.is_empty());
    assert_eq!(lines(&liked(&nooga).await), ["0/1: you"]);
}

#[tokio::test]
async fn changing_your_mind_before_it_is_seen_is_one_piece_of_news() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let bob = person(&dir, "bob", std::slice::from_ref(&url)).await;
    let t = alice
        .post_thread(&lisp(), "Macros", "Macros?")
        .await
        .unwrap();
    sync(&alice).await;
    sync(&bob).await;
    bob.like(&t.id).await.unwrap();
    sync(&bob).await;
    assert_eq!(sync(&alice).await.likes.len(), 1);

    bob.unlike(&t.id).await.unwrap();
    sync(&bob).await;
    sync(&alice).await;
    assert_eq!(liked(&alice).await.new_posts(), 0, "taken back, unseen");
    bob.like(&t.id).await.unwrap();
    sync(&bob).await;
    assert!(sync(&alice).await.likes.is_empty(), "announced already");
    let seen = liked(&alice).await;
    assert_eq!(lines(&seen), ["1/1: bob"]);
    alice.mark_likes_seen(&seen).unwrap();
    assert_eq!(liked(&alice).await.new_posts(), 0);

    // Alice subscribes to the group, so its posts are asked about there.
    assert!(!has_position(&alice, &t.id));
}

#[tokio::test]
async fn likes_from_before_are_listed_but_not_news() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let (me, bob, carol) = (Keys::generate(), Keys::generate(), Keys::generate());
    let old = aged(thread(&test_group(), "Old", "Old."), &me, 9 * DAY);
    let newer = aged(thread(&test_group(), "Newer", "Newer."), &me, 2 * DAY);
    publish(
        &url,
        &[
            profile("bob", &bob),
            profile("carol", &carol),
            old.clone(),
            newer.clone(),
            plus(&old, &bob, 8 * DAY),
            plus(&newer, &bob, DAY),
        ],
    )
    .await;

    // Before the posts are here, there is nothing to ask about.
    let k = importer(&dir, &me, std::slice::from_ref(&url)).await;
    sync(&k).await;
    assert!(liked(&k).await.posts.is_empty());

    // Both are asked about from when they were written.
    look_into_test(&k).await;
    let report = sync(&k).await;
    assert!(report.likes.is_empty());
    let seen = liked(&k).await;
    assert_eq!(lines(&seen), ["0/1: bob", "0/1: bob"]);
    assert_eq!((seen.posts[0].id, seen.posts[1].id), (newer.id, old.id));
    assert!(has_position(&k, &old.id) && has_position(&k, &newer.id));

    // A like made from now on is news. It is named first, and moves its
    // post up.
    publish(&url, &[plus(&old, &carol, 0)]).await;
    let report = sync(&k).await;
    assert_eq!(report.new_events(), 2, "the like, and carol's profile");
    assert_eq!(line(&report.likes[0]), "1/2: carol and bob");
    assert_eq!(report.likes[0].who_new(), "carol");
    assert_eq!(lines(&liked(&k).await), ["1/2: carol and bob", "0/1: bob"]);

    // Opening the home again changes nothing.
    let paths = k.paths().clone();
    drop(k);
    let k = Kremvax::open(paths).await.unwrap();
    assert_eq!(lines(&liked(&k).await), ["1/2: carol and bob", "0/1: bob"]);
}

#[tokio::test]
async fn your_mutes_and_reading_mode_decide_what_is_news() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    let keys = || Keys::generate();
    let (friend, asker, stranger, spammer) = (keys(), keys(), keys(), keys());
    let mine = reader
        .post_thread(&lisp(), "Macros", "Macros?")
        .await
        .unwrap();
    let other = reader
        .post_thread(&lisp(), "Loops", "Loops?")
        .await
        .unwrap();
    let gone = reader
        .post_thread(&lisp(), "Oops", "Never mind.")
        .await
        .unwrap();
    // The asker is known in the first thread, since the reader answers.
    let q = aged(reply(&mine, &mine, "Why?", None, None).unwrap(), &asker, 0);
    publish(
        &url,
        &[
            profile("friend", &friend),
            profile("asker", &asker),
            profile("stranger", &stranger),
            profile("spammer", &spammer),
            q.clone(),
        ],
    )
    .await;
    sync(&reader).await;
    reader.trust(friend.public_key()).await.unwrap();
    reader
        .post_reply(&q.id, None, "For control flow.")
        .await
        .unwrap();
    reader.delete(&gone.id).await.unwrap();
    let likes = [
        plus(&mine, &stranger, 0),
        plus(&mine, &asker, 0),
        plus(&mine, &friend, 0),
        plus(&other, &spammer, 0),
        plus(&gone, &friend, 0),
    ];
    publish(&url, &likes).await;
    assert_eq!(sync(&reader).await.likes.len(), 2);

    let seen = liked(&reader).await;
    assert_eq!((seen.posts.len(), seen.new_posts()), (2, 2));
    let first = |seen: &LikesOfYou| {
        let post = seen.posts.iter().find(|p| p.id == mine.id).unwrap();
        (
            post.new,
            post.likes.count,
            post.likes.people[0].name.clone(),
        )
    };
    assert_eq!(first(&seen), (3, 3, "friend".to_string()));

    // Someone muted brings no news, and their post isn't listed for them.
    let spam = Mute::Author(spammer.public_key());
    reader.mute(spam).await.unwrap();
    let seen = liked(&reader).await;
    assert_eq!((seen.posts.len(), seen.new_posts(), seen.muted), (1, 1, 1));
    reader.unmute(spam).await.unwrap();

    // Nor do people the reading mode hides. The asker is known there.
    reader.set_reading_mode(ReadingMode::Collapse).unwrap();
    let seen = liked(&reader).await;
    assert_eq!((seen.posts.len(), seen.unknown), (1, 2));
    assert_eq!(first(&seen), (2, 2, "friend".to_string()));

    // Seeing the list settles the likes it left out as well.
    reader.mark_likes_seen(&seen).unwrap();
    reader.set_reading_mode(ReadingMode::Everyone).unwrap();
    let seen = liked(&reader).await;
    assert_eq!((seen.posts.len(), seen.new_posts()), (2, 0));

    // A muted thread is left out, whoever likes the post.
    reader.mute(Mute::Thread(mine.id)).await.unwrap();
    let seen = liked(&reader).await;
    assert_eq!((seen.posts.len(), seen.muted), (1, 3));
    assert_eq!(seen.posts[0].id, other.id);
}

#[tokio::test]
async fn a_flood_is_one_post_with_news_and_doesnt_crowd_out_your_friends() {
    let limited = SyncOptions {
        max_reactions: 40,
        ..opts()
    };
    let relay = LocalRelay::builder()
        .rate_limit(RateLimit {
            max_reqs: 500,
            notes_per_minute: 100_000,
        })
        .build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let k = Kremvax::init(
        Paths::in_dir(dir.path().join("k")),
        std::slice::from_ref(&url),
    )
    .await
    .unwrap();
    k.set_profile(&ProfileUpdate {
        name: Some("k".into()),
        ..ProfileUpdate::default()
    })
    .await
    .unwrap();
    let friend = Keys::generate();
    let t = k
        .post_thread(&test_group(), "Buy a watch?", "Which one?")
        .await
        .unwrap();
    k.trust(friend.public_key()).await.unwrap();
    k.sync_with(&limited).await.unwrap();

    // The friend's like is older than every like of the flood. (Their dates
    // are ahead, within what clocks may differ by.)
    let now = Timestamp::now().as_secs();
    let mut events = vec![profile("friend", &friend), plus(&t, &friend, 0)];
    events.extend((0..100).map(|n| {
        like(&t, None, None)
            .custom_created_at(Timestamp::from(now + 60 + n))
            .finalize(&Keys::generate())
            .unwrap()
    }));
    publish(&url, &events).await;

    let report = k.sync_with(&limited).await.unwrap();
    let problems = &report.relays[0].problems;
    assert!(
        problems
            .iter()
            .any(|p| p.contains("more than 40 likes") && p.contains("to your posts")),
        "{problems:?}"
    );
    assert_eq!(report.likes.len(), 1);
    let seen = liked(&k).await;
    assert_eq!((seen.new_posts(), seen.posts[0].new), (1, 41));
    assert_eq!(seen.posts[0].likes.people[0].name, "friend");
    assert_eq!(seen.posts[0].who_new(), "friend ✓ and 40 others");

    // Hidden, the flood is nothing at all.
    k.set_reading_mode(ReadingMode::Trusted).unwrap();
    let seen = liked(&k).await;
    assert_eq!(
        (lines(&seen), seen.unknown),
        (vec!["1/1: friend ✓".into()], 40)
    );
}
