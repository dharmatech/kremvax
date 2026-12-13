//! A relay on your own machine, for trying Kremvax without posting to
//! public relays. Events are kept in memory and lost when it stops.
//!
//! Usage: cargo run -p kremvax-client --example local-relay [PORT]

use nostr_sdk::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port: u16 = match std::env::args().nth(1) {
        Some(p) => p.parse()?,
        None => 7777,
    };
    let relay = LocalRelay::builder().port(port).build();
    relay.run().await?;
    println!(
        "Relay running at {}. Press Ctrl-C to stop.",
        relay.url().await
    );
    tokio::signal::ctrl_c().await?;
    relay.shutdown();
    Ok(())
}
