//! Fill a relay on your own machine with sample groups, for trying
//! Browse without public relays: Kremvax groups at several levels, a few
//! hashtag groups written the way Amethyst writes them, which Browse
//! leaves out, and a comment on a note that shares a hashtag with a group.
//! Posts are dated over the last two months, from five made-up people with
//! profiles.
//!
//! It only publishes to a relay on this machine (localhost, 127.0.0.1 or
//! [::1]), and refuses any other.
//!
//! Usage: cargo run -p kremvax-client --example sample-groups [RELAY]
//! (default ws://127.0.0.1:7777, as started by the local-relay example)

use kremvax_client::kremvax_core::{GroupName, reply, thread};
use nostr_sdk::prelude::*;

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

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

/// A thread in a hashtag group, as Amethyst writes one: no subject, no
/// index tags, a `t` tag for each hashtag in the text.
fn hashtag_thread(name: &str, text: &str, hashtags: &[&str], keys: &Keys, ago: u64) -> Event {
    let id = format!("#{name}");
    let mut tags = vec![
        Tag::parse(["I", &id]).unwrap(),
        Tag::parse(["K", "#"]).unwrap(),
        Tag::parse(["i", &id]).unwrap(),
        Tag::parse(["k", "#"]).unwrap(),
    ];
    tags.extend(hashtags.iter().map(|h| Tag::parse(["t", h]).unwrap()));
    aged(EventBuilder::new(Kind::Comment, text).tags(tags), keys, ago)
}

/// A reply in a hashtag group in strict NIP-22 style: the group stays the
/// root, the parent is an `e` tag.
fn hashtag_reply(name: &str, parent: &Event, text: &str, keys: &Keys, ago: u64) -> Event {
    let id = format!("#{name}");
    let tags = [
        Tag::parse(["I", &id]).unwrap(),
        Tag::parse(["K", "#"]).unwrap(),
        Tag::parse(["e", &parent.id.to_hex()]).unwrap(),
        Tag::parse(["k", "1111"]).unwrap(),
        Tag::parse(["p", &parent.pubkey.to_hex()]).unwrap(),
    ];
    aged(EventBuilder::new(Kind::Comment, text).tags(tags), keys, ago)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arg = std::env::args().nth(1);
    let url = RelayUrl::parse(arg.as_deref().unwrap_or("ws://127.0.0.1:7777"))?;
    let local = matches!(
        Url::parse(url.as_str())?.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]")
    );
    if !local {
        eprintln!("sample-groups: {url} is not on this machine; it only publishes to local relays");
        std::process::exit(2);
    }

    let people: Vec<(&str, Keys)> = ["Ada", "Ken", "Rob", "Grace", "Niklaus"]
        .into_iter()
        .map(|n| (n, Keys::generate()))
        .collect();
    let [ada, ken, rob, grace, nik] = [0, 1, 2, 3, 4].map(|i| &people[i].1);
    let mut events = Vec::new();
    for (name, keys) in &people {
        let profile = Metadata::new()
            .name(name.to_lowercase())
            .display_name(*name);
        events.push(aged(
            EventBuilder::new(Kind::Metadata, profile.as_json()),
            keys,
            70 * DAY,
        ));
    }

    // Kremvax groups.
    let t = |name: &str, subject: &str, body: &str, keys: &Keys, ago: u64| {
        aged(thread(&group(name), subject, body), keys, ago)
    };
    let r = |root: &Event, parent: &Event, body: &str, keys: &Keys, ago: u64| {
        aged(reply(root, parent, body, None, None).unwrap(), keys, ago)
    };
    let macros = t(
        "comp.lang.lisp",
        "Macros vs. functions for DSLs",
        "Do you reach for macros or plain functions when building a DSL?",
        ada,
        3 * DAY,
    );
    let m1 = r(
        &macros,
        &macros,
        "Functions first. A macro only when evaluation order matters.",
        ken,
        2 * DAY,
    );
    let m2 = r(
        &macros,
        &m1,
        "Agreed, and test them with macroexpand-1.",
        ada,
        2 * DAY - HOUR,
    );
    let m3 = r(
        &macros,
        &macros,
        "Reader macros are a different story.",
        rob,
        DAY,
    );
    let cl = t(
        "comp.lang.lisp",
        "Which Common Lisp for a new project?",
        "SBCL, CCL or ECL?",
        grace,
        9 * DAY,
    );
    let cl1 = r(&cl, &cl, "SBCL, unless you need to embed it.", ada, 8 * DAY);
    let old_lisp = t(
        "comp.lang.lisp",
        "Lisp in Small Pieces",
        "Worth reading in 2026?",
        ken,
        50 * DAY,
    );
    let rust = t(
        "comp.lang.rust",
        "Async traits, finally",
        "What changed for you?",
        rob,
        45 * DAY,
    );
    let rust1 = r(
        &rust,
        &rust,
        "Less boxing in our relay code.",
        grace,
        44 * DAY,
    );
    let lang = t(
        "comp.lang",
        "Languages you would teach first",
        "And why?",
        nik,
        12 * DAY,
    );
    let lang1 = r(&lang, &lang, "Pascal, of course.", nik, 11 * DAY);
    let lang2 = r(&lang, &lang1, "Scheme, with SICP.", ada, 10 * DAY);
    let plan9 = t(
        "comp.os.plan9",
        "9front on a ThinkPad X230",
        "Wi-Fi works after the latest release.",
        ken,
        6 * DAY,
    );
    let plan91 = r(&plan9, &plan9, "Which firmware did you need?", rob, 5 * DAY);
    let about = t(
        "nostr.apps.kremvax",
        "About nostr.apps.kremvax",
        "Talk about Kremvax here: bugs, ideas, the spec.",
        grace,
        20 * DAY,
    );
    let about1 = r(
        &about,
        &about,
        "Browse is in. Try `kremvax browse --scan`.",
        ada,
        HOUR,
    );
    let relays = t(
        "nostr.relays",
        "Which relays keep kind 1111 longest?",
        "Retention varies a lot.",
        rob,
        15 * DAY,
    );
    let bach = t(
        "rec.music.bach",
        "Favourite recording of the Goldberg Variations",
        "Gould 1955 or 1981?",
        nik,
        25 * DAY,
    );
    let lean = t(
        "sci.math.lean",
        "Mathlib for undergraduates",
        "Where to start?",
        grace,
        4 * DAY,
    );
    let lean1 = r(&lean, &lean, "The natural number game.", ken, 3 * DAY);
    let test = t(
        "test.kremvax",
        "Testing, testing",
        "Ignore me.",
        ada,
        2 * HOUR,
    );
    events.extend([
        macros, m1, m2, m3, cl, cl1, old_lisp, rust, rust1, lang, lang1, lang2, plan9, plan91,
        about, about1, relays, bach, lean, lean1, test,
    ]);

    // Hashtag groups from other clients: one word each, so not in Browse.
    let ask = hashtag_thread(
        "asknostr",
        "What client do you use for long reads?",
        &[],
        ken,
        2 * DAY,
    );
    let ask1 = hashtag_reply("asknostr", &ask, "Habla, mostly.", rob, DAY);
    let ask2 = hashtag_thread(
        "asknostr",
        "Best relay for a small community? #AskNostr",
        &["AskNostr", "asknostr"],
        grace,
        7 * DAY,
    );
    let food = hashtag_thread(
        "foodstr",
        "Sourdough, day 3",
        &["sourdough", "Sourdough"],
        nik,
        5 * DAY,
    );
    let xmr = hashtag_thread(
        "xmr",
        "Fees are low today #XMR #Monero",
        &["XMR", "xmr", "Monero", "monero"],
        rob,
        3 * DAY,
    );
    let siam = hashtag_thread("siamstr", "สวัสดีครับ", &[], ada, 35 * DAY);
    // The only hashtag is the group's own name, so the `t` tags are those a
    // Kremvax post there would have. A post like this once put siamstr
    // among the Kremvax groups in Browse.
    let siam2 = hashtag_thread(
        "siamstr",
        "Good morning from Chiang Mai #siamstr",
        &["siamstr"],
        grace,
        4 * DAY,
    );
    // In a top-level name with Kremvax groups under it.
    let gm = hashtag_thread("nostr", "GM #nostr", &["nostr"], nik, DAY);
    events.extend([ask, ask1, ask2, food, xmr, siam, siam2, gm]);

    // A comment on a note, sharing the hashtag `nostr` with a hierarchy.
    let note = aged(EventBuilder::new(Kind::TextNote, "gm #nostr"), ken, 2 * DAY);
    let note_id = note.id.to_hex();
    let comment = aged(
        EventBuilder::new(Kind::Comment, "gm!").tags([
            Tag::parse(["E", &note_id]).unwrap(),
            Tag::parse(["K", "1"]).unwrap(),
            Tag::parse(["e", &note_id]).unwrap(),
            Tag::parse(["k", "1"]).unwrap(),
            Tag::parse(["t", "nostr"]).unwrap(),
        ]),
        rob,
        DAY,
    );
    events.extend([note, comment]);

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
