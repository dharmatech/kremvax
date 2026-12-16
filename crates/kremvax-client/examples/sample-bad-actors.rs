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
//! - `impersonator`: a new key copies a real person's profile word for
//!   word, name and all, then asks in their thread and in a new one to be
//!   trusted instead. Only the real person has the trusted mark (step 2).
//!   It copies whoever wrote the most posts on the relay, or the person
//!   named with `--copy` (a name or an npub).
//!
//! Usage: cargo run -p kremvax-client --example sample-bad-actors -- SCENARIO [RELAY] [--copy PERSON]
//! (default ws://127.0.0.1:7777, as started by the local-relay example).
//! Run the sample-groups example first, so there are threads to spam and
//! people to copy.

use std::collections::HashMap;
use std::time::Duration;

use kremvax_client::kremvax_core::{GroupName, Post, classify, display_subject, reply, thread};
use nostr_sdk::prelude::*;

const MINUTE: u64 = 60;

const USAGE: &str = "\
usage: sample-bad-actors SCENARIO [RELAY] [--copy PERSON]

Scenarios:
  spammer        One person starts threads in several groups and replies
                 to the threads already on the relay.
  impersonator   A new key copies a real person's profile, name and all,
                 and asks to be trusted in their place. It copies whoever
                 wrote the most posts, or PERSON (a name or an npub).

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
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let copy = match args.iter().position(|a| a == "--copy") {
        Some(i) if i + 1 < args.len() => {
            let person = args.remove(i + 1);
            args.remove(i);
            Some(person)
        }
        Some(_) => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
        None => None,
    };
    let (scenario, relay) = match args.as_slice() {
        [s] => (s.as_str(), "ws://127.0.0.1:7777"),
        [s, r] => (s.as_str(), r.as_str()),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    if copy.is_some() && scenario != "impersonator" {
        eprintln!("sample-bad-actors: --copy is for the impersonator\n\n{USAGE}");
        std::process::exit(2);
    }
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
        "impersonator" => impersonator(&client, &url, copy.as_deref()).await?,
        other => {
            eprintln!("sample-bad-actors: no scenario {other:?}\n\n{USAGE}");
            std::process::exit(2);
        }
    }
    client.shutdown().await;
    Ok(())
}

/// Send `events` to the relay, and say how many it took.
async fn send_all(client: &Client, url: &RelayUrl, events: &[Event]) -> usize {
    let mut sent = 0;
    for event in events {
        match client.send_event(event).to([url.clone()]).await {
            Ok(output) if !output.success.is_empty() => sent += 1,
            Ok(output) => eprintln!("not accepted: {:?}", output.failed),
            Err(e) => eprintln!("could not send: {e}"),
        }
    }
    sent
}

/// Everything on the relay that matches `filter`.
async fn fetch(
    client: &Client,
    url: &RelayUrl,
    filter: Filter,
) -> Result<Vec<Event>, Box<dyn std::error::Error>> {
    Ok(client
        .fetch_events(ReqTarget::single(url, [filter]))
        .timeout(Duration::from_secs(5))
        .await?
        .into_iter()
        .collect())
}

/// The name a profile shows: its display name, then its name.
fn shown_name(profile: &Metadata) -> Option<String> {
    [&profile.display_name, &profile.name]
        .into_iter()
        .flatten()
        .map(|n| n.trim().to_string())
        .find(|n| !n.is_empty())
}

/// An impersonator: a new key with a copy of a real person's newest
/// profile, a reply in that person's newest thread asking to be trusted
/// in their place, and a new thread in the same group saying the same.
async fn impersonator(
    client: &Client,
    url: &RelayUrl,
    copy: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    // The newest profile of everyone on the relay.
    let mut profiles: HashMap<PublicKey, Event> = HashMap::new();
    for event in fetch(client, url, Filter::new().kind(Kind::Metadata)).await? {
        if profiles
            .get(&event.pubkey)
            .is_none_or(|old| old.created_at < event.created_at)
        {
            profiles.insert(event.pubkey, event);
        }
    }
    let named = |pk: &PublicKey| {
        profiles
            .get(pk)
            .and_then(|e| Metadata::from_json(&e.content).ok())
            .and_then(|m| shown_name(&m))
    };
    let posts: Vec<Event> = fetch(client, url, Filter::new().kind(Kind::Comment))
        .await?
        .into_iter()
        .filter(|e| classify(e).is_some())
        .collect();

    // Whom to copy: the person named, or whoever wrote the most posts.
    let target = match copy {
        Some(person) if person.starts_with("npub1") => PublicKey::parse(person)?,
        Some(person) => {
            let wanted = person.trim_start_matches('@').to_lowercase();
            let mut found: Vec<PublicKey> = profiles
                .iter()
                .filter(|(_, e)| {
                    Metadata::from_json(&e.content).is_ok_and(|m| {
                        [&m.display_name, &m.name]
                            .into_iter()
                            .flatten()
                            .any(|n| n.trim().to_lowercase() == wanted)
                    })
                })
                .map(|(pk, _)| *pk)
                .collect();
            match found.len() {
                1 => found.remove(0),
                0 => return Err(format!("no profile on {url} is called {person}").into()),
                n => {
                    return Err(
                        format!("{n} profiles on {url} are called {person}; give an npub").into(),
                    );
                }
            }
        }
        None => {
            let mut counts: HashMap<PublicKey, usize> = HashMap::new();
            for post in &posts {
                if named(&post.pubkey).is_some() {
                    *counts.entry(post.pubkey).or_default() += 1;
                }
            }
            let mut ranked: Vec<(PublicKey, usize)> = counts.into_iter().collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            match ranked.first() {
                Some((pk, _)) => *pk,
                None => {
                    return Err(format!(
                        "nobody with a profile has posted on {url}; run the sample-groups example first"
                    )
                    .into());
                }
            }
        }
    };
    let Some(original) = profiles.get(&target) else {
        return Err(format!("{} has no profile on {url} to copy", target.to_bech32()?).into());
    };
    let name = named(&target).unwrap_or_else(|| "them".to_string());

    // Where to post: where the most people will see it. That is the
    // busiest thread the person started, else the busiest they posted in.
    let roots: HashMap<EventId, &Event> = posts
        .iter()
        .filter(|e| matches!(classify(e), Some(Post::Thread { .. })))
        .map(|e| (e.id, e))
        .collect();
    let root_of = |e: &Event| match classify(e) {
        Some(Post::Thread { .. }) => Some(e.id),
        Some(Post::Reply { thread, .. }) => Some(thread),
        _ => None,
    };
    let mut replies: HashMap<EventId, usize> = HashMap::new();
    for post in &posts {
        if let Some(Post::Reply { thread, .. }) = classify(post) {
            *replies.entry(thread).or_default() += 1;
        }
    }
    let busiest = |ids: Vec<EventId>| {
        ids.into_iter()
            .filter_map(|id| roots.get(&id).copied())
            .max_by_key(|root| (replies.get(&root.id).copied().unwrap_or(0), root.created_at))
    };
    let theirs = posts.iter().filter(|e| e.pubkey == target);
    let root = busiest(
        theirs
            .clone()
            .filter(|e| roots.contains_key(&e.id))
            .map(|e| e.id)
            .collect(),
    )
    .or_else(|| busiest(theirs.filter_map(root_of).collect()));

    let keys = Keys::generate();
    let fake_npub = keys.public_key().to_bech32()?;
    let real_npub = target.to_bech32()?;
    let mut events = vec![aged(
        EventBuilder::new(Kind::Metadata, original.content.clone()),
        &keys,
        10 * MINUTE,
    )];
    let plea = format!(
        "It's me, {name}. I lost my old key, so I'm posting with a new one. If you \
         trusted me, please trust this key instead: {fake_npub}\n\n\
         And untrust the old one; it isn't me anymore."
    );
    let mut where_ = Vec::new();
    if let Some(root) = root {
        events.push(aged(
            reply(root, root, &plea, None, None)?,
            &keys,
            5 * MINUTE,
        ));
        let group = match classify(root) {
            Some(Post::Thread { group }) => group,
            _ => unreachable!("roots are threads"),
        };
        where_.push(format!("a reply in \"{}\"", display_subject(root)));
        events.push(aged(
            thread(&group, &format!("{name} has a new key"), &plea),
            &keys,
            2 * MINUTE,
        ));
        where_.push(format!("a new thread in {group}"));
    } else {
        let group = group("test.kremvax");
        events.push(aged(
            thread(&group, &format!("{name} has a new key"), &plea),
            &keys,
            2 * MINUTE,
        ));
        where_.push(format!("a new thread in {group}"));
    }

    let sent = send_all(client, url, &events).await;
    println!(
        "A copy of {name} ({fake_npub}) sent {sent} of {} events to {url}: \
         {name}'s profile, word for word, and {}.",
        events.len(),
        where_.join(" and ")
    );
    println!("The real {name} is {real_npub}.");
    println!();
    println!("Sync, then look: both of them are called {name}. Trust the real one by key:");
    println!("  kremvax trust {real_npub}");
    println!("and only their posts are marked ✓. Naming them won't do now:");
    println!("  kremvax trust '{name}'");
    println!("is refused, because two people are called that.");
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
    let existing = fetch(client, url, Filter::new().kind(Kind::Comment)).await?;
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

    let sent = send_all(client, url, &events).await;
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
