//! Muting an author or a thread (Phase 3 design, section 8, step 1),
//! through rust-nostr's in-process relay: one spammer posts threads and
//! replies into a real discussion, and a reader mutes them.

mod common;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::view::short_id;
use kremvax_client::{Error, Mute, Muted, MutedEntry};
use nostr_sdk::prelude::*;

/// Publish `events` to `url` as their authors would.
async fn publish(url: &RelayUrl, events: &[Event]) {
    let client = Client::default();
    client.add_relay(url.clone()).await.unwrap();
    client.connect().await;
    for event in events {
        let output = client.send_event(event).to([url.clone()]).await.unwrap();
        assert!(
            !output.success.is_empty(),
            "not accepted: {:?}",
            output.failed
        );
    }
    client.shutdown().await;
}

fn profile(name: &str, keys: &Keys) -> Event {
    let metadata = Metadata::new().name(name);
    aged(
        EventBuilder::new(Kind::Metadata, metadata.as_json()),
        keys,
        5 * DAY,
    )
}

#[tokio::test]
async fn muting_a_spammer_hides_them_everywhere_but_keeps_the_tree() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let (alice, bob, spammer) = (Keys::generate(), Keys::generate(), Keys::generate());
    let r = |root: &Event, parent: &Event, body: &str, keys: &Keys, ago: u64| {
        aged(reply(root, parent, body, None, None).unwrap(), keys, ago)
    };

    let t1 = aged(
        thread(&lisp(), "Macros", "Macros or functions?"),
        &alice,
        3 * DAY,
    );
    let r1 = r(&t1, &t1, "Functions first.", &bob, 2 * DAY);
    let s1 = r(&t1, &t1, "Cheap watches at example.com", &spammer, HOUR);
    let r2 = r(&t1, &s1, "This is spam.", &bob, HOUR / 2);
    let t2 = aged(thread(&lisp(), "Quiet", "Anyone here?"), &alice, 4 * DAY);
    let s2 = r(&t2, &t2, "Cheap watches at example.com", &spammer, HOUR);
    let s3 = aged(
        thread(&lisp(), "DEALS DEALS DEALS", "example.com"),
        &spammer,
        600,
    );
    publish(
        &url,
        &[
            profile("alice", &alice),
            profile("bob", &bob),
            profile("Deals Daily", &spammer),
            t1.clone(),
            r1.clone(),
            s1.clone(),
            r2.clone(),
            t2.clone(),
            s2,
            s3.clone(),
        ],
    )
    .await;

    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    sync(&reader).await;
    let before = reader.threads(&lisp()).await.unwrap();
    assert_eq!(before.len(), 3);
    assert_eq!(before[0].id, s3.id, "the spam thread is newest");
    assert!(before.iter().all(|t| t.muted.is_none() && t.hidden == 0));

    // Mute the spammer, named by their npub.
    let npub = spammer.public_key().to_bech32().unwrap();
    let who = reader.resolve_author(&npub).await.unwrap();
    assert_eq!(who, spammer.public_key());
    assert!(reader.mute(Mute::Author(who)).await.unwrap());
    assert!(!reader.mute(Mute::Author(who)).await.unwrap());

    // Thread lists: the spam thread is marked, the others lose the
    // spammer's replies, which no longer bump them.
    let threads = reader.threads(&lisp()).await.unwrap();
    let find = |id: EventId| threads.iter().find(|t| t.id == id).unwrap();
    assert_eq!(find(s3.id).muted, Some(Muted::Author));
    let macros = find(t1.id);
    assert_eq!(macros.muted, None);
    assert_eq!((macros.replies, macros.hidden, macros.unread), (2, 1, 3));
    assert_eq!(macros.last_post_at, r2.created_at);
    let quiet = find(t2.id);
    assert_eq!((quiet.replies, quiet.hidden, quiet.unread), (0, 1, 1));
    assert_eq!(quiet.last_post_at, t2.created_at);
    let shown: Vec<EventId> = threads
        .iter()
        .filter(|t| t.muted.is_none())
        .map(|t| t.id)
        .collect();
    assert_eq!(shown, [t1.id, t2.id]);

    // Group counts leave out what is muted.
    let groups = reader.groups().await.unwrap();
    assert_eq!(
        (groups[0].threads, groups[0].posts, groups[0].unread),
        (2, 4, 4)
    );

    // The thread keeps its shape: the spam reply is a stub, with its body
    // kept for showing on request, and bob's answer to it stays.
    let view = reader.thread(&t1.id).await.unwrap();
    assert_eq!(
        shape(&view.posts),
        [
            "alice: Macros or functions?",
            "├─ bob: Functions first.",
            "└─ Deals Daily: Cheap watches at example.com",
            "   └─ bob: This is spam.",
        ]
    );
    let spam = view.posts.iter().find(|p| p.id == s1.id).unwrap();
    assert!(spam.muted && !spam.unread);
    assert!(
        view.posts
            .iter()
            .filter(|p| p.id != s1.id)
            .all(|p| !p.muted)
    );
    assert_eq!(view.unread(), 3);
    assert_eq!(view.muted, None);
    assert_eq!(
        reader.thread(&s3.id).await.unwrap().muted,
        Some(Muted::Author)
    );

    // Browse counts leave them out too.
    let browse = reader.browse(None, 30).await.unwrap();
    let node = kremvax_client::kremvax_core::hierarchy::find(&browse.groups, &lisp()).unwrap();
    let own = node.own.as_ref().unwrap();
    assert_eq!((own.threads, own.posts, own.people()), (2, 4, 2));

    // A thread can be muted by naming any post in it, here by a short id.
    let id = reader.resolve(&short_id(&r1.id)).await.unwrap();
    assert!(reader.mute(Mute::Thread(id)).await.unwrap());
    let threads = reader.threads(&lisp()).await.unwrap();
    assert_eq!(
        threads.iter().find(|t| t.id == t1.id).unwrap().muted,
        Some(Muted::Thread)
    );
    let muted = reader.muted().await.unwrap();
    assert_eq!(muted.len(), 2);
    assert!(muted.iter().any(|m| matches!(
        m,
        MutedEntry::Thread { id, subject: Some(s), group: Some(g), .. }
            if *id == t1.id && s == "Macros" && *g == lisp()
    )));
    assert!(muted.iter().any(|m| matches!(
        m,
        MutedEntry::Author { author, .. } if author.name == "Deals Daily"
    )));

    // Unmuting brings everything back.
    assert!(reader.unmute(Mute::Thread(r2.id)).await.unwrap());
    assert!(reader.unmute(Mute::Author(who)).await.unwrap());
    assert!(!reader.unmute(Mute::Author(who)).await.unwrap());
    let threads = reader.threads(&lisp()).await.unwrap();
    assert!(threads.iter().all(|t| t.muted.is_none() && t.hidden == 0));
    assert!(reader.muted().await.unwrap().is_empty());
}

#[tokio::test]
async fn naming_people_and_refusing_to_mute_yourself() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let other = Keys::generate();
    let t = aged(thread(&lisp(), "Hello", "Hi."), &other, HOUR);
    publish(&url, std::slice::from_ref(&t)).await;
    let me = person(&dir, "me", std::slice::from_ref(&url)).await;
    sync(&me).await;

    // A post names its author, by short id or full hex id; a hex key
    // that is not a stored post is a key.
    assert_eq!(
        me.resolve_author(&short_id(&t.id)).await.unwrap(),
        other.public_key()
    );
    assert_eq!(
        me.resolve_author(&t.id.to_hex()).await.unwrap(),
        other.public_key()
    );
    let stranger = Keys::generate().public_key();
    assert_eq!(
        me.resolve_author(&stranger.to_hex()).await.unwrap(),
        stranger
    );
    assert!(matches!(
        me.resolve_author("nobody").await,
        Err(Error::NotAPerson(_))
    ));

    assert!(matches!(
        me.mute(Mute::Author(me.public_key())).await,
        Err(Error::MuteSelf)
    ));
    // A muted stranger with no posts here is still listed, by short npub.
    assert!(me.mute(Mute::Author(stranger)).await.unwrap());
    match &me.muted().await.unwrap()[..] {
        [MutedEntry::Author { author, .. }] => assert!(author.name.starts_with("npub1")),
        other => panic!("unexpected {other:?}"),
    }
}
