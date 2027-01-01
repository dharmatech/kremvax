//! Fill a relay on your own machine with threads up to 15 months old, for
//! trying how Kremvax goes back in a group:
//!
//! - `comp.lang.smalltalk` has 230 threads, one every two days, numbered
//!   from the oldest. A new reader gets the newest 100, 131 to 230, and
//!   then more when they ask.
//! - `rec.music.bach` has three, the last from five months ago. They all
//!   come at once, and Browse finds the group.
//!
//! The people are named for computing pioneers, as a tribute. Every post is
//! made up: none of these people wrote them.
//!
//! It only publishes to a relay on this machine (localhost, 127.0.0.1 or
//! [::1]), and refuses any other.
//!
//! Usage: cargo run -p kremvax-client --example sample-old-threads [RELAY]
//! (default ws://127.0.0.1:7777, as started by the local-relay example)

use kremvax_client::kremvax_core::{GroupName, like, reply, thread};
use nostr_sdk::prelude::*;

const USAGE: &str = "\
usage: sample-old-threads [RELAY]

Fills a relay on this machine with made-up threads up to 15 months old: 230
in comp.lang.smalltalk, and three in rec.music.bach, where the last is from
five months ago. The people are named for computing pioneers, as a tribute;
none of them wrote these posts.

RELAY defaults to ws://127.0.0.1:7777 and must be on this machine.";

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

const THREADS: u64 = 230;

const TOPICS: [&str; 8] = [
    "blocks",
    "the image",
    "message sends",
    "the browser",
    "cascades",
    "metaclasses",
    "the debugger",
    "collections",
];

/// Sign `builder`, dated `ago` seconds in the past.
fn aged(builder: EventBuilder, keys: &Keys, ago: u64) -> Event {
    builder
        .custom_created_at(Timestamp::from(Timestamp::now().as_secs() - ago))
        .finalize(keys)
        .expect("signing works")
}

fn group(name: &str) -> GroupName {
    GroupName::parse(name).expect("sample names are valid")
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    let url = match args.as_slice() {
        [] => RelayUrl::parse("ws://127.0.0.1:7777").ok(),
        [relay] => RelayUrl::parse(relay).ok(),
        _ => None,
    };
    let Some(url) = url else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let local = matches!(
        Url::parse(url.as_str())?.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]")
    );
    if !local {
        eprintln!(
            "sample-old-threads: {url} is not on this machine; it only publishes to local relays"
        );
        std::process::exit(2);
    }

    let people: Vec<(&str, Keys)> = [
        "Alan Kay",
        "Adele Goldberg",
        "Dan Ingalls",
        "Donald Knuth",
        "Guy Steele",
    ]
    .into_iter()
    .map(|name| (name, Keys::generate()))
    .collect();
    let who = |n: u64| &people[n as usize % people.len()].1;
    let mut events: Vec<Event> = people
        .iter()
        .map(|(name, keys)| {
            let profile = Metadata::new().name(*name);
            let profile = EventBuilder::new(Kind::Metadata, profile.as_json());
            aged(profile, keys, 500 * DAY)
        })
        .collect();

    // Number 230 is from three hours ago, 229 from two days before it.
    let smalltalk = group("comp.lang.smalltalk");
    for n in 1..=THREADS {
        let ago = (THREADS - n) * 2 * DAY + 3 * HOUR;
        let topic = TOPICS[n as usize % TOPICS.len()];
        let subject = format!("Smalltalk note {n}: {topic}");
        let body = format!("Note {n} of {THREADS}, about {topic}.");
        let first = aged(thread(&smalltalk, &subject, &body), who(n), ago);
        if n % 3 == 0 {
            let text = format!("Thanks. What about {topic} in Smalltalk-72?");
            let answer = reply(&first, &first, &text, None, None).expect("a thread");
            events.push(aged(answer, who(n + 1), ago - HOUR));
            events.push(aged(
                like(&first, Some(&smalltalk), None),
                who(n + 2),
                ago - HOUR,
            ));
        }
        events.push(first);
    }
    for (n, subject) in ["The Art of Fugue", "Tuning", "Which recording?"]
        .into_iter()
        .enumerate()
    {
        let n = n as u64;
        let first = aged(
            thread(&group("rec.music.bach"), subject, "Any favourites?"),
            who(n),
            (150 + 30 * n) * DAY,
        );
        let answer = reply(&first, &first, "Several.", None, None).expect("a thread");
        events.push(aged(answer, who(n + 1), (149 + 30 * n) * DAY));
        events.push(first);
    }

    let client = Client::default();
    client.add_relay(url.clone()).await?;
    client.connect().await;
    let mut sent = 0;
    for event in &events {
        match client.send_event(event).to([url.clone()]).await {
            Ok(output) if !output.success.is_empty() => sent += 1,
            Ok(output) => eprintln!("not accepted: {:?}", output.failed),
            Err(e) => eprintln!("could not send: {e}"),
        }
    }
    client.shutdown().await;
    println!("Sent {sent} of {} sample events to {url}.", events.len());
    Ok(())
}
