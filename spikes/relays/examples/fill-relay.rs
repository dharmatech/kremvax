//! Fills a relay on this computer with made-up posts, likes, profiles and
//! trust lists, to measure how a sync grows (`tools/measure-sync.py`).
//!
//! Usage: cargo run -p kremvax-relays --example fill-relay -- URL POSTS
//!            [--groups N] [--people N] [--trust N] [--end TIME]
//!            [--before DAYS | --after DAYS]
//!
//! POSTS posts, spread over the 25 days before TIME (Unix seconds, now
//! unless given), in 7 groups or as many as `--groups` says, by 20 people
//! or as many as `--people` says. Each group gets a thread first, as far as
//! the posts go. Of the rest, one in ten starts a thread. A third of the
//! posts have a like. With `--trust N`, everyone trusts the N people after
//! them.
//!
//! The same arguments make the same posts, by the same people. So, given
//! the same TIME, `--before 7` sends the posts older than 7 days, and
//! `--after 7` later sends the rest.
//!
//! It prints the names of the groups with posts, and the people's keys, as
//! JSON. The sizes are close to those of the real ones we had on
//! 2026-12-30: 1.1 KB for a post, 0.6 for a like, 1.2 for a profile.

use std::time::Duration;

use futures::{StreamExt, TryStreamExt};
use kremvax_client::trust::{TRUST_LIST_ID, TRUST_LIST_KIND, TRUST_LIST_TITLE};
use kremvax_core::{GroupName, like, reply, thread};
use nostr_sdk::prelude::*;

const DAY: u64 = 86_400;

/// The first groups, which are real ones.
const GROUPS: [&str; 7] = [
    "comp.editors.emacs",
    "comp.lang.clojure",
    "comp.lang.lisp",
    "comp.unix.vintage",
    "nostr.apps.kremvax",
    "nostr.apps.kremvax.emacs",
    "test.kremvax",
];

/// Top-level names of the made-up groups. Usenet had about as many.
const TOPS: [&str; 8] = ["comp", "misc", "news", "nostr", "rec", "sci", "soc", "talk"];

/// Group number `i`: 1,000 groups are in 8 hierarchies of about 12 branches.
fn group(i: usize) -> GroupName {
    let name = match GROUPS.get(i) {
        Some(name) => name.to_string(),
        None => format!("{}.branch{:02}.group{i:04}", TOPS[i % 8], i / 8 % 12),
    };
    GroupName::parse(&name).unwrap()
}

/// Person number `i`. Anyone can work out their key: they are for relays on
/// this computer.
fn person(i: usize) -> Keys {
    Keys::parse(&format!("{:064x}", i + 1)).unwrap()
}

fn option(args: &mut Vec<String>, name: &str) -> Option<u64> {
    let i = args.iter().position(|a| a == name)?;
    args.remove(i);
    Some(args.remove(i).parse().expect("a number"))
}

#[tokio::main]
async fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let groups = option(&mut args, "--groups").unwrap_or(7) as usize;
    let people = option(&mut args, "--people").unwrap_or(20) as usize;
    let trust = option(&mut args, "--trust").unwrap_or(0) as usize;
    let end = option(&mut args, "--end").unwrap_or(Timestamp::now().as_secs());
    let before = option(&mut args, "--before").map(|days| end - days * DAY);
    let after = option(&mut args, "--after").map(|days| end - days * DAY);
    let [url, posts] = args.try_into().expect("URL and POSTS");
    let (url, posts): (RelayUrl, u64) = (RelayUrl::parse(&url).unwrap(), posts.parse().unwrap());
    assert!(url.is_localhost(), "only relays on this computer");

    let keys: Vec<Keys> = (0..people).map(person).collect();
    let start = end - 25 * DAY;
    let body = "lorem ipsum ".repeat(44);
    let mut all: Vec<Event> = Vec::new();
    for (i, who) in keys.iter().enumerate() {
        let profile = Metadata::new()
            .name(format!("person{i}"))
            .about("lorem ipsum ".repeat(60));
        let mut made = vec![EventBuilder::new(Kind::Metadata, profile.as_json())];
        if trust > 0 {
            let theirs = (1..=trust.min(people - 1)).map(|n| keys[(i + n) % people].public_key());
            made.push(
                EventBuilder::new(TRUST_LIST_KIND, "")
                    .tag(Tag::identifier(TRUST_LIST_ID))
                    .tag(Tag::parse(["title", TRUST_LIST_TITLE]).unwrap())
                    .tags(theirs.map(Tag::public_key)),
            );
        }
        // Each at a time of its own, as in life: Kremvax asks again for what
        // is as old as the last item of an answer.
        let at = Timestamp::from(start - DAY - 60 * i as u64);
        all.extend(
            made.into_iter()
                .map(|e| e.custom_created_at(at).finalize(who).unwrap()),
        );
    }
    // Each thread, with its group.
    let mut roots: Vec<(Event, GroupName)> = Vec::new();
    for i in 0..posts {
        let who = &keys[i as usize % people];
        let at = Timestamp::from(start + i * 25 * 86_000 / posts);
        let new = roots.len() < groups || i % 10 == 0;
        let (builder, group) = if new {
            let group = group(roots.len() % groups);
            (thread(&group, &format!("Thread {i}"), &body), group)
        } else {
            let (t, group) = &roots[(i as usize * 7) % roots.len()];
            (reply(t, t, &body, None, None).unwrap(), group.clone())
        };
        let post = builder.custom_created_at(at).finalize(who).unwrap();
        if i % 3 == 0 {
            let liker = &keys[(i as usize + 1) % people];
            let at = at + Duration::from_secs(60);
            all.push(
                like(&post, Some(&group), None)
                    .custom_created_at(at)
                    .finalize(liker)
                    .unwrap(),
            );
        }
        if new {
            roots.push((post.clone(), group));
        }
        all.push(post);
    }
    all.retain(|e| {
        let at = e.created_at.as_secs();
        before.is_none_or(|t| at < t) && after.is_none_or(|t| at >= t)
    });

    let client = Client::default();
    client.add_relay(&url).await.unwrap();
    client.connect().await;
    let relay = client.relay(&url).await.unwrap().unwrap();
    relay.wait_for_connection(Duration::from_secs(5)).await;
    futures::stream::iter(&all)
        .map(|event| {
            let relay = relay.clone();
            async move { relay.send_event(event).await.map(|_| ()) }
        })
        .buffer_unordered(64)
        .try_collect::<Vec<()>>()
        .await
        .unwrap();
    client.shutdown().await;

    let sent = |kind: Kind| all.iter().filter(|e| e.kind == kind).count();
    let groups: Vec<String> = (0..groups).map(|i| group(i).to_string()).collect();
    let people: Vec<String> = keys.iter().map(|k| k.public_key().to_hex()).collect();
    println!(
        "{}",
        serde_json::json!({
            "posts": sent(Kind::Comment),
            "likes": sent(Kind::Reaction),
            "threads": roots.len(),
            "groups": groups,
            "people": people,
        })
    );
}
