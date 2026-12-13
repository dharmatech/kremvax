//! Phase 0 protocol spike.
//!
//! Starts an in-process relay, publishes a small discussion written by
//! three people across several groups, fetches it back with the relay
//! queries from `docs/spec.md` section 6, stores everything in a SQLite
//! file, then shuts the relay down and answers the same queries offline
//! from the SQLite store. Finally it rebuilds and prints a thread tree.
//!
//! Usage: protocol-spike [path/to/spike.db]

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::Duration;

use kremvax_core::{
    GroupName, Post, ThreadTree, classify, display_subject, reply, subject_tag, thread,
};
use nostr_sdk::prelude::*;
use nostr_sqlite::store::NostrSqlite;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const TIMEOUT: Duration = Duration::from_secs(5);

struct Clock(u64);

impl Clock {
    /// Stamp events one second apart so sibling order is predictable.
    fn sign(&mut self, builder: EventBuilder, keys: &Keys) -> Res<Event> {
        self.0 += 1;
        Ok(builder
            .custom_created_at(Timestamp::from(self.0))
            .finalize(keys)?)
    }
}

fn group(name: &str) -> GroupName {
    GroupName::parse(name).expect("valid group name")
}

fn thread_filter(g: &GroupName) -> Filter {
    Filter::new()
        .kind(Kind::Comment)
        .custom_tag(SingleLetterTag::UPPERCASE_I, g.identifier())
}

fn replies_filter(threads: &[EventId]) -> Filter {
    Filter::new().kind(Kind::Comment).custom_tags(
        SingleLetterTag::UPPERCASE_E,
        threads.iter().map(|id| id.to_hex()),
    )
}

fn subtree_filter(g: &GroupName) -> Filter {
    Filter::new()
        .kind(Kind::Comment)
        .custom_tag(SingleLetterTag::LOWERCASE_T, g.as_str())
}

#[tokio::main]
async fn main() -> Res<()> {
    let db_path: PathBuf = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("kremvax-spike.db"));
    if db_path.exists() {
        std::fs::remove_file(&db_path)?;
    }

    // --- 1. Relay and client -------------------------------------------
    let relay = MockRelay::run().await?;
    let url = relay.url().await;
    println!("1. In-process relay running at {url}");

    let client = Client::default();
    client.add_relay(&url).await?;
    client.connect().and_wait(TIMEOUT).await;

    // --- 2. Publish a discussion -----------------------------------------
    let alice = Keys::generate();
    let bob = Keys::generate();
    let carol = Keys::generate();
    let names: HashMap<PublicKey, &str> = HashMap::from([
        (alice.public_key(), "alice"),
        (bob.public_key(), "bob"),
        (carol.public_key(), "carol"),
    ]);

    let lisp = group("comp.lang.lisp");
    let scheme = group("comp.lang.scheme");
    let lang = group("comp.lang");
    let lean = group("sci.math.lean");
    let hint = url.as_str();

    let mut clock = Clock(Timestamp::now().as_secs() - 1000);
    let t1 = clock.sign(
        thread(
            &lisp,
            "Macros vs. functions for DSLs",
            "Do you reach for macros or plain functions?",
        ),
        &alice,
    )?;
    let r1 = clock.sign(
        reply(
            &t1,
            &t1,
            "Functions first, macros when evaluation order matters.",
            None,
            Some(hint),
        )?,
        &bob,
    )?;
    let r2 = clock.sign(
        reply(
            &t1,
            &r1,
            "Agreed. Do you test macros by expanding them?",
            None,
            Some(hint),
        )?,
        &alice,
    )?;
    let r3 = clock.sign(
        reply(
            &t1,
            &t1,
            "Hygiene is the real question here.",
            Some("Hygiene (was: Macros vs. functions)"),
            Some(hint),
        )?,
        &carol,
    )?;
    let r4 = clock.sign(
        reply(
            &t1,
            &r2,
            "Yes, with macroexpand-1 in the REPL.",
            None,
            Some(hint),
        )?,
        &bob,
    )?;
    // A reply written by a strict NIP-22 client: the group stays the root
    // scope and only the parent is named (spec section 5.2, rule 3).
    let loose = clock.sign(
        EventBuilder::new(Kind::Comment, "Written by a strict NIP-22 client.").tags([
            Tag::parse(["I", lisp.identifier().as_str()])?,
            Tag::parse(["K", "#"])?,
            Tag::parse([
                "e",
                r3.id.to_hex().as_str(),
                hint,
                carol.public_key().to_hex().as_str(),
            ])?,
            Tag::parse(["k", "1111"])?,
            Tag::parse(["p", carol.public_key().to_hex().as_str()])?,
        ]),
        &bob,
    )?;
    let t2 = clock.sign(
        thread(
            &scheme,
            "call/cc in practice",
            "Where have you actually used call/cc?",
        ),
        &bob,
    )?;
    let t3 = clock.sign(
        thread(
            &lang,
            "Which Lisp to learn first?",
            "Posted at the comp.lang level itself.",
        ),
        &carol,
    )?;
    let t4 = clock.sign(
        thread(
            &lean,
            "Tactics for beginners",
            "Outside the comp hierarchy.",
        ),
        &alice,
    )?;
    // Noise: a NIP-22 comment on a web page that happens to use the same
    // hashtag. `t` tags are only an index, so this must be ignored.
    let noise = clock.sign(
        EventBuilder::new(Kind::Comment, "Nice article!").tags([
            Tag::parse(["I", "https://example.com/article"])?,
            Tag::parse(["K", "web"])?,
            Tag::parse(["t", "comp.lang"])?,
        ]),
        &carol,
    )?;

    let all = [&t1, &r1, &r2, &r3, &r4, &loose, &t2, &t3, &t4, &noise];
    for event in all {
        client.send_event(event).await?;
    }
    println!("2. Published {} events by alice, bob and carol", all.len());
    println!(
        "   Example reply as sent on the wire:\n{}",
        indent(&r2.as_pretty_json(), 6)
    );

    // --- 3. Fetch with the spec's queries and store locally --------------
    let store = NostrSqlite::builder().in_file(&db_path).build().await?;

    let q_threads = thread_filter(&lisp);
    let q_replies = replies_filter(&[t1.id]);
    let q_subtree = subtree_filter(&lang);

    println!("3. Relay queries (spec section 6):");
    let mut fetched: BTreeSet<Event> = BTreeSet::new();
    for (label, filter) in [
        ("threads in comp.lang.lisp", &q_threads),
        ("replies to the Macros thread", &q_replies),
        ("everything under comp.lang", &q_subtree),
    ] {
        let events = client.fetch_events(filter.clone()).timeout(TIMEOUT).await?;
        println!(
            "   {label:<30} {}  ->  {} events",
            filter.as_json(),
            events.len()
        );
        describe(&events, &names);
        fetched.extend(events);
    }
    for event in &fetched {
        event.verify()?;
        store.save_event(event).await?;
    }
    println!(
        "   Verified signatures and saved {} distinct events to {}",
        fetched.len(),
        db_path.display()
    );

    // --- 4. Go offline and answer the same queries from SQLite -----------
    client.shutdown().await;
    relay.shutdown();
    println!("4. Relay shut down. Same queries against the local SQLite store:");
    let mut offline: BTreeSet<Event> = BTreeSet::new();
    for (label, filter) in [
        ("threads in comp.lang.lisp", &q_threads),
        ("replies to the Macros thread", &q_replies),
        ("everything under comp.lang", &q_subtree),
    ] {
        let events = store.query(filter.clone()).await?;
        println!("   {label:<30} ->  {} events", events.len());
        offline.extend(events);
    }

    // --- 5. Hierarchy seen under comp.lang -------------------------------
    let subtree = store.query(q_subtree.clone()).await?;
    let mut groups: BTreeSet<String> = BTreeSet::new();
    for event in &subtree {
        if let Some(Post::Thread { group }) = classify(event) {
            groups.insert(group.to_string());
        }
    }
    println!("5. Groups with threads under comp.lang (decided by each thread's I tag):");
    for g in &groups {
        println!("   {g}");
    }

    // --- 6. Rebuild the thread tree from the offline store ---------------
    let root = store
        .event_by_id(&t1.id)
        .await?
        .ok_or("thread missing from store")?;
    let tree = ThreadTree::build(&root, offline.iter());
    println!("6. Thread tree rebuilt offline ({} posts):", tree.len());
    for line in tree.lines() {
        let event = &line.node.event;
        let who = names.get(&event.pubkey).copied().unwrap_or("?");
        let subject = match subject_tag(event) {
            Some(s) if line.depth > 0 && Some(s) != subject_tag(&root) => format!("  [{s}]"),
            _ => String::new(),
        };
        let text = if line.depth == 0 {
            display_subject(event)
        } else {
            event.content.clone()
        };
        println!("   {}{who}: {text}{subject}", line.prefix);
    }

    Ok(())
}

fn describe(events: &BTreeSet<Event>, names: &HashMap<PublicKey, &str>) {
    let mut rows: Vec<_> = events.iter().collect();
    rows.sort_by_key(|e| e.created_at);
    for event in rows {
        let who = names.get(&event.pubkey).copied().unwrap_or("?");
        let kind = match classify(event) {
            Some(Post::Thread { group }) => format!("thread in {group}"),
            Some(Post::Reply { .. }) => "reply".to_string(),
            Some(Post::LooseReply { .. }) => "strict NIP-22 reply".to_string(),
            None => "ignored (not a Kremvax post)".to_string(),
        };
        let text: String = event.content.chars().take(40).collect();
        println!("      - {who:<5} {kind:<28} {text}");
    }
}

fn indent(text: &str, spaces: usize) -> String {
    let pad = " ".repeat(spaces);
    text.lines()
        .map(|l| format!("{pad}{l}"))
        .collect::<Vec<_>>()
        .join("\n")
}
