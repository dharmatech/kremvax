//! Play bad actors against a relay on your own machine, to see how Kremvax
//! copes with them (Phase 3 design, section 8.4). Every scenario uses
//! made-up keys, and the program refuses any relay that isn't on this
//! machine: simulated spam never goes to a public relay.
//!
//! Scenarios:
//!
//! - `spammer`: one person, "Deals Daily", starts a thread in each of
//!   several groups and replies to the threads already on the relay. Mute
//!   them, and everything they wrote is gone (step 1).
//!
//! Usage: cargo run -p kremvax-client --example sample-bad-actors -- SCENARIO [RELAY]
//! (default ws://127.0.0.1:7777, as started by the local-relay example).
//! Run the sample-groups example first, so there are threads to spam.

use std::time::Duration;

use kremvax_client::kremvax_core::{GroupName, Post, classify, reply, thread};
use nostr_sdk::prelude::*;

const MINUTE: u64 = 60;

const USAGE: &str = "\
usage: sample-bad-actors SCENARIO [RELAY]

Scenarios:
  spammer   One person starts threads in several groups and replies to
            the threads already on the relay.

RELAY defaults to ws://127.0.0.1:7777 and must be on this machine.";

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
    let (scenario, relay) = match args.as_slice() {
        [s] => (s.as_str(), "ws://127.0.0.1:7777"),
        [s, r] => (s.as_str(), r.as_str()),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    let url = RelayUrl::parse(relay)?;
    let local = matches!(
        Url::parse(url.as_str())?.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]")
    );
    if !local {
        eprintln!(
            "sample-bad-actors: {url} is not on this machine; it only publishes to local relays"
        );
        std::process::exit(2);
    }

    let client = Client::default();
    client.add_relay(url.clone()).await?;
    client.connect().await;
    match scenario {
        "spammer" => spammer(&client, &url).await?,
        other => {
            eprintln!("sample-bad-actors: no scenario {other:?}\n\n{USAGE}");
            std::process::exit(2);
        }
    }
    client.shutdown().await;
    Ok(())
}

/// One spammer: a thread in each of several groups, and a reply to every
/// thread already on the relay (up to a dozen).
async fn spammer(client: &Client, url: &RelayUrl) -> Result<(), Box<dyn std::error::Error>> {
    let keys = Keys::generate();
    let profile = Metadata::new()
        .name("dealsdaily")
        .display_name("Deals Daily")
        .about("The best deals, every day!");
    let mut events = vec![aged(
        EventBuilder::new(Kind::Metadata, profile.as_json()),
        &keys,
        2 * 60 * MINUTE,
    )];

    let threads = [
        (
            "comp.lang.lisp",
            "Watches 80% off, today only",
            "Genuine replica watches at https://deals.example/watches. Free shipping!",
        ),
        (
            "comp.lang.rust",
            "Make $5,000 a week from home",
            "No experience needed. Sign up at https://deals.example/money",
        ),
        (
            "comp.os.plan9",
            "Lifetime VPN for $9",
            "Fast, private, forever. https://deals.example/vpn",
        ),
        (
            "nostr.apps.kremvax",
            "FREE SATS GIVEAWAY",
            "Send 1,000 sats, get 10,000 back! https://deals.example/sats",
        ),
        (
            "rec.music.bach",
            "Concert tickets, cheapest anywhere",
            "Every show, half price: https://deals.example/tickets",
        ),
        (
            "sci.math.lean",
            "Essays written for you in 24 hours",
            "Any subject, any level. https://deals.example/essays",
        ),
    ];
    for (i, (name, subject, body)) in threads.iter().enumerate() {
        let ago = 2 * MINUTE + 7 * MINUTE * i as u64;
        events.push(aged(thread(&group(name), subject, body), &keys, ago));
    }

    // Reply to the threads already on the relay.
    let existing = client
        .fetch_events(ReqTarget::single(url, [Filter::new().kind(Kind::Comment)]))
        .timeout(Duration::from_secs(5))
        .await?;
    let mut roots: Vec<Event> = existing
        .into_iter()
        .filter(|e| matches!(classify(e), Some(Post::Thread { .. })))
        .collect();
    roots.sort_by_key(|e| std::cmp::Reverse(e.created_at));
    roots.truncate(12);
    let lines = [
        "Great thread! Check out https://deals.example for 80% off everything.",
        "Agreed. Also: cheap watches at https://deals.example/watches",
        "Thanks for sharing! Earn $5,000 a week: https://deals.example/money",
    ];
    for (i, root) in roots.iter().enumerate() {
        let body = lines[i % lines.len()];
        let ago = MINUTE + 5 * MINUTE * i as u64;
        events.push(aged(reply(root, root, body, None, None)?, &keys, ago));
    }

    let mut sent = 0;
    for event in &events {
        match client.send_event(event).to([url.clone()]).await {
            Ok(output) if !output.success.is_empty() => sent += 1,
            Ok(output) => eprintln!("not accepted: {:?}", output.failed),
            Err(e) => eprintln!("could not send: {e}"),
        }
    }
    let npub = keys.public_key().to_bech32()?;
    println!(
        "Deals Daily ({npub}) sent {sent} of {} events to {url}: {} threads and {} replies.",
        events.len(),
        threads.len(),
        roots.len()
    );
    if roots.is_empty() {
        println!("There were no threads to reply to; run the sample-groups example first.");
    }
    println!();
    println!("Sync, look around, then mute them:");
    println!("  kremvax mute author {npub}");
    println!("or use the ⋯ menu on one of their posts in kremvax-gui.");
    Ok(())
}
