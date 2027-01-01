//! Tests against a relay outside this process, such as strfry, khatru or
//! nostr-rs-relay running on your machine.
//!
//! They run only when `KREMVAX_TEST_RELAY` names the relay, and are
//! skipped otherwise:
//!
//! ```sh
//! KREMVAX_TEST_RELAY=ws://127.0.0.1:7777 cargo test -p kremvax-client --test real_relay
//! ```
//!
//! Each run posts to a new group under `test.kremvax`, from throwaway
//! identities, so runs do not see each other's posts. When a test ends,
//! pass or fail, it asks the relay to delete everything those identities
//! posted (run with `--nocapture` to see how much the relay still serves).
//! Do not point this at a public relay unless you mean to publish test
//! posts there.

mod common;

use std::collections::BTreeSet;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::time::Duration;

use common::*;
use futures::FutureExt;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::{GroupName, Kremvax, Paths, SyncOptions, identity};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(10);

/// The relay under test, or `None` to skip.
fn relay_under_test() -> Option<RelayUrl> {
    let url = std::env::var("KREMVAX_TEST_RELAY").ok()?;
    Some(RelayUrl::parse(&url).expect("KREMVAX_TEST_RELAY is not a relay URL"))
}

macro_rules! relay_or_skip {
    () => {
        match relay_under_test() {
            Some(url) => url,
            None => {
                eprintln!("skipped: set KREMVAX_TEST_RELAY to run this test");
                return;
            }
        }
    };
}

/// A group no earlier run has used.
fn fresh_group() -> GroupName {
    let tag = &Keys::generate().public_key().to_hex()[..10];
    GroupName::parse(&format!("test.kremvax.run{tag}")).unwrap()
}

/// A client connected to `url`, trying a few times: busy public relays
/// sometimes refuse a connection and accept the next one.
async fn connected(url: &RelayUrl) -> Client {
    let client = Client::default();
    client.add_relay(url).await.unwrap();
    for attempt in 1..=5 {
        let out = client.try_connect().timeout(TIMEOUT).await;
        if out.success.contains_key(url) {
            return client;
        }
        eprintln!(
            "could not connect to {url} (attempt {attempt}): {:?}",
            out.failed.get(url)
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    panic!("could not connect to {url}");
}

/// Publish events directly, the way another client would. Waits and
/// tries again when the relay says to slow down.
async fn publish(url: &RelayUrl, events: &[Event]) {
    let client = connected(url).await;
    for event in events {
        let mut tries = 0;
        loop {
            let out = client.send_event(event).await.unwrap();
            if !out.success.is_empty() {
                break;
            }
            let why: Vec<&String> = out.failed.values().collect();
            let limited = why.iter().any(|w| w.starts_with("rate-limited"));
            assert!(
                limited && tries < 300,
                "the relay refused an event: {why:?}"
            );
            tries += 1;
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    client.shutdown().await;
}

async fn fetch(url: &RelayUrl, filter: Filter) -> Vec<Event> {
    let client = connected(url).await;
    let events = client.fetch_events(filter).timeout(TIMEOUT).await.unwrap();
    client.shutdown().await;
    events.into_iter().collect()
}

async fn query(url: &RelayUrl, filter: Filter) -> Vec<EventId> {
    fetch(url, filter).await.into_iter().map(|e| e.id).collect()
}

/// Run a test body, then ask the relay to delete everything the test's
/// identities posted, even if the body failed. `raw` are keys the body
/// signs with directly; the people it creates in `dir` are found by name.
async fn with_cleanup(url: &RelayUrl, dir: &TempDir, raw: &[Keys], body: impl Future<Output = ()>) {
    let outcome = AssertUnwindSafe(body).catch_unwind().await;
    let mut keys = raw.to_vec();
    for name in ["alice", "bob", "carol"] {
        let paths = Paths::in_dir(dir.path().join(name));
        if let Ok(k) = identity::load(&paths.secret_key_file()) {
            keys.push(k);
        }
    }
    cleanup(url, &keys).await;
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

/// Ask the relay to delete every event (other than deletion requests)
/// that `keys` posted, one deletion request per author, and report how
/// many of those events the relay still serves afterwards.
async fn cleanup(url: &RelayUrl, keys: &[Keys]) {
    let mut asked: Vec<EventId> = Vec::new();
    for k in keys {
        let mine: Vec<Event> = fetch(url, Filter::new().author(k.public_key()))
            .await
            .into_iter()
            .filter(|e| e.kind != Kind::EventDeletion)
            .collect();
        if mine.is_empty() {
            continue;
        }
        let kinds: BTreeSet<u16> = mine.iter().map(|e| e.kind.as_u16()).collect();
        let mut tags: Vec<Tag> = mine
            .iter()
            .map(|e| Tag::parse(["e", &e.id.to_hex()]).unwrap())
            .collect();
        tags.extend(
            kinds
                .iter()
                .map(|k| Tag::parse(["k", &k.to_string()]).unwrap()),
        );
        let request = EventBuilder::new(Kind::EventDeletion, "")
            .tags(tags)
            .finalize(k)
            .unwrap();
        publish(url, &[request]).await;
        asked.extend(mine.iter().map(|e| e.id));
    }
    if asked.is_empty() {
        return;
    }
    let left = query(url, Filter::new().ids(asked.iter().copied())).await;
    eprintln!(
        "cleanup on {url}: asked to delete {} test events; {} still served",
        asked.len(),
        left.len()
    );
}

#[tokio::test]
async fn real_relay_indexes_the_tags_kremvax_queries() {
    let url = relay_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let carol = Keys::generate();
    with_cleanup(
        &url,
        &dir,
        std::slice::from_ref(&carol),
        tags_body(&url, &carol),
    )
    .await;
}

async fn tags_body(url: &RelayUrl, carol: &Keys) {
    let url = url.clone();
    let group = fresh_group();
    let t = thread(&group, "Tag check", "x").finalize(carol).unwrap();
    let r = reply(&t, &t, "y", None, None)
        .unwrap()
        .finalize(carol)
        .unwrap();
    publish(&url, &[t.clone(), r.clone()]).await;

    let comment = || Filter::new().kind(Kind::Comment);
    let by_group = comment().custom_tag(SingleLetterTag::UPPERCASE_I, group.identifier());
    let by_thread = comment().custom_tag(SingleLetterTag::UPPERCASE_E, t.id.to_hex());
    let by_parent = comment().custom_tag(SingleLetterTag::LOWERCASE_E, t.id.to_hex());
    let by_index = comment().custom_tag(SingleLetterTag::LOWERCASE_T, group.as_str());

    assert_eq!(query(&url, by_group).await, [t.id], "#I (group) query");
    assert_eq!(query(&url, by_thread).await, [r.id], "#E (thread) query");
    assert_eq!(query(&url, by_parent).await, [r.id], "#e (parent) query");
    let mut both = query(&url, by_index).await;
    both.sort();
    let mut expected = vec![t.id, r.id];
    expected.sort();
    assert_eq!(both, expected, "#t (index) query");
}

#[tokio::test]
async fn real_relay_carries_a_threaded_discussion() {
    let url = relay_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    with_cleanup(&url, &dir, &[], discussion_body(&url, &dir)).await;
}

async fn discussion_body(url: &RelayUrl, dir: &TempDir) {
    let url = url.clone();
    let group = fresh_group();
    let alice = person_in(dir, "alice", std::slice::from_ref(&url), &group).await;
    let bob = person_in(dir, "bob", std::slice::from_ref(&url), &group).await;

    let t = alice
        .post_thread(&group, "Macros vs. functions", "Macros or functions?")
        .await
        .unwrap();
    assert_eq!(sync(&alice).await.sent.len(), 2);
    sync(&bob).await;
    let r1 = bob
        .post_reply(&t.id, None, "Functions first.")
        .await
        .unwrap();
    sync(&bob).await;
    sync(&alice).await;
    let r2 = alice
        .post_reply(&r1.id, None, "How do you test macros?")
        .await
        .unwrap();
    sync(&alice).await;
    sync(&bob).await;
    bob.post_reply(&r2.id, None, "macroexpand-1.")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let side = bob
        .post_reply(&t.id, Some("Hygiene"), "Hygiene matters more.")
        .await
        .unwrap();
    sync(&bob).await;
    sync(&alice).await;

    let expected = [
        "alice: Macros or functions?",
        "├─ bob: Functions first.",
        "│  └─ alice: How do you test macros?",
        "│     └─ bob: macroexpand-1.",
        "└─ bob: Hygiene matters more.",
    ];
    assert_eq!(shape(&alice.thread(&t.id).await.unwrap().posts), expected);
    assert_eq!(shape(&bob.thread(&t.id).await.unwrap().posts), expected);

    // Deletion keeps the post's place for someone who already had it.
    bob.delete(&side.id).await.unwrap();
    sync(&bob).await;
    sync(&alice).await;
    let view = alice.thread(&t.id).await.unwrap();
    assert!(view.posts[4].deleted());

    // A newcomer gets the discussion from the relay. A relay that honors
    // deletion requests no longer has the deleted post at all.
    let carol = person_in(dir, "carol", std::slice::from_ref(&url), &group).await;
    sync(&carol).await;
    let seen = shape(&carol.thread(&t.id).await.unwrap().posts);
    let without_deleted = [
        "alice: Macros or functions?",
        "└─ bob: Functions first.",
        "   └─ alice: How do you test macros?",
        "      └─ bob: macroexpand-1.",
    ];
    // A relay that keeps it sends the deletion request too: a placeholder.
    let mut with_placeholder: Vec<&str> = expected[..4].to_vec();
    with_placeholder.push("└─ bob: (deleted)");
    assert!(
        seen == without_deleted || seen == with_placeholder,
        "{seen:?}"
    );
}

/// Likes (`docs/likes.md`): one that arrives, is taken back and made
/// again, and one from a trusted person that later likes would crowd out.
#[tokio::test]
async fn real_relay_carries_likes() {
    let url = relay_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let crowd = [Keys::generate(), Keys::generate(), Keys::generate()];
    with_cleanup(&url, &dir, &crowd, likes_body(&url, &dir, &crowd)).await;
}

async fn likes_body(url: &RelayUrl, dir: &TempDir, crowd: &[Keys]) {
    let group = fresh_group();
    let alice = person_in(dir, "alice", std::slice::from_ref(url), &group).await;
    let bob = person_in(dir, "bob", std::slice::from_ref(url), &group).await;
    let t = alice
        .post_thread(&group, "Likes", "Like me.")
        .await
        .unwrap();
    sync(&alice).await;
    sync(&bob).await;
    let likers = async |k: &Kremvax| {
        let likes = k.thread(&t.id).await.unwrap().posts.remove(0).likes;
        let names: Vec<String> = likes.people.into_iter().map(|a| a.name).collect();
        names
    };

    // The like, and the request to take it back, are found by the group.
    let by_group = |kind: Kind| Filter::new().kind(kind).hashtag(group.as_str());

    assert!(bob.like(&t.id).await.unwrap());
    let sent = sync(&bob).await.sent;
    assert_eq!(sent.len(), 1);
    assert_eq!(query(url, by_group(Kind::Reaction)).await, sent);
    sync(&alice).await;
    assert_eq!(likers(&alice).await, ["bob"]);

    assert!(bob.unlike(&t.id).await.unwrap());
    let sent = sync(&bob).await.sent;
    assert_eq!(sent.len(), 1);
    assert_eq!(query(url, by_group(Kind::EventDeletion)).await, sent);
    sync(&alice).await;
    assert!(likers(&alice).await.is_empty());

    assert!(bob.like(&t.id).await.unwrap());
    let report = sync(&bob).await;
    assert!(report.unsent.is_empty(), "{:?}", report.unsent);
    sync(&alice).await;
    assert_eq!(likers(&alice).await, ["bob"]);

    // Alice hears of it when she doesn't follow the group either.
    alice.unsubscribe(&group).unwrap();
    let r = alice
        .post_reply(&t.id, None, "Like this too.")
        .await
        .unwrap();
    sync(&alice).await;
    sync(&bob).await;
    assert!(bob.like(&r.id).await.unwrap());
    sync(&bob).await;
    let report = sync(&alice).await;
    assert!(report.groups.is_empty());
    let news: Vec<EventId> = report.likes.iter().map(|p| p.id).collect();
    assert_eq!(news, [r.id]);
    assert_eq!(report.likes[0].who_new(), "bob");
    assert!(sync(&alice).await.likes.is_empty());

    // Three newer likes, and a reader who takes two, but trusts bob.
    tokio::time::sleep(Duration::from_millis(2100)).await;
    let later: Vec<Event> = crowd
        .iter()
        .map(|k| like(&t, Some(&group), None).finalize(k).unwrap())
        .collect();
    publish(url, &later).await;
    let carol = person_in(dir, "carol", std::slice::from_ref(url), &group).await;
    carol.trust(bob.public_key()).await.unwrap();
    let few = SyncOptions {
        max_reactions: 2,
        ..opts()
    };
    carol.sync_with(&few).await.unwrap();
    let seen = likers(&carol).await;
    assert_eq!((seen.len(), seen[0].as_str()), (3, "bob"), "{seen:?}");
}

#[tokio::test]
async fn real_relay_history_paging_and_positions() {
    let url = relay_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let carol = Keys::generate();
    let dave = Keys::generate();
    let raw = [carol.clone(), dave.clone()];
    with_cleanup(&url, &dir, &raw, history_body(&url, &dir, &carol, &dave)).await;
}

async fn history_body(url: &RelayUrl, dir: &TempDir, carol: &Keys, dave: &Keys) {
    let url = url.clone();
    let group = fresh_group();

    // A thread from two days ago with 300 replies, several per second, so
    // a relay that caps results at 300 or fewer needs paging.
    let busy = aged(thread(&group, "Busy", "x"), carol, 2 * DAY);
    let mut events = vec![busy.clone()];
    for i in 0..300u64 {
        let r = reply(&busy, &busy, &format!("reply {i}"), None, None).unwrap();
        events.push(aged(r, carol, DAY - i / 3));
    }
    // A thread from 40 days ago, a reply to it, and a recent reply in strict
    // NIP-22 style that names only its parent.
    let old = aged(thread(&group, "Old", "x"), carol, 40 * DAY);
    let mid = aged(
        reply(&old, &old, "a reply", None, None).unwrap(),
        carol,
        39 * DAY,
    );
    let loose = aged(
        EventBuilder::new(Kind::Comment, "strict style").tags([
            Tag::parse(["I", &group.identifier()]).unwrap(),
            Tag::parse(["K", "#"]).unwrap(),
            Tag::parse(["e", &mid.id.to_hex()]).unwrap(),
            Tag::parse(["k", "1111"]).unwrap(),
        ]),
        dave,
        HOUR,
    );
    events.extend([old.clone(), mid.clone(), loose.clone()]);
    publish(&url, &events).await;

    let alice: Kremvax = person_in(dir, "alice", std::slice::from_ref(&url), &group).await;
    let report = sync(&alice).await;
    assert!(
        report.relays[0].problems.is_empty(),
        "{:?}",
        report.relays[0].problems
    );
    assert_eq!(alice.thread(&busy.id).await.unwrap().posts.len(), 301);
    let ids: Vec<EventId> = alice
        .thread(&loose.id)
        .await
        .unwrap()
        .posts
        .iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, [old.id, mid.id, loose.id]);

    let report = sync(&alice).await;
    assert_eq!(report.new_events(), 0);
    assert!(report.relays[0].duplicates > 0);
}

#[tokio::test]
async fn real_relay_history_a_hundred_threads_at_a_time() {
    let url = relay_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let carol = Keys::generate();
    with_cleanup(
        &url,
        &dir,
        std::slice::from_ref(&carol),
        threads_body(&url, &dir, &carol),
    )
    .await;
}

async fn threads_body(url: &RelayUrl, dir: &TempDir, carol: &Keys) {
    let group = fresh_group();
    // From an hour ago to four months ago, and an answer to the oldest.
    let threads: Vec<Event> = (0..130u64)
        .map(|i| aged(thread(&group, &format!("T{i}"), "x"), carol, HOUR + i * DAY))
        .collect();
    let oldest = &threads[129];
    let answer = reply(oldest, oldest, "Yes", None, None).unwrap();
    publish(url, &threads).await;
    publish(url, &[aged(answer, carol, 100 * DAY)]).await;

    let alice = person_in(dir, "alice", std::slice::from_ref(url), &group).await;
    sync(&alice).await;
    assert_eq!(alice.threads(&group).await.unwrap().len(), 100);
    assert!(alice.may_have_older(&group).unwrap());
    let report = alice.older_threads_with(&group, &opts()).await.unwrap();
    assert_eq!(report.relays[0].problems, Vec::<String>::new());
    assert_eq!((report.threads, report.more), (30, false));
    assert_eq!(alice.thread(&oldest.id).await.unwrap().posts.len(), 2);
}

#[tokio::test]
async fn real_relay_indexes_the_longest_group_names() {
    let url = relay_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let carol = Keys::generate();
    with_cleanup(
        &url,
        &dir,
        std::slice::from_ref(&carol),
        longest_body(&url, &carol),
    )
    .await;
}

async fn longest_body(url: &RelayUrl, carol: &Keys) {
    use kremvax_client::kremvax_core::group::MAX_NAME_LEN;
    let url = url.clone();
    let prefix = format!("{}.", fresh_group());
    let name = format!("{prefix}{}", "a".repeat(MAX_NAME_LEN - prefix.len()));
    let group = GroupName::parse(&name).unwrap();
    assert_eq!(group.as_str().len(), MAX_NAME_LEN);

    let t = thread(&group, "Long name", "x").finalize(carol).unwrap();
    publish(&url, std::slice::from_ref(&t)).await;

    let comment = || Filter::new().kind(Kind::Comment);
    let by_group = comment().custom_tag(SingleLetterTag::UPPERCASE_I, group.identifier());
    let by_index = comment().custom_tag(SingleLetterTag::LOWERCASE_T, group.as_str());
    assert_eq!(
        query(&url, by_group).await,
        [t.id],
        "#I query, {MAX_NAME_LEN}-byte name"
    );
    assert_eq!(
        query(&url, by_index).await,
        [t.id],
        "#t query, {MAX_NAME_LEN}-byte name"
    );
}
