//! A relay on your own machine, for trying Kremvax without posting to
//! public relays. Events are kept in memory and lost when it stops.
//!
//! It can start with the posts of an archive, as `kremvax export` and other
//! Nostr programs write them: one event to a line, in a file or a folder of
//! files. Each event is checked first.
//!
//! Its limits are set high for testing: up to 100,000 events a minute per
//! connection, and up to 500 events per request (like many public
//! relays).
//!
//! Usage: cargo run -p kremvax-client --example local-relay [PORT] [ARCHIVE]

use std::path::Path;

use kremvax_client::archive;
use nostr_memory::MemoryDatabase;
use nostr_sdk::prelude::*;

const USAGE: &str = "\
usage: local-relay [PORT] [ARCHIVE]

Runs a relay on this machine, for trying Kremvax without posting to public
relays. Only programs on this machine can reach it. Posts are kept in
memory, and are gone when it stops: press Ctrl-C to stop it.

PORT defaults to 7777, for a relay at ws://127.0.0.1:7777.

ARCHIVE is a file or a folder that `kremvax export` wrote, or any file with
one Nostr event to a line. The relay starts with what is in it, and never
changes it.";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    let port = |arg: &str| arg.parse::<u16>().ok();
    let (port, archive) = match args.as_slice() {
        [] => (Some(7777), None),
        [one] => match port(one) {
            Some(port) => (Some(port), None),
            None => (Some(7777), Some(one)),
        },
        [first, archive] => (port(first), Some(archive)),
        _ => (None, None),
    };
    let Some(port) = port else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let relay = LocalRelay::builder()
        .port(port)
        // The relay's own choice would keep only 75,000 events.
        .database(MemoryDatabase::unbounded())
        .rate_limit(RateLimit {
            max_reqs: 500,
            notes_per_minute: 100_000,
        })
        .build();
    if let Some(archive) = archive
        && let Err(e) = load(&relay, Path::new(archive)).await
    {
        eprintln!("local-relay: {e}");
        std::process::exit(1);
    }
    relay.run().await?;
    println!(
        "Relay running at {}. Press Ctrl-C to stop.",
        relay.url().await
    );
    tokio::signal::ctrl_c().await?;
    relay.shutdown();
    Ok(())
}

/// Give `relay` the events of an archive, and say how many it took.
async fn load(relay: &LocalRelay, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let found = archive::read(path)?;
    if found.files == 0 {
        return Err(format!("{} has no .jsonl files in it", path.display()).into());
    }
    let (mut loaded, mut refused) = (0, 0);
    for event in found.events {
        if relay.add_event(event).await?.is_success() {
            loaded += 1;
        } else {
            refused += 1;
        }
    }
    println!(
        "Loaded {} from {}.",
        plural(loaded, "event"),
        path.display()
    );
    if refused > 0 {
        println!(
            "Left out {}: there twice, replaced, deleted or expired.",
            plural(refused, "event")
        );
    }
    if found.bad_lines > 0 {
        println!(
            "Skipped {} without a valid event.",
            plural(found.bad_lines, "line")
        );
    }
    Ok(())
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}
