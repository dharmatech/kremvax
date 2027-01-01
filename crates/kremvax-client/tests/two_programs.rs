//! Two programs with the same home, such as the window and a terminal: each
//! waits while the other writes.

mod common;

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use common::*;
use kremvax_client::asked::What;
use nostr_sdk::prelude::*;
use rusqlite::Connection;

/// Another program that is writing to the database at `path`, and is done in
/// a while, as on a slow disk. Returns once it has begun.
fn busy_writing(path: PathBuf) -> JoinHandle<()> {
    let (begun, wait) = mpsc::channel();
    let writing = std::thread::spawn(move || {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        begun.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        conn.execute_batch("COMMIT").unwrap();
    });
    wait.recv().unwrap();
    writing
}

#[tokio::test]
async fn a_post_waits_for_the_other_program() {
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "writer", &[]).await;
    let other = busy_writing(k.paths().events_db());
    let post = k.post_thread(&lisp(), "Hi", "Hi").await;
    other.join().unwrap();
    assert!(k.thread(&post.unwrap().id).await.is_ok());
}

#[tokio::test]
async fn so_does_what_is_known_of_people() {
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "writer", &[]).await;
    let state = kremvax_client::state::State::open(&k.paths().state_db()).unwrap();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let list = What::List(Keys::generate().public_key());
    let lists = std::slice::from_ref(&list);
    let now = Timestamp::now();
    state.answered(&relay, lists, now, now).unwrap();
    let other = busy_writing(k.paths().state_db());
    let forgotten = state.forget_lists_but(&Default::default());
    other.join().unwrap();
    forgotten.unwrap();
    assert_eq!(state.asked(&relay, &list).unwrap().at, None);
}
