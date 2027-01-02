//! Who has posted, by their first post. The list reads only the local
//! store, so these tests put the posts there themselves, each with a time of
//! its own, and need no relay.

mod common;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::store::Store;
use kremvax_client::{
    GroupName, Kremvax, Mute, PeopleList, PeopleQuery, PostQuery, ReadingMode, identity,
};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

fn group(name: &str) -> GroupName {
    GroupName::parse(name).unwrap()
}

/// Alice, who follows comp.lang.lisp, and her key, to write as she would in
/// another client.
async fn alice(dir: &TempDir) -> (Kremvax, Keys) {
    let nowhere = RelayUrl::parse("ws://127.0.0.1:9").unwrap();
    let k = person(dir, "alice", &[nowhere]).await;
    let keys = identity::load(&k.paths().secret_key_file()).unwrap();
    (k, keys)
}

/// As if a sync had brought `events`.
async fn arrive(k: &Kremvax, events: &[&Event]) {
    let store = Store::open(&k.paths().events_db()).await.unwrap();
    for event in events {
        assert!(store.save(event).await.unwrap());
    }
}

fn starts(group: &GroupName, body: &str, keys: &Keys, ago: u64) -> Event {
    aged(thread(group, body, body), keys, ago)
}

fn answer(root: &Event, parent: &Event, body: &str, keys: &Keys, ago: u64) -> Event {
    aged(reply(root, parent, body, None, None).unwrap(), keys, ago)
}

fn everyone() -> PeopleQuery {
    PeopleQuery::default()
}

fn under(prefix: &str) -> PeopleQuery {
    PeopleQuery {
        prefix: Some(group(prefix)),
        ..everyone()
    }
}

/// The people `query` finds. Each must have as many posts as the list of
/// that person's posts has, which covers the same groups and mutes.
async fn list(k: &Kremvax, query: PeopleQuery) -> PeopleList {
    let found = k.people(&query).await.unwrap();
    for p in &found.people {
        let posts = PostQuery {
            prefix: query.prefix.clone(),
            by: Some(p.author.pubkey),
            muted: query.muted,
            ..PostQuery::default()
        };
        let posts = k.posts(&posts).await.unwrap();
        assert_eq!(p.posts, posts.total, "{p:?}");
        assert_eq!(p.last_post_at, posts.posts[0].created_at);
        assert_eq!(p.first_post_at, posts.posts[p.posts - 1].created_at);
        assert_eq!(p.muted, posts.posts.iter().all(|p| p.muted));
    }
    found
}

/// Whom `found` lists, in order, and how many posts each has.
fn who(found: &PeopleList) -> Vec<(PublicKey, usize)> {
    let people = found.people.iter();
    people.map(|p| (p.author.pubkey, p.posts)).collect()
}

/// How many were left out: muted, hidden by the reading mode, deleted.
fn left_out(found: &PeopleList) -> (usize, usize, usize) {
    (found.muted, found.unknown, found.deleted)
}

#[tokio::test]
async fn whoever_posted_first_comes_first() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let none = list(&k, everyone()).await;
    assert_eq!((who(&none), left_out(&none)), (vec![], (0, 0, 0)));

    let [bob, carol, dave] = [(); 3].map(|_| Keys::generate());
    let (rust, music) = (group("comp.lang.rust"), group("rec.music"));
    let t = starts(&lisp(), "Macros?", &bob, 9 * DAY);
    let mine = answer(&t, &t, "Both.", &me, 8 * DAY);
    // Carol's first post is in a group Alice doesn't follow.
    let bach = starts(&music, "Which cantata?", &carol, 7 * DAY);
    let c1 = answer(&t, &mine, "Why?", &carol, 2 * DAY);
    let c2 = answer(&t, &c1, "I see.", &carol, DAY);
    let traits = starts(&rust, "Traits?", &bob, HOUR);
    // In the other clients Dave uses, `music` is a hashtag.
    let hashtag = starts(&group("music"), "New song!", &dave, 20 * DAY);
    // And the thread he answers here isn't stored.
    let lost = starts(&rust, "Lost", &carol, 19 * DAY);
    let lost = answer(&lost, &lost, "Found.", &dave, 18 * DAY);
    arrive(&k, &[&c2, &traits, &hashtag, &bach, &t, &lost, &mine, &c1]).await;

    let found = list(&k, everyone()).await;
    let [b, m, c] = [&bob, &me, &carol].map(|keys| keys.public_key());
    assert_eq!(who(&found), [(b, 2), (m, 1), (c, 3)]);
    assert_eq!(left_out(&found), (0, 0, 0));
    assert_eq!((found.posts(), found.groups()), (6, 3));
    assert_eq!(found.people[1].author.name, "alice");
    let carols = &found.people[2];
    assert_eq!(carols.first_post_at, bach.created_at);
    assert_eq!(carols.last_post_at, c2.created_at);
    assert_eq!(carols.groups, [lisp(), music.clone()]);

    // In a branch, only what they posted there counts.
    let found = list(&k, under("comp")).await;
    assert_eq!(who(&found), [(b, 2), (m, 1), (c, 2)]);
    assert_eq!((found.posts(), found.groups()), (5, 2));
    assert_eq!(found.people[2].first_post_at, c1.created_at);
    assert_eq!(who(&list(&k, under("rec.music")).await), [(c, 1)]);
    assert!(who(&list(&k, under("sci")).await).is_empty());
    assert!(who(&list(&k, under("music")).await).is_empty());

    // A hashtag is a group for those who follow it.
    k.subscribe(&group("music")).unwrap();
    assert_eq!(
        who(&list(&k, everyone()).await)[0],
        (dave.public_key(), 1),
        "his first post is the oldest"
    );
}

#[tokio::test]
async fn the_order_is_the_same_every_time() {
    let dir = tempfile::tempdir().unwrap();
    let (k, _) = alice(&dir).await;
    // Ten people who posted in the same second, one of them twice.
    let now = Timestamp::now();
    let mut keys: Vec<Keys> = (0..10).map(|_| Keys::generate()).collect();
    let post = |body: &str, keys: &Keys| {
        let post = thread(&lisp(), body, body).custom_created_at(now);
        post.finalize(keys).unwrap()
    };
    let mut posts: Vec<Event> = keys.iter().map(|keys| post("Hello.", keys)).collect();
    posts.push(post("Again.", &keys[4]));
    arrive(&k, &posts.iter().collect::<Vec<_>>()).await;

    let busy = keys.remove(4).public_key();
    let mut others: Vec<PublicKey> = keys.iter().map(Keys::public_key).collect();
    others.sort_unstable();
    let expected: Vec<(PublicKey, usize)> = std::iter::once((busy, 2))
        .chain(others.into_iter().map(|pubkey| (pubkey, 1)))
        .collect();
    for _ in 0..3 {
        assert_eq!(who(&list(&k, everyone()).await), expected);
    }
}

#[tokio::test]
async fn people_who_deleted_or_were_muted_are_left_out_and_counted() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let [bob, carol, dave, eve] = [(); 4].map(|_| Keys::generate());
    let t = starts(&lisp(), "Macros?", &me, 9 * HOUR);
    let b1 = answer(&t, &t, "Functions.", &bob, 8 * HOUR);
    let u = starts(&lisp(), "Lambda?", &carol, 7 * HOUR);
    let b2 = answer(&u, &u, "Hm.", &bob, 6 * HOUR);
    let d1 = answer(&u, &u, "Ha.", &dave, 5 * HOUR);
    let e1 = answer(&t, &t, "Never mind.", &eve, 4 * HOUR);
    let gone = |event: &Event, keys: &Keys| {
        let request = EventBuilder::new(Kind::EventDeletion, "").tag(Tag::event(event.id));
        aged(request, keys, HOUR)
    };
    // Only who wrote a post can delete it.
    let meddling = gone(&d1, &eve);
    arrive(&k, &[&t, &b1, &u, &b2, &d1, &e1, &meddling]).await;
    let [a, b, c, d, e] = [&me, &bob, &carol, &dave, &eve].map(|keys| keys.public_key());
    let all = [(a, 1), (b, 2), (c, 1), (d, 1), (e, 1)];
    assert_eq!(who(&list(&k, everyone()).await), all);

    // Eve takes back all she wrote, and Bob the first of his two posts.
    arrive(&k, &[&gone(&e1, &eve), &gone(&b1, &bob)]).await;
    let found = list(&k, everyone()).await;
    assert_eq!(who(&found), [(a, 1), (c, 1), (b, 1), (d, 1)]);
    assert_eq!(left_out(&found), (0, 0, 1));
    assert_eq!(left_out(&list(&k, under("rec")).await), (0, 0, 0));

    // With Carol's thread muted, so is all that she, Bob and Dave wrote.
    let with_muted = || PeopleQuery {
        muted: true,
        ..everyone()
    };
    k.mute(Mute::Thread(u.id)).await.unwrap();
    let found = list(&k, everyone()).await;
    assert_eq!((who(&found), left_out(&found)), (vec![(a, 1)], (3, 0, 1)));
    let found = list(&k, with_muted()).await;
    assert_eq!(who(&found), [(a, 1), (c, 1), (b, 1), (d, 1)]);
    assert_eq!(left_out(&found), (0, 0, 1), "nothing brings Eve back");
    let muted: Vec<bool> = found.people.iter().map(|p| p.muted).collect();
    assert_eq!(muted, [false, true, true, true]);

    // Bob writes in another thread. He is listed for that post alone, and
    // is not someone who wrote only in threads Alice muted.
    let b3 = answer(&t, &t, "Macros.", &bob, 2 * HOUR);
    arrive(&k, &[&b3]).await;
    let found = list(&k, everyone()).await;
    assert_eq!(who(&found), [(a, 1), (b, 1)]);
    assert_eq!(found.people[1].first_post_at, b3.created_at);
    assert_eq!(left_out(&found), (2, 0, 1));
    let found = list(&k, with_muted()).await;
    assert_eq!(who(&found), [(a, 1), (c, 1), (b, 2), (d, 1)]);
    assert!(!found.people[2].muted);
    k.unmute(Mute::Thread(u.id)).await.unwrap();

    k.mute(Mute::Author(b)).await.unwrap();
    let found = list(&k, everyone()).await;
    assert_eq!(who(&found), [(a, 1), (c, 1), (d, 1)]);
    assert_eq!(left_out(&found), (1, 0, 1));
}

#[tokio::test]
async fn the_reading_mode_leaves_out_those_it_hides_altogether() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let [bob, carol, dave] = [(); 3].map(|_| Keys::generate());
    let t = starts(&lisp(), "Macros?", &me, 9 * HOUR);
    // Alice answers Bob in this thread, so he is known there, and not in
    // Carol's, where he wrote before.
    let u = starts(&lisp(), "Lambda?", &carol, 8 * HOUR);
    let b1 = answer(&u, &u, "Hm.", &bob, 7 * HOUR);
    let b2 = answer(&t, &t, "Functions.", &bob, 6 * HOUR);
    let mine = answer(&t, &b2, "Why?", &me, 5 * HOUR);
    let d1 = answer(&t, &t, "Neither.", &dave, 4 * HOUR);
    arrive(&k, &[&t, &u, &b1, &b2, &mine, &d1]).await;
    let [a, b, c, d] = [&me, &bob, &carol, &dave].map(|keys| keys.public_key());
    let found = list(&k, everyone()).await;
    assert_eq!(who(&found), [(a, 2), (c, 1), (b, 2), (d, 1)]);

    for mode in [ReadingMode::Collapse, ReadingMode::Trusted] {
        k.set_reading_mode(mode).unwrap();
        let found = list(&k, everyone()).await;
        assert_eq!(found.mode, mode);
        // All of Bob's posts count, from the first on, as in a list of his.
        assert_eq!(who(&found), [(a, 2), (b, 2)]);
        assert_eq!(found.people[1].first_post_at, b1.created_at);
        assert_eq!(left_out(&found), (0, 2, 0));
    }

    // Someone muted is not someone unknown, and --all is about mutes, not
    // about the reading mode.
    k.mute(Mute::Author(d)).await.unwrap();
    assert_eq!(left_out(&list(&k, everyone()).await), (1, 1, 0));
    let with_muted = PeopleQuery {
        muted: true,
        ..everyone()
    };
    let found = list(&k, with_muted).await;
    assert_eq!(who(&found), [(a, 2), (b, 2), (d, 1)]);
    assert_eq!(left_out(&found), (0, 1, 0));
}
