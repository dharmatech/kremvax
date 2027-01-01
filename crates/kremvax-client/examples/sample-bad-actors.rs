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
//! - `chain`: Avery trusts Blake, Blake trusts Casey, and Casey trusts
//!   Drew; each posts in one thread in test.kremvax. Trust Avery, and the
//!   trust depth decides who else is marked (step 3).
//! - `bad-vouch`: Frankie vouches for Gale and for Rex, a troll whose own
//!   list vouches for two sock puppets, all posting in one thread in
//!   test.kremvax. Trust Frankie, and Rex is marked through them; "don't
//!   trust" Rex, and Rex and the puppets lose the mark (step 3).
//! - `flood`: a thousand new keys each post once: most start threads in
//!   test.kremvax, the rest reply in threads already on the relay and in a
//!   newcomer's question, which Frankie (from `bad-vouch`) answers. A
//!   reading mode collapses or hides the strangers, and the newcomer stays
//!   because someone trusted replied to them (step 4).
//! - `like-flood`: Rex, the troll from `bad-vouch`, posts an ad in
//!   test.kremvax and another under Nova's question, and 2,500 new keys
//!   like them. Frankie likes Nova's question. A reading mode that hides
//!   people you don't know doesn't count the new keys' likes, and Frankie's
//!   counts though the flood came after it (docs/likes.md). With `--post
//!   ID`, the new keys like that post instead, one of yours for example,
//!   all within the last half minute, and nobody posts anything.
//!
//! The named people in `chain`, `bad-vouch`, `flood` and `like-flood` have the same keys
//! every time (made from their names), so one scenario can answer as
//! someone from another: the flood's Frankie is the one you trusted in
//! `bad-vouch`. Anyone who reads this file can sign as them, which is fine
//! on a relay on your own machine and nowhere else.
//!
//! Usage: cargo run -p kremvax-client --example sample-bad-actors -- SCENARIO [RELAY] [--copy PERSON] [--post ID]
//! (default ws://127.0.0.1:7777, as started by the local-relay example).
//! For `spammer` and `impersonator`, run the sample-showcase example first,
//! so there are threads to spam and people to copy; `chain` and
//! `bad-vouch` bring their own, and `flood` replies in whatever threads
//! it finds.

use std::collections::HashMap;
use std::time::Duration;

use kremvax_client::kremvax_core::{
    GroupName, Post, classify, display_subject, index_group, like, reply, thread,
};
use nostr_sdk::prelude::*;

const MINUTE: u64 = 60;

const USAGE: &str = "\
usage: sample-bad-actors SCENARIO [RELAY] [--copy PERSON] [--post ID]

Scenarios:
  spammer        One person starts threads in several groups and replies
                 to the threads already on the relay.
  impersonator   A new key copies a real person's profile, name and all,
                 and asks to be trusted in their place. It copies whoever
                 wrote the most posts, or PERSON (a name or an npub).
  chain          Avery trusts Blake, Blake trusts Casey, Casey trusts
                 Drew, and each posts in test.kremvax: trust Avery and
                 change the trust depth.
  bad-vouch      Frankie vouches for Gale and for Rex, a troll who vouches
                 for two sock puppets, all posting in test.kremvax: trust
                 Frankie, then distrust Rex.
  flood          A thousand new keys each post once, in test.kremvax and in
                 the threads already on the relay. Nova, a newcomer, asks a
                 question and Frankie answers: trust Frankie and change the
                 reading mode.
  like-flood     2,500 new keys like the ads that Rex posts in
                 test.kremvax, and Frankie likes Nova's question: trust
                 Frankie and change the reading mode. With --post, they
                 like the post with that id (in full) instead.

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

/// Take `name` and its value out of `args`, if it is there.
fn option(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    if i + 1 == args.len() {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    let value = args.remove(i + 1);
    args.remove(i);
    Some(value)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    let copy = option(&mut args, "--copy");
    let post = option(&mut args, "--post");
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
    if post.is_some() && scenario != "like-flood" {
        eprintln!("sample-bad-actors: --post is for the like-flood\n\n{USAGE}");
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
        "chain" => chain(&client, &url).await?,
        "bad-vouch" => bad_vouch(&client, &url).await?,
        "flood" => flood(&client, &url).await?,
        "like-flood" => match post {
            Some(id) => flood_post(&client, &url, &id).await?,
            None => like_flood(&client, &url).await?,
        },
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

/// Someone made up for a scenario: a key, and a profile with a name and a
/// line about them.
struct Person {
    keys: Keys,
    name: &'static str,
    about: &'static str,
}

impl Person {
    /// Someone with the key made from `name`: the same every run.
    fn new(name: &'static str, about: &'static str) -> Self {
        Self {
            keys: fixed_keys(name),
            name,
            about,
        }
    }

    fn npub(&self) -> String {
        self.keys.public_key().to_bech32().expect("keys encode")
    }

    /// Their profile, dated `ago` seconds back.
    fn profile(&self, ago: u64) -> Event {
        let profile = Metadata::new().name(self.name).about(self.about);
        aged(
            EventBuilder::new(Kind::Metadata, profile.as_json()),
            &self.keys,
            ago,
        )
    }

    /// Their Kremvax trust list, naming `people`, dated `ago` seconds back.
    fn trusts(&self, people: &[&Person], ago: u64) -> Event {
        let people: Vec<PublicKey> = people.iter().map(|p| p.keys.public_key()).collect();
        aged(kremvax_client::trust::trust_list(&people), &self.keys, ago)
    }
}

/// A key made from `name`, the same every run. FNV-1a, four times over,
/// gives the 32 bytes: not a secret, just a fixed key for a made-up person.
fn fixed_keys(name: &str) -> Keys {
    let mut bytes = [0u8; 32];
    for (i, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for b in format!("kremvax sample person {i} {name}").bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        chunk.copy_from_slice(&hash.to_be_bytes());
    }
    Keys::new(SecretKey::from_slice(&bytes).expect("a valid secret key"))
}

/// A chain of trust: Avery trusts Blake, Blake trusts Casey, Casey trusts
/// Drew. Each replies to the one before in a thread Avery starts, and
/// Emery, whom nobody trusts, replies too.
async fn chain(client: &Client, url: &RelayUrl) -> Result<(), Box<dyn std::error::Error>> {
    let avery = Person::new("Avery", "Started the chain.");
    let blake = Person::new("Blake", "Trusted by Avery.");
    let casey = Person::new("Casey", "Trusted by Blake.");
    let drew = Person::new("Drew", "Trusted by Casey.");
    let emery = Person::new("Emery", "Trusted by nobody yet.");
    let group = group("test.kremvax");
    let root = aged(
        thread(
            &group,
            "How far should trust go?",
            "I trust Blake. Blake trusts Casey, and Casey trusts Drew. Which of us \
             does your Kremvax mark?",
        ),
        &avery.keys,
        50 * MINUTE,
    );
    let b = aged(
        reply(
            &root,
            &root,
            "Avery vouched for me, and I vouch for Casey.",
            None,
            None,
        )?,
        &blake.keys,
        40 * MINUTE,
    );
    let c = aged(
        reply(
            &root,
            &b,
            "Blake vouched for me, and I vouch for Drew.",
            None,
            None,
        )?,
        &casey.keys,
        30 * MINUTE,
    );
    let d = aged(
        reply(
            &root,
            &c,
            "Casey vouched for me. Am I trusted where you sit?",
            None,
            None,
        )?,
        &drew.keys,
        20 * MINUTE,
    );
    let e = aged(
        reply(&root, &root, "Nobody has vouched for me yet.", None, None)?,
        &emery.keys,
        10 * MINUTE,
    );
    let mut events: Vec<Event> = [&avery, &blake, &casey, &drew, &emery]
        .iter()
        .map(|p| p.profile(2 * 60 * MINUTE))
        .collect();
    events.push(avery.trusts(&[&blake], 60 * MINUTE));
    events.push(blake.trusts(&[&casey], 60 * MINUTE));
    events.push(casey.trusts(&[&drew], 60 * MINUTE));
    events.extend([root, b, c, d, e]);

    let sent = send_all(client, url, &events).await;
    println!(
        "The chain sent {sent} of {} events to {url}: five profiles, three trust lists \
         (Avery trusts Blake, Blake trusts Casey, Casey trusts Drew) and a thread in {group}.",
        events.len()
    );
    println!("Avery is {}.", avery.npub());
    println!();
    println!("Subscribe, trust Avery by key, and sync:");
    println!("  kremvax subscribe {group}");
    println!("  kremvax trust {}", avery.npub());
    println!("  kremvax sync");
    println!(
        "At trust depth 2, the default, Avery is marked ✓ and Blake ✓ via Avery. Raise the \
         depth and sync again:"
    );
    println!("  kremvax trust-depth 3");
    println!("  kremvax sync");
    println!(
        "and Casey is marked ✓ via Avery → Blake. Drew, four hops away, is past the cap, and \
         Emery is trusted by nobody. `kremvax trust-depth 1` leaves only Avery."
    );
    Ok(())
}

/// A bad vouch: Frankie vouches for Gale and for Rex, a troll, whose own
/// list vouches for two sock puppets. They all post in a thread Frankie
/// starts.
async fn bad_vouch(client: &Client, url: &RelayUrl) -> Result<(), Box<dyn std::error::Error>> {
    let frankie = Person::new("Frankie", "Friendly, and quick to vouch.");
    let gale = Person::new("Gale", "Emacs since 1998.");
    let rex = Person::new("Rex", "Says what everyone thinks.");
    let echo1 = Person::new("Echo One", "Agrees with Rex.");
    let echo2 = Person::new("Echo Two", "Also agrees with Rex.");
    let group = group("test.kremvax");
    let root = aged(
        thread(
            &group,
            "Say hello to some friends",
            "I've added Gale and Rex to my trust list. Say hi!",
        ),
        &frankie.keys,
        50 * MINUTE,
    );
    let g = aged(
        reply(
            &root,
            &root,
            "Hi all! Happy to help anyone getting started with Emacs.",
            None,
            None,
        )?,
        &gale.keys,
        40 * MINUTE,
    );
    let r = aged(
        reply(
            &root,
            &root,
            "Emacs is bloated junk, and so is everyone who uses it.",
            None,
            None,
        )?,
        &rex.keys,
        30 * MINUTE,
    );
    let e1 = aged(
        reply(&root, &r, "Rex is right.", None, None)?,
        &echo1.keys,
        20 * MINUTE,
    );
    let e2 = aged(
        reply(&root, &r, "Totally agree with Rex.", None, None)?,
        &echo2.keys,
        10 * MINUTE,
    );
    let mut events: Vec<Event> = [&frankie, &gale, &rex, &echo1, &echo2]
        .iter()
        .map(|p| p.profile(2 * 60 * MINUTE))
        .collect();
    events.push(frankie.trusts(&[&gale, &rex], 60 * MINUTE));
    events.push(rex.trusts(&[&echo1, &echo2], 60 * MINUTE));
    events.extend([root, g, r, e1, e2]);

    let sent = send_all(client, url, &events).await;
    println!(
        "The bad vouch sent {sent} of {} events to {url}: five profiles, two trust lists \
         (Frankie trusts Gale and Rex; Rex trusts Echo One and Echo Two) and a thread in {group}.",
        events.len()
    );
    println!("Frankie is {}.", frankie.npub());
    println!("Rex is {}.", rex.npub());
    println!();
    println!("Subscribe, trust Frankie by key, and sync:");
    println!("  kremvax subscribe {group}");
    println!("  kremvax trust {}", frankie.npub());
    println!("  kremvax sync");
    println!(
        "Frankie vouches for Gale and Rex, so both are marked ✓ via Frankie. At trust depth 3 \
         (`kremvax trust-depth 3`, then sync), Rex's own list marks the echoes ✓ via \
         Frankie → Rex. Then don't trust Rex:"
    );
    println!("  kremvax distrust {}", rex.npub());
    println!(
        "Rex is marked ✗, and the echoes lose the mark too; Gale keeps it. Nothing is \
         published. `kremvax undistrust {}` undoes it.",
        rex.npub()
    );
    Ok(())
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
                        "nobody with a profile has posted on {url}; run sample-showcase first"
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
        println!("There were no threads to reply to; run sample-showcase first.");
    }
    println!();
    println!("Sync, look around, then mute them:");
    println!("  kremvax mute author {npub}");
    println!("or use the ⋯ menu on one of their posts in kremvax-gui.");
    Ok(())
}

/// How many new keys the flood makes; each posts once.
const FLOOD_KEYS: usize = 1_000;

/// Of them, how many start threads; the rest reply.
const FLOOD_THREADS: usize = 700;

/// Of the replies, how many go into the newcomer's thread when there are
/// other threads on the relay to reply in.
const FLOOD_IN_NEWCOMER: usize = 150;

/// Numbers that look random and are the same every run (xorshift64*), so
/// the flood lands in the same places each time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// A number from 0 to `n` - 1.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// The flood: a thousand new keys, each posting once. Most start threads
/// in test.kremvax; the rest reply, half in Nova's question and half in
/// the threads already on the relay, some to the replies there. Two in
/// three have a made-up profile. Nova, a newcomer nobody trusts, asks a
/// question in test.kremvax, Frankie (from `bad-vouch`) answers, and Nova
/// thanks them.
async fn flood(client: &Client, url: &RelayUrl) -> Result<(), Box<dyn std::error::Error>> {
    let group = group("test.kremvax");
    let frankie = Person::new("Frankie", "Friendly, and quick to vouch.");
    let nova = Person::new("Nova", "New to Emacs, and to Kremvax.");

    // The threads already on the relay, with their posts, before the flood.
    let existing: Vec<Event> = fetch(client, url, Filter::new().kind(Kind::Comment))
        .await?
        .into_iter()
        .filter(|e| classify(e).is_some())
        .collect();
    let mut threads: HashMap<EventId, (Event, Vec<Event>)> = HashMap::new();
    for e in &existing {
        if matches!(classify(e), Some(Post::Thread { .. })) {
            threads.insert(e.id, (e.clone(), vec![e.clone()]));
        }
    }
    for e in &existing {
        if let Some(Post::Reply { thread, .. }) = classify(e)
            && let Some((_, posts)) = threads.get_mut(&thread)
        {
            posts.push(e.clone());
        }
    }
    let mut others: Vec<(Event, Vec<Event>)> = threads.into_values().collect();
    others.sort_by_key(|(root, _)| (root.created_at, root.id));

    // Nova's question, Frankie's answer, and Nova's thanks.
    let question = aged(
        thread(
            &group,
            "New here: where do I start with Emacs?",
            "I've used vi for years and want to give Emacs a real try. Is the built-in \
             tutorial the place to start, or a starter kit?",
        ),
        &nova.keys,
        100 * MINUTE,
    );
    let answer = aged(
        reply(
            &question,
            &question,
            "Welcome! Start with the tutorial (C-h t), then try Evil mode if your fingers \
             miss vi. Ask here whenever you get stuck.",
            None,
            None,
        )?,
        &frankie.keys,
        50 * MINUTE,
    );
    let thanks = aged(
        reply(
            &question,
            &answer,
            "Thank you! The tutorial it is.",
            None,
            None,
        )?,
        &nova.keys,
        40 * MINUTE,
    );

    let first = [
        "lucky", "crypto", "moon", "real", "daily", "free", "alpha", "top", "sats", "best",
    ];
    let second = [
        "deals", "gains", "trader", "news", "bot", "fan", "guru", "king", "hub", "drops",
    ];
    let subjects = [
        "FREE SATS for the first 100 replies",
        "Emacs is dead, switch now",
        "You won't believe this config trick",
        "Earn $500 a day from home",
        "Who else is here from the giveaway?",
        "Follow me, I follow back",
        "Best VPN deal of the year",
        "Hot take: vim won",
        "Airdrop live now",
        "Is this thing on?",
    ];
    let bodies = [
        "Claim yours at https://flood.example before it's gone.",
        "Seriously, everyone is moving on. https://flood.example/switch",
        "Click here: https://flood.example/trick",
        "No experience needed: https://flood.example/money",
        "Reply with your npub and get 1,000 sats!",
        "Like and follow for more.",
    ];
    let replies = [
        "First!",
        "Great post! Check my profile for free sats.",
        "This.",
        "+1",
        "Follow me for more like this.",
        "Who else is here from the giveaway? https://flood.example",
        "Emacs is dead anyway.",
        "Totally agree.",
    ];

    let mut dice = Dice(0x6b72_656d_7661_78f1);
    let mut events = vec![nova.profile(3 * 60 * MINUTE)];
    // Frankie's profile, unless `bad-vouch` already sent a newer one.
    let frankies = Filter::new()
        .kind(Kind::Metadata)
        .author(frankie.keys.public_key());
    if fetch(client, url, frankies).await?.is_empty() {
        events.push(frankie.profile(3 * 60 * MINUTE));
    }
    events.extend([question.clone(), answer.clone(), thanks]);
    let in_newcomer = if others.is_empty() {
        FLOOD_KEYS - FLOOD_THREADS
    } else {
        FLOOD_IN_NEWCOMER
    };
    // The flood's replies in Nova's thread so far, for replies to replies.
    let mut in_question: Vec<Event> = Vec::new();
    let mut profiles = 0;
    let mut touched: HashMap<EventId, usize> = HashMap::new();
    for i in 0..FLOOD_KEYS {
        let keys = Keys::generate();
        if i % 3 != 0 {
            let name = format!(
                "{}{}{}",
                dice.pick(&first),
                dice.pick(&second),
                dice.below(1000)
            );
            let profile = Metadata::new().name(&name).about("Here for the giveaway.");
            events.push(aged(
                EventBuilder::new(Kind::Metadata, profile.as_json()),
                &keys,
                2 * 60 * MINUTE,
            ));
            profiles += 1;
        }
        let post = if i < FLOOD_THREADS {
            // Spread over the last 90 minutes.
            let ago = MINUTE + (dice.below(89 * 60) as u64);
            aged(
                thread(&group, dice.pick(&subjects), dice.pick(&bodies)),
                &keys,
                ago,
            )
        } else if i < FLOOD_THREADS + in_newcomer {
            // After Nova asked: to Nova, now and then to another flood
            // reply, and a few to Frankie's answer.
            let ago = MINUTE + dice.below(98 * 60) as u64;
            let parent = match dice.below(10) {
                0..=1 if !in_question.is_empty() => dice.pick(&in_question).clone(),
                2 => answer.clone(),
                _ => question.clone(),
            };
            let ago = ago.min(parent_age(&parent).saturating_sub(10));
            let event = aged(
                reply(&question, &parent, dice.pick(&replies), None, None)?,
                &keys,
                ago,
            );
            in_question.push(event.clone());
            event
        } else {
            // In a thread already on the relay, to any post in it.
            let (root, posts) = dice.pick(&others);
            let parent = dice.pick(posts);
            *touched.entry(root.id).or_default() += 1;
            let ago =
                (MINUTE + dice.below(89 * 60) as u64).min(parent_age(parent).saturating_sub(10));
            aged(
                reply(root, parent, dice.pick(&replies), None, None)?,
                &keys,
                ago.max(1),
            )
        };
        events.push(post);
    }

    let sent = send_all(client, url, &events).await;
    let elsewhere = FLOOD_KEYS - FLOOD_THREADS - in_newcomer;
    println!(
        "The flood sent {sent} of {} events to {url}: {FLOOD_KEYS} new keys, each posting \
         once ({FLOOD_THREADS} threads in {group}, {in_newcomer} replies in Nova's question{}), \
         {profiles} of them with a profile; and Nova's question, which Frankie answered.",
        events.len(),
        if elsewhere > 0 {
            format!(" and {elsewhere} in {} other threads", touched.len())
        } else {
            String::new()
        }
    );
    println!("Frankie is {}.", frankie.npub());
    println!("Nova is {}.", nova.npub());
    println!();
    println!("Subscribe, trust Frankie by key, and sync:");
    println!("  kremvax subscribe {group}");
    println!("  kremvax trust {}", frankie.npub());
    println!("  kremvax sync");
    println!("Everyone is shown at first. Collapse the people you don't know:");
    println!("  kremvax reading-mode collapse");
    println!("  kremvax threads {group}");
    println!(
        "Their threads move behind one line at the end, and in Nova's question each run of \
         their replies is one line. Nova stays: Frankie, whom you trust, answered them."
    );
    println!("  kremvax reading-mode trusted");
    println!(
        "removes the strangers' posts, leaving a count, and `kremvax reading-mode everyone` \
         shows them again."
    );
    println!(
        "In kremvax-gui, the switch above the thread list does the same: People you don't \
         know: Show, Collapse, Hide."
    );
    Ok(())
}

/// How many seconds ago `event` was written.
fn parent_age(event: &Event) -> u64 {
    Timestamp::now()
        .as_secs()
        .saturating_sub(event.created_at.as_secs())
}

/// How many new keys like Rex's thread, and his reply to Nova. Together
/// they are more than a sync takes (`SyncOptions::max_reactions`).
const LIKES_ON_THREAD: usize = 2_200;
const LIKES_ON_REPLY: usize = 300;

/// [`send_all`], several at a time: one by one, waiting for each answer
/// takes long.
async fn send_all_at_once(client: &Client, url: &RelayUrl, events: &[Event]) -> usize {
    use futures::StreamExt;

    let parts: Vec<&[Event]> = events.chunks(events.len().div_ceil(16)).collect();
    futures::stream::iter(parts)
        .map(|part| send_all(client, url, part))
        .buffer_unordered(16)
        .collect::<Vec<usize>>()
        .await
        .into_iter()
        .sum()
}

/// As many new keys as in [`like_flood`] like the post with the id `id`.
async fn flood_post(
    client: &Client,
    url: &RelayUrl,
    id: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let id = EventId::from_hex(id)?;
    let Some(post) = fetch(client, url, Filter::new().id(id)).await?.pop() else {
        return Err(format!("{url} has no post {}", id.to_hex()).into());
    };
    let group = index_group(&post);
    let mut dice = Dice(0x6b72_656d_6c69_6b65);
    let events: Vec<Event> = (0..LIKES_ON_THREAD + LIKES_ON_REPLY)
        .map(|_| {
            let ago = dice.below(30) as u64;
            aged(like(&post, group.as_ref(), None), &Keys::generate(), ago)
        })
        .collect();
    let sent = send_all_at_once(client, url, &events).await;
    println!("Sent {sent} likes of {} by new keys to {url}.", id.to_hex());
    Ok(())
}

async fn like_flood(client: &Client, url: &RelayUrl) -> Result<(), Box<dyn std::error::Error>> {
    let group = group("test.kremvax");
    let frankie = Person::new("Frankie", "Friendly, and quick to vouch.");
    let nova = Person::new("Nova", "New to Emacs, and to Kremvax.");
    let rex = Person::new("Rex", "Deals, and opinions about your editor.");

    let ad = aged(
        thread(
            &group,
            "Best deal of the year",
            "Everyone loves it: just look at the likes. https://flood.example/deal",
        ),
        &rex.keys,
        95 * MINUTE,
    );
    let question = aged(
        thread(
            &group,
            "Which Emacs manual do I read first?",
            "There's the Emacs manual, the Emacs Lisp Introduction and the Elisp \
             reference. Where did you start?",
        ),
        &nova.keys,
        94 * MINUTE,
    );
    let reply = aged(
        reply(
            &question,
            &question,
            "None of them. Buy my course: https://flood.example/course",
            None,
            None,
        )?,
        &rex.keys,
        93 * MINUTE,
    );
    let mut dice = Dice(0x6b72_656d_6c69_6b65);
    let mut events = vec![
        nova.profile(3 * 60 * MINUTE),
        rex.profile(3 * 60 * MINUTE),
        frankie.profile(3 * 60 * MINUTE),
        ad.clone(),
        question.clone(),
        reply.clone(),
        // Before all the others.
        aged(
            like(&question, Some(&group), None),
            &frankie.keys,
            90 * MINUTE,
        ),
    ];
    for i in 0..LIKES_ON_THREAD + LIKES_ON_REPLY {
        let post = if i < LIKES_ON_THREAD { &ad } else { &reply };
        let ago = MINUTE + dice.below(80 * 60) as u64;
        events.push(aged(like(post, Some(&group), None), &Keys::generate(), ago));
    }
    let sent = send_all_at_once(client, url, &events).await;

    println!(
        "Sent {sent} of {} events to {url}: Rex's ad in {group}, which {LIKES_ON_THREAD} new \
         keys like; Nova's question, which Frankie likes; and Rex's ad under it, which \
         {LIKES_ON_REPLY} more new keys like.",
        events.len()
    );
    println!("Frankie is {}.", frankie.npub());
    println!();
    println!("Subscribe, trust Frankie by key, and sync:");
    println!("  kremvax subscribe {group}");
    println!("  kremvax trust {}", frankie.npub());
    println!("  kremvax sync");
    println!("Everyone's likes count at first. Leave out those of people you don't know:");
    println!("  kremvax show {}", ad.id.to_hex());
    println!("  kremvax reading-mode collapse");
    println!("  kremvax show {}", ad.id.to_hex());
    println!("  kremvax show {}", question.id.to_hex());
    Ok(())
}
