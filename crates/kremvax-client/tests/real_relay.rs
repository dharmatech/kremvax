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
//! Each run posts to a new group under `test.kremvax`, so runs do not see
//! each other's posts. Do not point this at a public relay unless you mean
//! to publish test posts there.

mod common;

use std::time::Duration;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::{GroupName, Kremvax};
use nostr_sdk::prelude::*;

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

/// Publish events directly, the way another client would. Waits and
/// tries again when the relay says to slow down.
async fn publish(url: &RelayUrl, events: &[Event]) {
    let client = Client::default();
    client.add_relay(url).await.unwrap();
    client.connect().and_wait(TIMEOUT).await;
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

async fn query(url: &RelayUrl, filter: Filter) -> Vec<EventId> {
    let client = Client::default();
    client.add_relay(url).await.unwrap();
    client.connect().and_wait(TIMEOUT).await;
    let events = client.fetch_events(filter).timeout(TIMEOUT).await.unwrap();
    client.shutdown().await;
    events.into_iter().map(|e| e.id).collect()
}

#[tokio::test]
async fn real_relay_indexes_the_tags_kremvax_queries() {
    let url = relay_or_skip!();
    let group = fresh_group();
    let carol = Keys::generate();
    let t = thread(&group, "Tag check", "x").finalize(&carol).unwrap();
    let r = reply(&t, &t, "y", None, None)
        .unwrap()
        .finalize(&carol)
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
    let group = fresh_group();
    let dir = tempfile::tempdir().unwrap();
    let alice = person_in(&dir, "alice", std::slice::from_ref(&url), &group).await;
    let bob = person_in(&dir, "bob", std::slice::from_ref(&url), &group).await;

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
    let carol = person_in(&dir, "carol", std::slice::from_ref(&url), &group).await;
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

#[tokio::test]
async fn real_relay_history_paging_and_positions() {
    let url = relay_or_skip!();
    let group = fresh_group();
    let carol = Keys::generate();
    let dave = Keys::generate();

    // A thread from two days ago with 300 replies, several per second, so
    // a relay that caps results at 300 or fewer needs paging.
    let busy = aged(thread(&group, "Busy", "x"), &carol, 2 * DAY);
    let mut events = vec![busy.clone()];
    for i in 0..300u64 {
        let r = reply(&busy, &busy, &format!("reply {i}"), None, None).unwrap();
        events.push(aged(r, &carol, DAY - i / 3));
    }
    // A thread from 40 days ago (outside the first window), a reply to it,
    // and a recent reply in strict NIP-22 style that names only its parent.
    let old = aged(thread(&group, "Old", "x"), &carol, 40 * DAY);
    let mid = aged(
        reply(&old, &old, "a reply", None, None).unwrap(),
        &carol,
        39 * DAY,
    );
    let loose = aged(
        EventBuilder::new(Kind::Comment, "strict style").tags([
            Tag::parse(["I", &group.identifier()]).unwrap(),
            Tag::parse(["K", "#"]).unwrap(),
            Tag::parse(["e", &mid.id.to_hex()]).unwrap(),
            Tag::parse(["k", "1111"]).unwrap(),
        ]),
        &dave,
        HOUR,
    );
    events.extend([old.clone(), mid.clone(), loose.clone()]);
    publish(&url, &events).await;

    let dir = tempfile::tempdir().unwrap();
    let alice: Kremvax = person_in(&dir, "alice", std::slice::from_ref(&url), &group).await;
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
async fn real_relay_indexes_the_longest_group_names() {
    use kremvax_client::kremvax_core::group::MAX_NAME_LEN;
    let url = relay_or_skip!();
    let prefix = format!("{}.", fresh_group());
    let name = format!("{prefix}{}", "a".repeat(MAX_NAME_LEN - prefix.len()));
    let group = GroupName::parse(&name).unwrap();
    assert_eq!(group.as_str().len(), MAX_NAME_LEN);

    let carol = Keys::generate();
    let t = thread(&group, "Long name", "x").finalize(&carol).unwrap();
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
