//! Helpers for the tests of the short check.

use std::sync::{Arc, Mutex};

use kremvax_client::{Kremvax, Listener, Progress, SyncOptions, SyncReport};
use nostr_sdk::prelude::*;
use rusqlite::{Connection, params};

use super::opts;

/// How far before the last check the next one looks, in seconds.
pub const MARGIN: u64 = 10 * 60;

pub async fn check(k: &Kremvax) -> SyncReport {
    k.short_check_with(&opts()).await.unwrap()
}

/// Check, and return every step heard of.
pub async fn listen(k: &Kremvax) -> (SyncReport, Vec<Progress>) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let tell = heard.clone();
    let opts = SyncOptions {
        progress: Listener::new(move |p| tell.lock().unwrap().push(p)),
        ..opts()
    };
    let report = k.short_check_with(&opts).await.unwrap();
    let heard = std::mem::take(&mut *heard.lock().unwrap());
    (report, heard)
}

fn state(k: &Kremvax) -> Connection {
    Connection::open(k.paths().state_db()).unwrap()
}

/// As if the last check had been `secs` ago: every question is asked from
/// then on.
pub fn last_checked(k: &Kremvax, secs: u64) {
    let at = Timestamp::now().as_secs() - secs;
    state(k)
        .execute(
            "UPDATE asked SET at = ?1 WHERE what LIKE 'check %'",
            params![at as i64],
        )
        .unwrap();
}

/// As if it were `secs` later for everything `asked` has of what is like
/// `what`: `#%` for groups, `you`, `people` or `%`. And for having followed
/// the groups, or they would seem to have been followed since.
pub fn time_passes(k: &Kremvax, what: &str, secs: u64) {
    let conn = state(k);
    conn.execute(
        "UPDATE subscriptions SET subscribed_at = subscribed_at - ?1",
        params![secs as i64],
    )
    .unwrap();
    conn.execute(
        "UPDATE asked SET at = at - ?1, tried = tried - ?1 WHERE what LIKE ?2",
        params![secs as i64, what],
    )
    .unwrap();
}

pub async fn catch_up(k: &Kremvax) -> SyncReport {
    k.catch_up_with(&opts()).await.unwrap()
}

/// As the window does every few minutes.
pub async fn catch_up_by_timer(k: &Kremvax) -> SyncReport {
    let opts = SyncOptions {
        by_timer: true,
        ..opts()
    };
    k.catch_up_with(&opts).await.unwrap()
}

/// Whether `relay` is noted to have been asked everything about `thread`.
pub fn asked_about(k: &Kremvax, relay: &RelayUrl, thread: &EventId) -> bool {
    let n: i64 = state(k)
        .query_row(
            "SELECT count(*) FROM relay_threads WHERE relay = ?1 AND thread_id = ?2",
            params![relay.as_str(), thread.to_hex()],
            |r| r.get(0),
        )
        .unwrap();
    n > 0
}

/// How many seconds before now a question asked from.
pub fn from(filter: &Filter) -> u64 {
    Timestamp::now().as_secs() - filter.since.unwrap().as_secs()
}

/// Within a few seconds of the time expected, for a slow computer.
pub fn about(secs: u64, expected: u64) -> bool {
    (expected..expected + 10).contains(&secs)
}

/// Which of `events` are stored.
pub async fn have(k: &Kremvax, events: &[&Event]) -> Vec<bool> {
    let store = kremvax_client::store::Store::open(&k.paths().events_db())
        .await
        .unwrap();
    let mut out = Vec::new();
    for event in events {
        out.push(store.has(&event.id).await.unwrap());
    }
    out
}
