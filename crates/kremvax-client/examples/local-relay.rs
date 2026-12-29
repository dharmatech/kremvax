//! A relay on your own machine, for trying Kremvax without posting to
//! public relays. Events are kept in memory and lost when it stops.
//!
//! Its limits are set high for testing: up to 100,000 events a minute per
//! connection, and up to 500 events per request (like many public
//! relays).
//!
//! Usage: cargo run -p kremvax-client --example local-relay [PORT]

use nostr_sdk::prelude::*;

const USAGE: &str = "\
usage: local-relay [PORT]

Runs a relay on this machine, for trying Kremvax without posting to public
relays. Only programs on this machine can reach it. Posts are kept in
memory, and are gone when it stops: press Ctrl-C to stop it.

PORT defaults to 7777, for a relay at ws://127.0.0.1:7777.";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    let port = match args.as_slice() {
        [] => Some(7777),
        [p] => p.parse::<u16>().ok(),
        _ => None,
    };
    let Some(port) = port else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let relay = LocalRelay::builder()
        .port(port)
        .rate_limit(RateLimit {
            max_reqs: 500,
            notes_per_minute: 100_000,
        })
        .build();
    relay.run().await?;
    println!(
        "Relay running at {}. Press Ctrl-C to stop.",
        relay.url().await
    );
    tokio::signal::ctrl_c().await?;
    relay.shutdown();
    Ok(())
}
