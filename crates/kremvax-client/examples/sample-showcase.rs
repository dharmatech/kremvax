//! Fill a relay on your own machine with a Usenet-style showcase, for
//! screenshots: about twenty groups in the classic hierarchies (comp, sci,
//! rec, alt, nostr), two trust lists, and in comp.lang.lisp a long thread
//! with nested replies, quotes, code and a changed subject. Posts are dated
//! over the last few weeks.
//!
//! The people are named for computing pioneers, as a tribute, with a few
//! made-up regulars beside them. Every post is made up: none of these
//! people wrote them.
//!
//! It only publishes to a relay on this machine (localhost, 127.0.0.1 or
//! [::1]), and refuses any other. The people's keys are the same on every
//! run, so the trust commands it prints keep working.
//!
//! Usage: cargo run -p kremvax-client --example sample-showcase [RELAY]
//! (default ws://127.0.0.1:7777, as started by the local-relay example)

use kremvax_client::kremvax_core::{GroupName, reply, thread};
use nostr_sdk::prelude::*;

const USAGE: &str = "\
usage: sample-showcase [RELAY]

Fills a relay on this machine with made-up posts: about twenty groups, with
a long thread in comp.lang.lisp. It prints the keys of two people to trust.
The people are named for computing pioneers, as a tribute; none of them
wrote these posts.

RELAY defaults to ws://127.0.0.1:7777 and must be on this machine.";

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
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

/// A key made from `name`, the same every run. FNV-1a, four times over,
/// gives the 32 bytes: not a secret, just a fixed key for a sample person.
fn fixed_keys(name: &str) -> Keys {
    let mut bytes = [0u8; 32];
    for (i, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for b in format!("kremvax showcase person {i} {name}").bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        chunk.copy_from_slice(&hash.to_be_bytes());
    }
    Keys::new(SecretKey::from_slice(&bytes).expect("a valid secret key"))
}

/// Collects signed events, and builds threads and replies.
struct Board {
    events: Vec<Event>,
}

impl Board {
    fn thread(&mut self, name: &str, subject: &str, body: &str, keys: &Keys, ago: u64) -> Event {
        let event = aged(thread(&group(name), subject, body), keys, ago);
        self.events.push(event.clone());
        event
    }

    fn reply(&mut self, root: &Event, parent: &Event, body: &str, keys: &Keys, ago: u64) -> Event {
        let event = aged(reply(root, parent, body, None, None).unwrap(), keys, ago);
        self.events.push(event.clone());
        event
    }

    fn reply_as(
        &mut self,
        root: &Event,
        parent: &Event,
        subject: &str,
        body: &str,
        keys: &Keys,
        ago: u64,
    ) -> Event {
        let event = aged(
            reply(root, parent, body, Some(subject), None).unwrap(),
            keys,
            ago,
        );
        self.events.push(event.clone());
        event
    }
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
            "sample-showcase: {url} is not on this machine; it only publishes to local relays"
        );
        std::process::exit(2);
    }

    let people: Vec<(&str, &str, Keys)> = [
        // Computing pioneers.
        ("rms", "Richard Stallman"),
        ("linus", "Linus Torvalds"),
        ("knuth", "Donald Knuth"),
        ("alan", "Alan Kay"),
        ("dan", "Dan Ingalls"),
        ("adele", "Adele Goldberg"),
        ("wnj", "Bill Joy"),
        ("gjs", "Gerry Sussman"),
        ("gls", "Guy Steele"),
        ("hal", "Hal Abelson"),
        ("dmr", "Dennis Ritchie"),
        ("ken", "Ken Thompson"),
        ("bwk", "Brian Kernighan"),
        // Made-up regulars.
        ("mara", "Mara Lindqvist"),
        ("ines", "Ines Kowalczyk"),
        ("kaz", "Kaz Ito"),
        ("june", "June Adeyemi"),
        ("priya", "Priya Raman"),
        ("sam", "Sam Whitfield"),
        ("lena", "Lena Novak"),
    ]
    .into_iter()
    .map(|(name, display)| (name, display, fixed_keys(name)))
    .collect();
    let [
        rms,
        linus,
        knuth,
        alan,
        dan,
        adele,
        wnj,
        gjs,
        gls,
        hal,
        dmr,
        ken,
        bwk,
        mara,
        ines,
        kaz,
        june,
        priya,
        sam,
        lena,
    ]: [&Keys; 20] = std::array::from_fn(|i| &people[i].2);

    let mut b = Board { events: Vec::new() };
    for (name, display, keys) in &people {
        let profile = Metadata::new().name(*name).display_name(*display);
        b.events.push(aged(
            EventBuilder::new(Kind::Metadata, profile.as_json()),
            keys,
            90 * DAY,
        ));
    }
    // Trust Guy Steele and Ken Thompson, and the people on their lists are
    // trusted through them.
    b.events.push(aged(
        kremvax_client::trust::trust_list(&[gjs.public_key(), hal.public_key(), mara.public_key()]),
        gls,
        60 * DAY,
    ));
    b.events.push(aged(
        kremvax_client::trust::trust_list(&[dmr.public_key(), bwk.public_key()]),
        ken,
        60 * DAY,
    ));

    // ---- comp.lang.lisp: the showcase thread -------------------------------
    let dsl = b.thread(
        "comp.lang.lisp",
        "Macros vs. functions for DSLs",
        "I'm building a small DSL for describing build steps, and I keep going back \
         and forth. Do you reach for **macros** or plain **functions** when you build \
         a DSL in Common Lisp?\n\n\
         Right now a step looks like this:\n\n\
         ```\n\
         (defstep compile-docs (:after fetch-sources)\n  \
           (run \"make\" \"docs\")\n  \
           (copy-tree \"build/docs/\" \"public/\"))\n\
         ```\n\n\
         It works, but every new feature means touching the macro.",
        mara,
        2 * DAY + 5 * HOUR,
    );
    let d1 = b.reply(
        &dsl,
        &dsl,
        "> Do you reach for **macros** or plain **functions**\n\n\
         Functions first, always. A macro only earns its keep when you need to control \
         *evaluation order* or introduce new bindings. Your `defstep` could be a function \
         that takes a closure:\n\n\
         ```\n\
         (register-step 'compile-docs\n  \
           :after '(fetch-sources)\n  \
           :action (lambda () (run \"make\" \"docs\")))\n\
         ```\n\n\
         Then put a one-line macro on top for the syntax, if you still want it.",
        gls,
        2 * DAY + 3 * HOUR,
    );
    let d11 = b.reply(
        &dsl,
        &d1,
        "That's the part I kept missing: a thin macro over a functional core. Then I can \
         test `register-step` without expanding anything.",
        mara,
        2 * DAY + HOUR,
    );
    let d111 = b.reply(
        &dsl,
        &d11,
        "Exactly. And when you do test the macro, `macroexpand-1` is your friend:\n\n\
         ```\n\
         (macroexpand-1 '(defstep x () (run \"true\")))\n\
         ```\n\n\
         If the expansion is more than a few lines, move code into the function.",
        gjs,
        DAY + 20 * HOUR,
    );
    let _d1111 = b.reply(
        &dsl,
        &d111,
        "> If the expansion is more than a few lines, move code into the function.\n\n\
         This rule has saved me more debugging hours than any other. Long expansions \
         make the error messages unreadable, too.",
        kaz,
        DAY + 9 * HOUR,
    );
    let d12 = b.reply(
        &dsl,
        &d1,
        "Counterpoint: with a lambda in every step, the *declarative* part gets lost. \
         Half the value of a DSL is that it reads like a description, not like code.",
        alan,
        DAY + 22 * HOUR,
    );
    let _d121 = b.reply(
        &dsl,
        &d12,
        "Fair, but the macro can keep that look while the work happens in functions. \
         You get both.",
        gls,
        DAY + 18 * HOUR,
    );
    let d2 = b.reply(
        &dsl,
        &dsl,
        "Have you read how ASDF does `defsystem`? It's a good example of a macro that \
         mostly builds data and hands it to generic functions.",
        hal,
        DAY + 15 * HOUR,
    );
    let _d21 = b.reply(
        &dsl,
        &d2,
        "I hadn't thought of reading ASDF's source. That's a great model, thanks.",
        mara,
        DAY + 2 * HOUR,
    );
    let d3 = b.reply_as(
        &dsl,
        &dsl,
        "Reader macros (was: Macros vs. functions for DSLs)",
        "Reader macros are a different story. I'd avoid them in a DSL unless you ship \
         your own readtable with *named-readtables*; otherwise you'll fight every other \
         library you load.",
        priya,
        20 * HOUR,
    );
    let _d31 = b.reply(
        &dsl,
        &d3,
        "+1. We tried a `#[...]` syntax at work and took it out a week later.",
        ines,
        6 * HOUR,
    );

    // ---- comp.lang.lisp: more threads --------------------------------------
    let cl = b.thread(
        "comp.lang.lisp",
        "Which Common Lisp for a new project?",
        "SBCL, CCL or ECL? It's a long-running server, nothing embedded.",
        june,
        9 * DAY,
    );
    let cl1 = b.reply(
        &cl,
        &cl,
        "SBCL, unless you need to embed it.",
        ines,
        8 * DAY,
    );
    b.reply(
        &cl,
        &cl1,
        "Seconded. The compiler notes alone are worth it.",
        sam,
        7 * DAY,
    );
    b.reply(
        &cl,
        &cl,
        "CCL still starts faster here, for what it's worth.",
        lena,
        6 * DAY,
    );
    let loop_ = b.thread(
        "comp.lang.lisp",
        "LOOP or ITERATE?",
        "Is ITERATE worth the dependency, or should I just learn LOOP properly?",
        lena,
        5 * DAY,
    );
    b.reply(
        &loop_,
        &loop_,
        "Learn LOOP properly. You'll read it in every codebase.",
        june,
        5 * DAY - 3 * HOUR,
    );
    b.reply(
        &loop_,
        &loop_,
        "ITERATE, and never look back.",
        kaz,
        4 * DAY,
    );
    let cond = b.thread(
        "comp.lang.lisp",
        "Explaining the condition system to a Java programmer",
        "How do you explain restarts to someone who only knows try/catch?",
        gls,
        3 * DAY,
    );
    b.reply(
        &cond,
        &cond,
        "The handler runs *before* the stack unwinds. Start there.",
        kaz,
        2 * DAY + 20 * HOUR,
    );
    let nostr = b.thread(
        "comp.lang.lisp",
        "Writing a Nostr client in Common Lisp",
        "Anyone tried? Schnorr signatures are the only part I'd rather not write myself.",
        sam,
        30 * HOUR,
    );
    b.reply(
        &nostr,
        &nostr,
        "There's a secp256k1 binding through CFFI that works well.",
        lena,
        26 * HOUR,
    );
    let slime = b.thread(
        "comp.lang.lisp",
        "SLIME or Sly in 2026?",
        "I've used SLIME for years. What would I gain from switching?",
        ines,
        11 * DAY,
    );
    b.reply(
        &slime,
        &slime,
        "Stickers. Once you use them, printf debugging feels primitive.",
        june,
        10 * DAY,
    );
    b.thread(
        "comp.lang.lisp",
        "Lisp in Small Pieces: still worth reading?",
        "A student asked me today. What would you tell them?",
        hal,
        18 * DAY,
    );
    let clos = b.thread(
        "comp.lang.lisp",
        "CLOS :around methods surprised me",
        "I forgot `call-next-method` and spent an afternoon wondering why nothing ran.",
        kaz,
        14 * HOUR,
    );
    b.reply(&clos, &clos, "A rite of passage.", ines, 9 * HOUR);
    b.thread(
        "comp.lang.lisp",
        "Tail calls in SBCL: when can I count on them?",
        "A student's program ran out of stack. Which settings make tail calls reliable?",
        gjs,
        23 * DAY,
    );

    // ---- the rest of comp ----------------------------------------------------
    let callcc = b.thread(
        "comp.lang.scheme",
        "call/cc for generators",
        "Is there a clearer way to write generators than with raw call/cc?",
        lena,
        4 * DAY,
    );
    b.reply(
        &callcc,
        &callcc,
        "Delimited continuations, if your Scheme has them.",
        gjs,
        3 * DAY,
    );
    let sicp = b.thread(
        "comp.lang.scheme",
        "Teaching with SICP today",
        "Still the best first book? Or something gentler?",
        june,
        16 * DAY,
    );
    b.reply(
        &sicp,
        &sicp,
        "Still my answer. Do the exercises.",
        hal,
        15 * DAY,
    );
    let st = b.thread(
        "comp.lang.smalltalk",
        "Where to start with Smalltalk in 2026?",
        "I've read about it for years and never tried it. Where do I begin?",
        priya,
        6 * DAY,
    );
    let st1 = b.reply(&st, &st, "Play first. Read later.", alan, 5 * DAY);
    b.reply(
        &st,
        &st1,
        "And when you read, read the system itself, in the class browser.",
        adele,
        5 * DAY - 4 * HOUR,
    );
    b.reply(
        &st,
        &st,
        "Change the system while it's running. That's the whole point.",
        dan,
        4 * DAY,
    );
    let awk = b.thread(
        "comp.lang.awk",
        "awk one-liners you use every day",
        "Mine adds up a column:\n\n```\nawk '{ s += $1 } END { print s }'\n```",
        bwk,
        7 * DAY,
    );
    b.reply(
        &awk,
        &awk,
        "`awk -F, '{ print $2 }'`, many times a day.",
        kaz,
        6 * DAY,
    );
    let rust = b.thread(
        "comp.lang.rust",
        "A tree of posts without Rc<RefCell<..>>",
        "I'm storing a discussion thread as a tree. Arena with indices, or something else?",
        priya,
        2 * DAY,
    );
    b.reply(
        &rust,
        &rust,
        "Arena with indices. Parent ids in a map work too.",
        ines,
        DAY + 4 * HOUR,
    );
    b.reply(
        &rust,
        &rust,
        "Sort by parent, then build children lists in one pass.",
        kaz,
        15 * HOUR,
    );
    b.thread(
        "comp.lang.forth",
        "Forth on a microcontroller, in 2 KB",
        "How small has anyone gone with a usable interactive Forth?",
        lena,
        7 * DAY,
    );
    let plan9 = b.thread(
        "comp.os.plan9",
        "9front on a ThinkPad X230",
        "Wi-Fi works after the latest release. Suspend still doesn't.",
        kaz,
        6 * DAY,
    );
    b.reply(
        &plan9,
        &plan9,
        "Which firmware did you need for the card?",
        sam,
        5 * DAY,
    );
    let editors = b.thread(
        "comp.os.plan9",
        "acme or sam?",
        "I keep going back and forth. Which one do you live in?",
        june,
        12 * DAY,
    );
    b.reply(&editors, &editors, "ed.", ken, 11 * DAY);
    let wl = b.thread(
        "comp.os.linux.misc",
        "Old X11 programs under Wayland",
        "Which ones still give you trouble under XWayland?",
        sam,
        3 * DAY,
    );
    b.reply(
        &wl,
        &wl,
        "Anything that grabs the pointer. Games, mostly.",
        priya,
        2 * DAY,
    );
    let old = b.thread(
        "comp.os.linux.misc",
        "The oldest machine you still run Linux on?",
        "And what does it do all day?",
        linus,
        4 * DAY,
    );
    b.reply(
        &old,
        &old,
        "A 2009 netbook. It runs my backups.",
        sam,
        3 * DAY,
    );
    let vi = b.thread(
        "comp.editors",
        "vi at fifty",
        "vi turned fifty this year. What do you still use every day?",
        priya,
        9 * DAY,
    );
    b.reply(&vi, &vi, "Counts, and the dot command.", wnj, 8 * DAY);
    let emacs = b.thread(
        "comp.emacs",
        "Reading threaded discussions in Emacs",
        "Gnus spoiled me. Nothing else shows a thread tree as well.",
        mara,
        5 * DAY,
    );
    b.reply(
        &emacs,
        &emacs,
        "Gnus comes with Emacs. Try `M-x gnus` if you haven't lately.",
        rms,
        4 * DAY,
    );
    let lit = b.thread(
        "comp.programming.literate",
        "Literate programming: anyone still doing it?",
        "Or did comments and READMEs win?",
        lena,
        8 * DAY,
    );
    b.reply(
        &lit,
        &lit,
        "Every program I write. I wouldn't do it any other way.",
        knuth,
        7 * DAY,
    );

    // ---- sci, rec, alt, nostr ---------------------------------------------------
    let primes = b.thread(
        "sci.math",
        "Favourite proof that there are infinitely many primes",
        "Euclid's is the classic. Which one do you like best?",
        ines,
        10 * DAY,
    );
    b.reply(
        &primes,
        &primes,
        "Fürstenberg's topological one, for the surprise.",
        kaz,
        9 * DAY,
    );
    b.thread(
        "sci.space.history",
        "Apollo guidance computer: core rope memory",
        "Woven by hand. Still amazes me.",
        lena,
        13 * DAY,
    );
    b.thread(
        "rec.arts.sf.written",
        "Hard SF for a long winter",
        "Recommendations? I've read the obvious ones.",
        priya,
        6 * DAY,
    );
    let bach = b.thread(
        "rec.music.bach",
        "Goldberg Variations: which recording?",
        "Gould 1955 or 1981? Or something else entirely?",
        june,
        25 * DAY,
    );
    b.reply(
        &bach,
        &bach,
        "1981. Slower, and better for it.",
        mara,
        24 * DAY,
    );
    b.thread(
        "rec.games.chess",
        "Correspondence chess over Nostr?",
        "Signed moves, no server. Has anyone built it?",
        sam,
        4 * DAY,
    );
    let hoax = b.thread(
        "alt.folklore.computers",
        "Who remembers the kremvax April Fool's post?",
        "1984: a message \"from Moscow\" that fooled half the net. How did the joke \
         spread so far before anyone checked?",
        kaz,
        DAY + 6 * HOUR,
    );
    b.reply(
        &hoax,
        &hoax,
        "Nobody checked headers back then. Nobody could.",
        june,
        DAY,
    );
    b.reply(
        &hoax,
        &hoax,
        "And now every post is signed. Times change.",
        sam,
        10 * HOUR,
    );
    let unix = b.thread(
        "alt.folklore.computers",
        "Your first Unix machine?",
        "Mine was a Sun 3/50 in a university lab.",
        mara,
        3 * DAY,
    );
    let unix1 = b.reply(&unix, &unix, "A PDP-7.", ken, 2 * DAY);
    b.reply(&unix, &unix1, "Same one.", dmr, 2 * DAY - HOUR);
    let about = b.thread(
        "nostr.apps.kremvax",
        "About nostr.apps.kremvax",
        "Talk about Kremvax here: bugs, ideas, the spec.",
        mara,
        20 * DAY,
    );
    b.reply(
        &about,
        &about,
        "Reading modes are in. Try *collapse*.",
        ines,
        3 * HOUR,
    );
    b.thread(
        "nostr.relays",
        "Which relays keep kind 1111 longest?",
        "Retention varies a lot. Has anyone measured?",
        sam,
        15 * DAY,
    );

    let client = Client::default();
    client.add_relay(url.clone()).await?;
    client.connect().await;
    let mut sent = 0;
    for event in &b.events {
        match client.send_event(event).to([url.clone()]).await {
            Ok(output) if !output.success.is_empty() => sent += 1,
            Ok(output) => eprintln!("not accepted: {:?}", output.failed),
            Err(e) => eprintln!("could not send: {e}"),
        }
    }
    client.shutdown().await;
    println!("Sent {sent} of {} sample events to {url}.", b.events.len());
    println!("To see trust marks, trust Guy Steele and Ken Thompson:");
    for keys in [gls, ken] {
        println!("  kremvax trust {}", keys.public_key().to_bech32()?);
    }
    Ok(())
}
