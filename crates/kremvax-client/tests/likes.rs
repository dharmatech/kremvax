//! Likes (`docs/likes.md`), through rust-nostr's in-process relay: liking
//! and taking it back, whose likes count, and a flood of them.

mod common;

use common::*;
use kremvax_client::kremvax_core::{like, liked, reply, thread};
use kremvax_client::{Error, Kremvax, Likes, Mute, ReadingMode, SyncOptions};
use nostr_sdk::prelude::*;

/// How a post is liked, as `k` sees it.
async fn likes(k: &Kremvax, post: &EventId) -> Likes {
    let view = k.thread(post).await.unwrap();
    let found = view.posts.into_iter().find(|p| p.id == *post);
    found.unwrap().likes
}

/// The names of the people whose likes count, in order.
async fn likers(k: &Kremvax, post: &EventId) -> Vec<String> {
    let likes = likes(k, post).await;
    assert_eq!(likes.count, likes.people.len());
    likes.people.into_iter().map(|a| a.name).collect()
}

fn reaction(post: &Event, content: &str, keys: &Keys, ago: u64) -> Event {
    let tags = like(post, None, None).finalize(keys).unwrap().tags;
    aged(
        EventBuilder::new(Kind::Reaction, content).tags(tags),
        keys,
        ago,
    )
}

fn profile(name: &str, keys: &Keys) -> Event {
    let metadata = Metadata::new().name(name);
    aged(
        EventBuilder::new(Kind::Metadata, metadata.as_json()),
        keys,
        5 * DAY,
    )
}

#[tokio::test]
async fn a_like_reaches_others_and_can_be_taken_back() {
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
    assert_eq!(likes(&bob, &t.id).await.count, 0);

    // It counts at once, before it is sent, and only once.
    assert!(bob.like(&t.id).await.unwrap());
    assert!(!bob.like(&t.id).await.unwrap());
    let seen = likes(&bob, &t.id).await;
    assert!(seen.mine);
    assert_eq!((seen.count, seen.people[0].name.as_str()), (1, "bob"));
    let queued = bob.outbox().unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(
        kremvax_client::view::describe_event(&queued[0].event),
        "like"
    );
    sync(&bob).await;

    let sent = fetch(&url, Filter::new().kind(Kind::Reaction)).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(liked(&sent[0]), Some(t.id));

    // Alice sees it, by name.
    sync(&alice).await;
    let seen = likes(&alice, &t.id).await;
    assert!(!seen.mine);
    assert_eq!((seen.count, seen.people[0].name.as_str()), (1, "bob"));
    // Nothing is fetched twice.
    assert_eq!(sync(&alice).await.new_events(), 0);

    // Taking it back reaches Alice, who has the like already.
    assert!(bob.unlike(&t.id).await.unwrap());
    assert!(!bob.unlike(&t.id).await.unwrap());
    assert_eq!(likes(&bob, &t.id).await.count, 0);
    let queued = bob.outbox().unwrap();
    assert_eq!(
        kremvax_client::view::describe_event(&queued[0].event),
        "taking back a like"
    );
    sync(&bob).await;
    sync(&alice).await;
    assert_eq!(likes(&alice, &t.id).await.count, 0);

    // And Bob can like it again.
    assert!(bob.like(&t.id).await.unwrap());
    sync(&bob).await;
    sync(&alice).await;
    assert_eq!(likers(&alice, &t.id).await, ["bob"]);
}

#[tokio::test]
async fn changing_your_mind_quickly_leaves_what_you_chose_last() {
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

    // All within a second or so: each like has to be an event of its own,
    // or the request to delete the one before would cover it.
    for _ in 0..3 {
        assert!(bob.like(&t.id).await.unwrap());
        assert!(likes(&bob, &t.id).await.mine);
        assert!(bob.unlike(&t.id).await.unwrap());
        assert!(!likes(&bob, &t.id).await.mine);
    }
    let report = sync(&bob).await;
    assert!(report.unsent.is_empty(), "{:?}", report.unsent);
    assert!(
        fetch(&url, Filter::new().kind(Kind::Reaction))
            .await
            .is_empty(),
        "likes taken back before they were sent stay here"
    );
    sync(&alice).await;
    assert_eq!(likes(&alice, &t.id).await.count, 0);

    assert!(bob.like(&t.id).await.unwrap());
    let report = sync(&bob).await;
    assert!(report.unsent.is_empty(), "{:?}", report.unsent);
    sync(&alice).await;
    assert_eq!(likers(&alice, &t.id).await, ["bob"]);
}

#[tokio::test]
async fn some_posts_cant_be_liked() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let bob = person(&dir, "bob", std::slice::from_ref(&url)).await;
    let t = alice
        .post_thread(&lisp(), "Macros", "Macros?")
        .await
        .unwrap();
    assert!(matches!(alice.like(&t.id).await, Err(Error::LikeOwnPost)));
    assert!(matches!(bob.like(&t.id).await, Err(Error::NotFound(_))));

    // A like doesn't outlive the post.
    let r = alice.post_reply(&t.id, None, "Never mind.").await.unwrap();
    sync(&alice).await;
    sync(&bob).await;
    assert!(bob.like(&r.id).await.unwrap());
    sync(&bob).await;
    alice.delete(&r.id).await.unwrap();
    sync(&alice).await;
    sync(&bob).await;
    assert_eq!(likes(&bob, &r.id).await.count, 0);
    assert!(matches!(bob.like(&r.id).await, Err(Error::LikeDeleted(_))));
    assert!(bob.outbox().unwrap().is_empty());
}

#[tokio::test]
async fn a_like_counts_if_you_would_see_a_post_by_that_person() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    let keys = || Keys::generate();
    let (author, friend, asker, stranger, spammer) = (keys(), keys(), keys(), keys(), keys());

    let t = aged(thread(&lisp(), "Macros", "Macros?"), &author, 3 * DAY);
    // The asker is known in this thread, since the friend answers them.
    let q = aged(
        reply(&t, &t, "Why macros?", None, None).unwrap(),
        &asker,
        2 * DAY,
    );
    let a = aged(
        reply(&t, &q, "For control flow.", None, None).unwrap(),
        &friend,
        DAY,
    );
    publish(
        &url,
        &[
            profile("author", &author),
            profile("friend", &friend),
            profile("asker", &asker),
            profile("stranger", &stranger),
            profile("spammer", &spammer),
            t.clone(),
            q.clone(),
            a.clone(),
            // From the earliest on: a stranger twice, a spammer, the asker,
            // the friend, and the author, whose like of their own post
            // says nothing.
            reaction(&t, "+", &stranger, 5 * HOUR),
            reaction(&t, "", &stranger, 4 * HOUR),
            reaction(&t, "+", &spammer, 4 * HOUR),
            reaction(&t, "+", &asker, 3 * HOUR),
            reaction(&t, "+", &friend, 2 * HOUR),
            reaction(&t, "+", &author, HOUR),
            // Not likes, though stored.
            reaction(&a, "❤️", &asker, HOUR),
            reaction(&a, "-", &spammer, HOUR),
        ],
    )
    .await;
    sync(&reader).await;

    // Everyone counts, each once, the earliest first.
    assert_eq!(
        likers(&reader, &t.id).await,
        ["stranger", "spammer", "asker", "friend"]
    );
    assert_eq!(likes(&reader, &a.id).await.count, 0);

    // The people you trust are named first, and you before them.
    reader.trust(friend.public_key()).await.unwrap();
    reader.like(&t.id).await.unwrap();
    assert_eq!(
        likers(&reader, &t.id).await,
        ["reader", "friend", "stranger", "spammer", "asker"]
    );

    // Muted people don't count.
    reader
        .mute(Mute::Author(spammer.public_key()))
        .await
        .unwrap();
    let seen = likes(&reader, &t.id).await;
    assert_eq!((seen.count, seen.unknown, seen.muted), (4, 0, 1));

    // Nor, in the modes that hide them, do people you don't know. The
    // asker is known here.
    for mode in [ReadingMode::Collapse, ReadingMode::Trusted] {
        reader.set_reading_mode(mode).unwrap();
        assert_eq!(
            likers(&reader, &t.id).await,
            ["reader", "friend", "asker"],
            "{mode}"
        );
        let seen = likes(&reader, &t.id).await;
        assert_eq!((seen.count, seen.unknown, seen.muted), (3, 1, 1));
    }

    // It all comes back.
    reader.set_reading_mode(ReadingMode::Everyone).unwrap();
    reader
        .unmute(Mute::Author(spammer.public_key()))
        .await
        .unwrap();
    assert_eq!(likes(&reader, &t.id).await.count, 5);
}

#[tokio::test]
async fn a_like_taken_back_long_ago_doesnt_count() {
    // One relay honors the request to delete a like; the other still has
    // the like and never saw the request.
    let (one, two) = (
        MockRelay::run().await.unwrap(),
        MockRelay::run().await.unwrap(),
    );
    let (one, two) = (one.url().await, two.url().await);
    let dir = tempfile::tempdir().unwrap();
    let (author, bob) = (Keys::generate(), Keys::generate());
    let t = aged(thread(&lisp(), "Macros", "Macros?"), &author, 9 * DAY);
    let plus = reaction(&t, "+", &bob, 8 * DAY);
    let request = aged(
        EventBuilder::new(Kind::EventDeletion, "").tags([
            Tag::parse(["e", &plus.id.to_hex()]).unwrap(),
            Tag::parse(["k", "7"]).unwrap(),
        ]),
        &bob,
        7 * DAY,
    );
    // Something newer, so that the first relay's position is past the
    // request when the like turns up.
    let later = aged(thread(&lisp(), "Later", "Later."), &author, DAY);
    let gone = aged(
        EventBuilder::new(Kind::EventDeletion, "")
            .tags([Tag::parse(["e", &later.id.to_hex()]).unwrap()]),
        &author,
        HOUR,
    );
    publish(&one, &[t.clone(), later, request, gone]).await;
    publish(&two, &[t.clone(), plus]).await;

    let reader = person(&dir, "reader", std::slice::from_ref(&one)).await;
    sync(&reader).await;
    reader.add_relay(&two).unwrap();
    sync(&reader).await;
    // The first relay is asked about the like from when it was made.
    sync(&reader).await;
    assert_eq!(likes(&reader, &t.id).await.count, 0);
}

#[tokio::test]
async fn a_flood_of_likes_is_cut_short_but_not_your_friends() {
    // A small flood and a limit to match: the real limit is 2,000.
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
    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    let (author, friend) = (Keys::generate(), Keys::generate());
    let t = aged(thread(&lisp(), "Buy now", "Watches."), &author, 3 * DAY);
    let mut events = vec![
        profile("friend", &friend),
        t.clone(),
        // Older than every like of the flood.
        reaction(&t, "+", &friend, 2 * DAY),
    ];
    events.extend((0..100).map(|n| reaction(&t, "+", &Keys::generate(), HOUR + n)));
    publish(&url, &events).await;

    reader.trust(friend.public_key()).await.unwrap();
    let report = reader.sync_with(&limited).await.unwrap();
    assert!(
        report.relays[0]
            .problems
            .iter()
            .any(|p| p.contains("more than 40 likes")),
        "{:?}",
        report.relays[0].problems
    );
    let seen = likes(&reader, &t.id).await;
    assert_eq!(seen.count, 41);
    assert_eq!(seen.people[0].name, "friend");
    assert_eq!(seen.people.len(), kremvax_client::LIKERS_NAMED);
    // Only one of them has a name.
    let (named, others) = seen.named(5);
    assert_eq!((named.len(), others), (1, 40));

    // The rest isn't asked for again, and the reading mode drops them all.
    let report = reader.sync_with(&limited).await.unwrap();
    assert_eq!(report.new_events(), 0);
    assert!(report.relays[0].problems.is_empty());
    reader.set_reading_mode(ReadingMode::Collapse).unwrap();
    let seen = likes(&reader, &t.id).await;
    assert_eq!((seen.count, seen.unknown), (1, 40));
    assert_eq!(seen.people[0].name, "friend");
}
