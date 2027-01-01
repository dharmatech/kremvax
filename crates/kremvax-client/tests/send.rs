//! Sending at once, without a sync, for a program that is run for each post.

mod common;

use std::time::{Duration, Instant};

use common::checking::*;
use common::unwilling::*;
use common::*;
use kremvax_client::{Kremvax, SyncOptions, SyncReport};
use nostr_sdk::prelude::*;

async fn send(k: &Kremvax) -> SyncReport {
    k.send_with(&opts()).await.unwrap()
}

/// It goes to every relay, asks none of them anything, and whoever follows
/// the group has it with the next check.
#[tokio::test]
async fn others_find_it_with_their_next_check() {
    let (_one, one_url, one_heard) = guarded().await;
    let (_two, two_url, two_heard) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let relays = [one_url, two_url.clone()];
    let writer = person(&dir, "writer", &relays).await;
    let reader = person(&dir, "reader", &[two_url]).await;
    check(&reader).await;
    two_heard.heard();

    let t = writer.post_thread(&lisp(), "Hi", "Hi").await.unwrap();
    let report = send(&writer).await;
    assert!(report.sent.contains(&t.id) && report.unsent.is_empty());
    assert!(
        report.relays.iter().all(|r| r.accepted == 2),
        "a profile too"
    );
    assert_eq!((one_heard.asked(), two_heard.asked()), (0, 0));
    assert!(writer.outbox().unwrap().is_empty());
    check(&reader).await;
    assert_eq!(have(&reader, &[&t]).await, [true]);
}

/// A relay that can't be reached is offered it at the next sync.
#[tokio::test]
async fn a_relay_that_is_away_gets_it_later() {
    let (_one, one_url, _) = guarded().await;
    let (two, two_url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "writer", &[one_url, two_url.clone()]).await;
    send(&k).await;
    // Something answers on that port, and never says a word.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent = format!("ws://{}", silent.local_addr().unwrap());
    let silent = RelayUrl::parse(&silent).unwrap();
    k.remove_relay(&two_url).unwrap();
    k.add_relay(&silent).unwrap();

    let t = k.post_thread(&lisp(), "Hi", "Hi").await.unwrap();
    let wait = Duration::from_secs(1);
    let quick = SyncOptions {
        timeout: wait,
        ..opts()
    };
    let began = Instant::now();
    let report = k.send_with(&quick).await.unwrap();
    assert!(began.elapsed() >= wait && began.elapsed() < 4 * wait);
    assert_eq!(report.sent, [t.id]);
    assert!(!report.relays[1].connected);
    assert_eq!(k.missed().unwrap()[0].relay, silent);
    drop(two);
}

/// With no relay in reach, it stays in the outbox, and the next sync sends it.
#[tokio::test]
async fn with_no_relay_in_reach_it_waits() {
    let (relay, url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let nowhere = RelayUrl::parse("ws://127.0.0.1:1").unwrap();
    let k = person(&dir, "writer", std::slice::from_ref(&nowhere)).await;
    let t = k.post_thread(&lisp(), "Hi", "Hi").await.unwrap();
    let report = send(&k).await;
    assert!(report.sent.is_empty());
    assert_eq!(report.unsent.len(), 2);
    assert_eq!(k.outbox().unwrap().len(), 2);

    k.add_relay(&url).unwrap();
    k.remove_relay(&nowhere).unwrap();
    let report = catch_up(&k).await;
    assert!(report.sent.contains(&t.id));
    let filter = Filter::new().id(t.id);
    assert_eq!(fetch(&url, filter).await.len(), 1);
    drop(relay);
}
