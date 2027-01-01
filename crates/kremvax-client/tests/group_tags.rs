//! The group a like, a like taken back and a request to delete a post are
//! tagged with (spec sections 4.3, 4.5 and 4.7), and finding them by it on
//! rust-nostr's in-process relay.

mod common;

use common::*;
use kremvax_client::kremvax_core::{like, liked, reply, thread};
use kremvax_client::store::Store;
use kremvax_client::{GroupName, Kremvax, Paths};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

const LISP: &[&str] = &["comp", "comp.lang", "comp.lang.lisp"];

/// A kind 1111 event as another client may write it.
fn comment(tags: &[[&str; 2]], keys: &Keys) -> Event {
    let tags = tags.iter().map(|t| Tag::parse(*t).unwrap());
    EventBuilder::new(Kind::Comment, "Hi.")
        .tags(tags)
        .finalize(keys)
        .unwrap()
}

struct Case {
    what: &'static str,
    /// What else is stored: the thread, where it is.
    stored: Vec<Event>,
    post: Event,
    /// The `t` tags of whatever is about the post.
    expected: &'static [&'static str],
}

/// A post by `keys` of every sort that has a group of its own way.
fn cases(keys: &Keys) -> Vec<Case> {
    let other = Keys::generate();
    let case = |what, stored: &[&Event], post: Event, expected| Case {
        what,
        stored: stored.iter().map(|e| (*e).clone()).collect(),
        post,
        expected,
    };
    let to = |t: &Event| {
        reply(t, t, "Yes.", None, None)
            .unwrap()
            .finalize(keys)
            .unwrap()
    };
    let start = |author: &Keys| {
        thread(&lisp(), "Macros", "Macros?")
            .finalize(author)
            .unwrap()
    };
    let t = start(&other);
    let id = t.id.to_hex();
    // Threads from other clients: without index tags, and with the hashtags
    // in the post's text.
    let bare = |author: &Keys| comment(&[["I", "#comp.lang.lisp"]], author);
    let hashtags = |author: &Keys| {
        let tags = [["I", "#comp.lang.lisp"], ["t", "lisp"], ["t", "comp.lang"]];
        comment(&tags, author)
    };
    let (bare_t, hashtags_t) = (bare(&other), hashtags(&other));
    let one_word = |author: &Keys| comment(&[["I", "#asknostr"], ["t", "asknostr"]], author);
    let one_word_t = one_word(&other);
    vec![
        case("thread", &[], start(keys), LISP),
        case("reply", &[&t], to(&t), LISP),
        case(
            "loose reply",
            &[&t],
            comment(&[["I", "#comp.lang.lisp"], ["e", &id]], keys),
            LISP,
        ),
        case(
            "loose reply, its thread not stored",
            &[],
            comment(&[["I", "#comp.lang.lisp"], ["e", &id]], keys),
            LISP,
        ),
        case("another client's thread", &[], bare(keys), LISP),
        case("the same with hashtags", &[], hashtags(keys), LISP),
        case("reply to another client's", &[&bare_t], to(&bare_t), LISP),
        // It carries the thread's hashtags, which aren't copied further.
        case(
            "reply to one with hashtags",
            &[&hashtags_t],
            to(&hashtags_t),
            LISP,
        ),
        // The thread decides, and not the reply's own tags.
        case(
            "reply tagged with another group",
            &[&t],
            comment(&[["E", &id], ["t", "rec"], ["t", "rec.music"]], keys),
            LISP,
        ),
        case("reply, its thread not stored", &[], to(&t), LISP),
        case(
            "the same without index tags",
            &[],
            comment(&[["E", &id]], keys),
            &[],
        ),
        case(
            "the same with hashtags only",
            &[],
            comment(&[["E", &id], ["t", "lisp"], ["t", "comp.lang"]], keys),
            &[],
        ),
        case("one-word group", &[], one_word(keys), &["asknostr"]),
        case(
            "reply in a one-word group",
            &[&one_word_t],
            to(&one_word_t),
            &["asknostr"],
        ),
    ]
}

/// Someone with the key `keys`, and the store of theirs to put events in.
async fn with_store(dir: &TempDir, keys: &Keys) -> (Kremvax, Store) {
    let paths = Paths::in_dir(dir.path().join("home"));
    let Ok(nsec) = keys.secret_key().to_bech32();
    let relay = RelayUrl::parse("ws://127.0.0.1:1").unwrap();
    let k = Kremvax::import(paths.clone(), &nsec, &[relay])
        .await
        .unwrap();
    (k, Store::open(&paths.events_db()).await.unwrap())
}

fn values<'a>(event: &'a Event, name: &str) -> Vec<&'a str> {
    let tags = event.tags.iter().filter(|t| t.kind() == name);
    tags.filter_map(|t| t.content()).collect()
}

/// The newest event in the outbox.
fn last_queued(k: &Kremvax) -> Event {
    k.outbox().unwrap().pop().unwrap().event
}

#[tokio::test]
async fn likes_and_likes_taken_back_carry_the_group_of_the_post() {
    let (bob, author) = (Keys::generate(), Keys::generate());
    for case in cases(&author) {
        let dir = tempfile::tempdir().unwrap();
        let (k, store) = with_store(&dir, &bob).await;
        for event in case.stored.iter().chain([&case.post]) {
            store.save(event).await.unwrap();
        }

        assert!(k.like(&case.post.id).await.unwrap(), "{}", case.what);
        let like = last_queued(&k);
        assert_eq!(liked(&like), Some(case.post.id), "{}", case.what);
        assert_eq!(values(&like, "t"), case.expected, "{}", case.what);

        assert!(k.unlike(&case.post.id).await.unwrap(), "{}", case.what);
        let request = last_queued(&k);
        assert_eq!(request.kind, Kind::EventDeletion);
        assert_eq!(values(&request, "e"), [like.id.to_hex()], "{}", case.what);
        assert_eq!(values(&request, "k"), ["7"], "{}", case.what);
        assert_eq!(values(&request, "t"), case.expected, "{}", case.what);
    }
}

#[tokio::test]
async fn deletion_requests_carry_the_group_of_the_post() {
    let bob = Keys::generate();
    for case in cases(&bob) {
        let dir = tempfile::tempdir().unwrap();
        let (k, store) = with_store(&dir, &bob).await;
        for event in case.stored.iter().chain([&case.post]) {
            store.save(event).await.unwrap();
        }
        let request = k.delete(&case.post.id).await.unwrap();
        assert_eq!(last_queued(&k), request);
        assert_eq!(
            values(&request, "e"),
            [case.post.id.to_hex()],
            "{}",
            case.what
        );
        assert_eq!(values(&request, "k"), ["1111"], "{}", case.what);
        assert_eq!(values(&request, "t"), case.expected, "{}", case.what);
    }
}

#[tokio::test]
async fn taking_back_a_like_from_an_older_version_says_the_group() {
    let bob = Keys::generate();
    let dir = tempfile::tempdir().unwrap();
    let (k, store) = with_store(&dir, &bob).await;
    let t = thread(&lisp(), "Macros", "Macros?")
        .finalize(&Keys::generate())
        .unwrap();
    let old = aged(like(&t, None, None), &bob, DAY);
    assert!(values(&old, "t").is_empty());
    for event in [&t, &old] {
        store.save(event).await.unwrap();
    }

    assert!(k.unlike(&t.id).await.unwrap());
    let request = last_queued(&k);
    assert_eq!(values(&request, "e"), [old.id.to_hex()]);
    assert_eq!(values(&request, "t"), LISP);
}

#[tokio::test]
async fn a_relay_finds_them_by_the_group_and_the_names_above_it() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let bob = person(&dir, "bob", std::slice::from_ref(&url)).await;
    let t = alice
        .post_thread(&lisp(), "Macros", "Macros?")
        .await
        .unwrap();
    let r = alice.post_reply(&t.id, None, "Never mind.").await.unwrap();
    // In another group, which the questions must not find.
    let bach = GroupName::parse("rec.music.bach").unwrap();
    let elsewhere = alice.post_thread(&bach, "Fugues", "Fugues?").await.unwrap();
    bob.subscribe(&bach).unwrap();
    sync(&alice).await;
    sync(&bob).await;

    for id in [&t.id, &r.id, &elsewhere.id] {
        assert!(bob.like(id).await.unwrap());
    }
    // Send the like, so that there is one on the relay to take back.
    sync(&bob).await;
    assert!(bob.unlike(&r.id).await.unwrap());
    let taken_back = last_queued(&bob);
    sync(&bob).await;
    let deleted = alice.delete(&r.id).await.unwrap();
    sync(&alice).await;

    let ask = async |kind: u16, name: &str| {
        let filter = format!(r##"{{"kinds":[{kind}],"#t":["{name}"]}}"##);
        let found = fetch(&url, Filter::from_json(filter).unwrap()).await;
        let mut ids: Vec<EventId> = found.iter().map(|e| e.id).collect();
        ids.sort();
        (found, ids)
    };
    let mut requests = [taken_back.id, deleted.id];
    requests.sort();
    for name in LISP {
        let (likes, _) = ask(7, name).await;
        let posts: Vec<_> = likes.iter().map(liked).collect();
        assert_eq!(posts, [Some(t.id)], "{name}");
        assert_eq!(ask(5, name).await.1, requests, "{name}");
    }
    let (likes, _) = ask(7, "rec").await;
    assert_eq!(
        likes.iter().map(liked).collect::<Vec<_>>(),
        [Some(elsewhere.id)]
    );
    assert!(ask(5, "rec").await.1.is_empty());
}
