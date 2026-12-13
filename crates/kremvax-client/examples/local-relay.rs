//! A relay on your own machine, for trying Kremvax without posting to
//! public relays. Events are kept in memory and lost when it stops.
//!
//! Its limits are set high for testing: up to 100,000 events a minute per
//! connection, and up to 500 events per request (like many public
//! relays).
//!
//! Usage: cargo run -p kremvax-client --example local-relay [PORT]

use nostr_sdk::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port: u16 = match std::env::args().nth(1) {
        Some(p) => p.parse()?,
        None => 7777,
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
