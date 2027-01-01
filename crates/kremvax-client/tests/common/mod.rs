//! Helpers shared by the integration tests.

// Each test file uses a different subset.
#![allow(dead_code)]

pub mod checking;
pub mod unwilling;

use std::time::Duration;

use kremvax_client::{GroupName, Kremvax, Paths, PostView, ProfileUpdate, SyncOptions, SyncReport};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

pub const HOUR: u64 = 60 * 60;
pub const DAY: u64 = 24 * HOUR;

/// Sync options for tests. `KREMVAX_TEST_TIMEOUT` (seconds, default 3)
/// gives slower relays more time.
pub fn opts() -> SyncOptions {
    let secs = std::env::var("KREMVAX_TEST_TIMEOUT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3);
    SyncOptions {
        timeout: Duration::from_secs(secs),
        ..SyncOptions::default()
    }
}

pub fn lisp() -> GroupName {
    GroupName::parse("comp.lang.lisp").unwrap()
}

/// A new identity named `name`, with a profile, subscribed to `group`.
pub async fn person_in(
    dir: &TempDir,
    name: &str,
    relays: &[RelayUrl],
    group: &GroupName,
) -> Kremvax {
    let k = Kremvax::init(Paths::in_dir(dir.path().join(name)), relays)
        .await
        .unwrap();
    k.set_profile(&ProfileUpdate {
        name: Some(name.to_string()),
        ..ProfileUpdate::default()
    })
    .await
    .unwrap();
    k.subscribe(group).unwrap();
    k
}

/// A new identity named `name`, subscribed to comp.lang.lisp.
pub async fn person(dir: &TempDir, name: &str, relays: &[RelayUrl]) -> Kremvax {
    person_in(dir, name, relays, &lisp()).await
}

pub async fn sync(k: &Kremvax) -> SyncReport {
    k.sync_with(&opts()).await.unwrap()
}

/// Sign an event with a chosen `created_at`, `secs_ago` seconds in the past.
pub fn aged(builder: EventBuilder, keys: &Keys, secs_ago: u64) -> Event {
    builder
        .custom_created_at(Timestamp::from(Timestamp::now().as_secs() - secs_ago))
        .finalize(keys)
        .unwrap()
}

/// `prefix author: first line of body` for each post, in display order.
pub fn shape(posts: &[PostView]) -> Vec<String> {
    posts
        .iter()
        .map(|p| {
            let body = p.body.as_deref().unwrap_or("(deleted)");
            let first = body.lines().next().unwrap_or("");
            format!("{}{}: {first}", p.prefix, p.author.name)
        })
        .collect()
}

/// Publish `events` to `url` as their authors would.
pub async fn publish(url: &RelayUrl, events: &[Event]) {
    let client = Client::default();
    client.add_relay(url.clone()).await.unwrap();
    client.connect().await;
    for event in events {
        let output = client.send_event(event).to([url.clone()]).await.unwrap();
        assert!(
            !output.success.is_empty(),
            "not accepted: {:?}",
            output.failed
        );
    }
    client.shutdown().await;
}

/// Everything on the relay at `url` that matches `filter`.
pub async fn fetch(url: &RelayUrl, filter: Filter) -> Vec<Event> {
    let client = Client::default();
    client.add_relay(url.clone()).await.unwrap();
    client.connect().await;
    let events = client
        .fetch_events(filter)
        .timeout(opts().timeout)
        .await
        .unwrap();
    client.shutdown().await;
    events.into_iter().collect()
}
