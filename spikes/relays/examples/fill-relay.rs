//! Fills a relay on this computer with made-up posts in seven groups, and
//! likes for a third of them, to measure how a sync grows.
//!
//! Usage: cargo run -p kremvax-relays --example fill-relay -- URL POSTS

use kremvax_core::{GroupName, like, reply, thread};
use nostr_sdk::prelude::*;
const GROUPS: [&str; 7] = [
    "comp.editors.emacs",
    "comp.lang.clojure",
    "comp.lang.lisp",
    "comp.unix.vintage",
    "nostr.apps.kremvax",
    "nostr.apps.kremvax.emacs",
    "test.kremvax",
];
#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (url, n): (RelayUrl, u64) = (RelayUrl::parse(&a[1]).unwrap(), a[2].parse().unwrap());
    assert!(url.is_localhost());
    let keys: Vec<Keys> = (0..20).map(|_| Keys::generate()).collect();
    let start = Timestamp::now().as_secs() - 25 * 86_400;
    let (mut all, mut roots): (Vec<Event>, Vec<Event>) = (vec![], vec![]);
    for i in 0..n {
        let (who, at) = (
            &keys[(i % 20) as usize],
            Timestamp::from(start + i * 25 * 86_000 / n),
        );
        let body = "lorem ipsum ".repeat(44);
        let b = if i % 10 < 1 || roots.len() < 7 {
            thread(
                &GroupName::parse(GROUPS[roots.len() % 7]).unwrap(),
                &format!("Thread {i}"),
                &body,
            )
        } else {
            let t = &roots[(i as usize * 7) % roots.len()];
            reply(t, t, &body, None, None).unwrap()
        };
        let e = b.custom_created_at(at).finalize(who).unwrap();
        if i % 3 == 0 {
            all.push(
                like(&e, None)
                    .custom_created_at(at + std::time::Duration::from_secs(60))
                    .finalize(&keys[((i + 1) % 20) as usize])
                    .unwrap(),
            );
        }
        if e.tags.iter().any(|t| t.kind() == "I") {
            roots.push(e.clone());
        }
        all.push(e);
    }
    let c = Client::default();
    c.add_relay(&url).await.unwrap();
    c.connect().await;
    let r = c.relay(&url).await.unwrap().unwrap();
    r.wait_for_connection(std::time::Duration::from_secs(5))
        .await;
    for e in &all {
        r.send_event(e).await.unwrap();
    }
    println!(
        "{} posts, {} likes, {} threads",
        n,
        all.len() as u64 - n,
        roots.len()
    );
}
