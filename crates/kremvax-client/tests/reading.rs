//! Reading modes (Phase 3 design, section 8, step 4), through rust-nostr's
//! in-process relay: strangers flood a newcomer's question, someone the
//! reader trusts answers the newcomer, and the reading mode decides what
//! is shown.

mod common;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::trust::trust_list;
use kremvax_client::{Error, Kremvax, Mute, Paths, ReadingMode, Shown, ThreadSummary, ThreadView};
use nostr_sdk::prelude::*;

const MINUTE: u64 = 60;

/// A profile with this name, dated `ago` seconds back.
fn profile(name: &str, keys: &Keys) -> Event {
    aged(
        EventBuilder::new(Kind::Metadata, Metadata::new().name(name).as_json()),
        keys,
        5 * DAY,
    )
}

/// The lines of a thread as its reading mode shows them: a post as
/// `prefix name`, hidden posts as `prefix [name, name]`.
fn lines(view: &ThreadView) -> Vec<String> {
    view.lines()
        .iter()
        .map(|line| match &line.shown {
            Shown::Post(i) => format!("{}{}", line.prefix, view.posts[*i].author.name),
            Shown::Hidden(posts) => {
                let names: Vec<&str> = posts
                    .iter()
                    .map(|i| view.posts[*i].author.name.as_str())
                    .collect();
                format!("{}[{}]", line.prefix, names.join(", "))
            }
        })
        .collect()
}

/// The subject of each thread in a list, with `*` after those the reading
/// mode moves to the end.
fn listed(threads: &[ThreadSummary]) -> Vec<String> {
    threads
        .iter()
        .map(|t| {
            let mark = if t.unknown_starter { " *" } else { "" };
            format!("{}{mark}", t.subject)
        })
        .collect()
}

/// The cast and their posts.
struct Flood {
    frankie: Keys,
    rex: Keys,
    strangers: Vec<Keys>,
    question: Event,
    newcomer_thread: EventId,
    s4: Event,
    events: Vec<Event>,
}

/// Nova asks a question. Strangers reply to it, to each other and to
/// Frankie, whom the reader trusts. Frankie answers Nova, and Nova thanks
/// them. Frankie also answers Rex, whom Frankie vouches for and the
/// reader won't trust. Elsewhere a stranger starts a thread nobody
/// answers, another starts one Gale (vouched for by Frankie) answers, and
/// a stranger replies in Frankie's own thread.
fn flood() -> Flood {
    let [frankie, gale, rex, nova] = std::array::from_fn(|_| Keys::generate());
    let strangers: Vec<Keys> = (0..9).map(|_| Keys::generate()).collect();
    let s = &strangers;
    let r = |root: &Event, parent: &Event, keys: &Keys, ago: u64| {
        aged(reply(root, parent, "…", None, None).unwrap(), keys, ago)
    };

    let q = aged(
        thread(&lisp(), "New here", "Where do I start?"),
        &nova,
        100 * MINUTE,
    );
    let s1 = r(&q, &q, &s[1], 90 * MINUTE);
    let s2 = r(&q, &q, &s[2], 80 * MINUTE);
    let s3 = r(&q, &s2, &s[3], 70 * MINUTE);
    let answer = r(&q, &q, &frankie, 60 * MINUTE);
    let thanks = r(&q, &answer, &nova, 58 * MINUTE);
    let s5 = r(&q, &answer, &s[5], 55 * MINUTE);
    let s4 = r(&q, &q, &s[4], 50 * MINUTE);
    let troll = r(&q, &q, &rex, 45 * MINUTE);
    let to_troll = r(&q, &troll, &frankie, 40 * MINUTE);
    // The newest post in the thread, by a stranger.
    let s8 = r(&q, &q, &s[8], 10 * MINUTE);

    let spam = aged(thread(&lisp(), "FREE SATS", "!"), &s[0], 5 * MINUTE);
    let other = aged(thread(&lisp(), "Hello from s6", "Hi."), &s[6], 3 * HOUR);
    let welcome = r(&other, &other, &gale, 2 * HOUR);
    let frankies = aged(
        thread(&lisp(), "Frankie's tips", "Use M-x."),
        &frankie,
        4 * HOUR,
    );
    let s7 = r(&frankies, &frankies, &s[7], 3 * HOUR);

    let people = [
        ("frankie", &frankie),
        ("gale", &gale),
        ("rex", &rex),
        ("nova", &nova),
    ];
    let mut events: Vec<Event> = people.iter().map(|(n, k)| profile(n, k)).collect();
    events.extend(
        s.iter()
            .enumerate()
            .map(|(i, k)| profile(&format!("s{i}"), k)),
    );
    events.push(aged(
        trust_list(&[gale.public_key(), rex.public_key()]),
        &frankie,
        DAY,
    ));
    events.extend([
        q.clone(),
        s1,
        s2,
        s3,
        answer,
        thanks,
        s5,
        s4.clone(),
        troll,
        to_troll,
        s8,
        spam,
        other,
        welcome,
        frankies,
        s7,
    ]);
    Flood {
        frankie,
        rex,
        newcomer_thread: q.id,
        question: q,
        s4,
        strangers,
        events,
    }
}

#[tokio::test]
async fn reading_modes_hide_strangers_but_keep_who_trusted_people_answer() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let f = flood();
    publish(&url, &f.events).await;

    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    reader.trust(f.frankie.public_key()).await.unwrap();
    sync(&reader).await;
    reader.distrust(f.rex.public_key()).await.unwrap();

    // Show everyone, the default, hides nothing.
    assert_eq!(reader.reading_mode(), ReadingMode::Everyone);
    let threads = reader.threads(&lisp()).await.unwrap();
    assert_eq!(
        listed(&threads),
        ["FREE SATS", "New here", "Hello from s6", "Frankie's tips"]
    );
    assert!(threads.iter().all(|t| t.unknown == 0));
    let view = reader.thread(&f.newcomer_thread).await.unwrap();
    assert_eq!(view.hidden(), 0);
    assert_eq!(view.lines().len(), view.posts.len());
    let groups = reader.groups().await.unwrap();
    assert_eq!((groups[0].threads, groups[0].posts), (4, 16));
    assert_eq!((groups[0].unknown_threads, groups[0].unknown_posts), (0, 0));
    assert!(reader.browse(None, 30).await.unwrap().unknown.is_empty());

    // Collapse: the stranger's thread nobody answered moves to the end.
    // Nova stays, since Frankie answered them, and so does s6, whom Gale
    // (trusted through Frankie) welcomed. Hidden replies don't count, and
    // s8's late reply no longer moves Nova's thread up.
    reader.set_reading_mode(ReadingMode::Collapse).unwrap();
    let threads = reader.threads(&lisp()).await.unwrap();
    // (The list keeps its order; callers put those threads behind a line.)
    assert_eq!(
        listed(&threads),
        ["FREE SATS *", "New here", "Hello from s6", "Frankie's tips"]
    );
    let nova = &threads[1];
    assert_eq!((nova.replies, nova.unknown, nova.hidden), (3, 7, 0));
    // Nova's question, Frankie's two answers and Nova's thanks.
    assert_eq!(nova.unread, 4);
    assert_eq!(threads[3].unknown, 1);
    let groups = reader.groups().await.unwrap();
    assert_eq!((groups[0].threads, groups[0].posts), (3, 7));
    assert_eq!((groups[0].unknown_threads, groups[0].unknown_posts), (1, 9));
    let browse = reader.browse(None, 30).await.unwrap();
    assert_eq!(browse.mode, ReadingMode::Collapse);
    assert_eq!(browse.unknown.get(&lisp()), Some(&9));

    // In the thread, each run of strangers is one line where it was. Rex
    // is hidden although Frankie answered them: the reader chose not to
    // trust Rex.
    let view = reader.thread(&f.newcomer_thread).await.unwrap();
    assert_eq!(view.mode, ReadingMode::Collapse);
    assert_eq!(view.hidden(), 7);
    assert_eq!(
        lines(&view),
        [
            "nova",
            "├─ [s1, s2, s3]",
            "├─ frankie",
            "│  ├─ nova",
            "│  └─ [s5]",
            "├─ [s4, rex]",
            "│  └─ frankie",
            "└─ [s8]",
        ]
    );
    assert!(view.posts.iter().filter(|p| p.hidden).all(|p| !p.unread));
    // The hidden posts are still there, to show on request.
    assert!(view.posts.iter().all(|p| p.body.is_some()));

    // Trusted only: the strangers are left out, apart from Rex, whose
    // reply from Frankie holds the tree together.
    reader.set_reading_mode(ReadingMode::Trusted).unwrap();
    let view = reader.thread(&f.newcomer_thread).await.unwrap();
    assert_eq!(view.hidden(), 7);
    assert_eq!(
        lines(&view),
        [
            "nova",
            "├─ frankie",
            "│  └─ nova",
            "└─ [rex]",
            "   └─ frankie"
        ]
    );
    // A stranger's thread, when opened, shows its first post.
    let spam = &reader.threads(&lisp()).await.unwrap()[0];
    assert!(spam.unknown_starter);
    let view = reader.thread(&spam.id).await.unwrap();
    assert!(!view.posts[0].hidden);

    // The reader's own reply makes s4 known in that thread.
    reader
        .post_reply(&f.s4.id, None, "Welcome to you too.")
        .await
        .unwrap();
    let view = reader.thread(&f.newcomer_thread).await.unwrap();
    assert_eq!(view.hidden(), 6);
    assert_eq!(
        lines(&view),
        [
            "nova",
            "├─ frankie",
            "│  └─ nova",
            "├─ s4",
            "│  └─ reader",
            "└─ [rex]",
            "   └─ frankie"
        ]
    );

    // Muting a stranger makes their post a muted stub, not a hidden one.
    reader
        .mute(Mute::Author(f.strangers[1].public_key()))
        .await
        .unwrap();
    let threads = reader.threads(&lisp()).await.unwrap();
    let nova = threads
        .iter()
        .find(|t| t.id == f.question.id)
        .expect("listed");
    assert_eq!((nova.unknown, nova.hidden), (5, 1));
    let view = reader.thread(&f.newcomer_thread).await.unwrap();
    let s1 = view.posts.iter().find(|p| p.author.name == "s1").unwrap();
    assert!(s1.muted && !s1.hidden);

    // At trust depth 1, Gale isn't trusted, so s6 isn't known either: their
    // thread moves to the end too. (The reader's reply moved Nova's
    // thread up.)
    reader.set_trust_depth(1).unwrap();
    let threads = reader.threads(&lisp()).await.unwrap();
    assert_eq!(
        listed(&threads),
        [
            "New here",
            "FREE SATS *",
            "Hello from s6 *",
            "Frankie's tips"
        ]
    );

    // The mode is kept in the config.
    let reopened = Kremvax::open(Paths::in_dir(dir.path().join("reader")))
        .await
        .unwrap();
    assert_eq!(reopened.reading_mode(), ReadingMode::Trusted);
    assert!(matches!(
        "strangers".parse::<ReadingMode>(),
        Err(Error::ReadingMode(_))
    ));
}

#[tokio::test]
async fn the_mode_changes_nothing_for_people_the_reader_knows() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let bob = person(&dir, "bob", std::slice::from_ref(&url)).await;
    alice.trust(bob.public_key()).await.unwrap();
    alice.set_reading_mode(ReadingMode::Trusted).unwrap();

    // Alice's own thread, and Bob's reply, are shown in any mode; so is a
    // reply to Bob from a stranger Alice answers.
    let t = alice.post_thread(&lisp(), "Hi", "Anyone?").await.unwrap();
    sync(&alice).await;
    sync(&bob).await;
    let b = bob.post_reply(&t.id, None, "Me.").await.unwrap();
    sync(&bob).await;
    let carol = person(&dir, "carol", std::slice::from_ref(&url)).await;
    sync(&carol).await;
    let c = carol.post_reply(&b.id, None, "Me too.").await.unwrap();
    sync(&carol).await;
    sync(&alice).await;

    let view = alice.thread(&t.id).await.unwrap();
    assert_eq!(lines(&view), ["alice", "└─ bob"]);
    assert_eq!(view.hidden(), 1);
    alice
        .post_reply(&c.id, None, "Hello, Carol.")
        .await
        .unwrap();
    let view = alice.thread(&t.id).await.unwrap();
    assert_eq!(
        lines(&view),
        ["alice", "└─ bob", "   └─ carol", "      └─ alice"]
    );
    let threads = alice.threads(&lisp()).await.unwrap();
    assert_eq!((threads[0].replies, threads[0].unknown), (3, 0));
}
