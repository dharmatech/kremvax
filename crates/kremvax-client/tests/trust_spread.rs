//! Trust that spreads (Phase 3 design, section 8, step 3), through
//! rust-nostr's in-process relay: a chain of people each trusting the
//! next, a friend who vouches for a troll, and copies of people trusted
//! through others.

mod common;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::trust::{trust_list, trust_list_filter, trusted_in};
use kremvax_client::{Author, Error, Kremvax, Mute, Paths};
use nostr_sdk::prelude::*;

/// A profile with this name, dated `ago` seconds back.
fn profile(name: &str, keys: &Keys, ago: u64) -> Event {
    aged(
        EventBuilder::new(Kind::Metadata, Metadata::new().name(name).as_json()),
        keys,
        ago,
    )
}

/// `keys`'s trust list, naming `people`.
fn list(keys: &Keys, people: &[&Keys]) -> Event {
    let people: Vec<PublicKey> = people.iter().map(|k| k.public_key()).collect();
    aged(trust_list(&people), keys, HOUR)
}

/// How each person shows to `reader`: their name, then ✓ and the path for
/// trust, ✗ for "don't trust", ! for a copied name.
async fn marks(reader: &Kremvax, people: &[&Keys]) -> Vec<String> {
    let mut out = Vec::new();
    for keys in people {
        out.push(mark(&reader.author(&keys.public_key()).await.unwrap()));
    }
    out
}

fn mark(a: &Author) -> String {
    let mut s = a.name.clone();
    match a.trust_path() {
        Some(path) => s.push_str(&format!(" ✓ via {path}")),
        None if a.trusted => s.push_str(" ✓"),
        None => {}
    }
    if a.distrusted {
        s.push_str(" ✗");
    }
    if a.shares_trusted_name {
        s.push_str(" !");
    }
    s
}

#[tokio::test]
async fn trust_spreads_along_a_chain_as_far_as_the_depth() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c, d]: [Keys; 4] = std::array::from_fn(|_| Keys::generate());
    let t = aged(thread(&lisp(), "Who do you trust?", "Avery here."), &a, DAY);
    let mut events = vec![
        profile("avery", &a, 5 * DAY),
        profile("blake", &b, 5 * DAY),
        profile("casey", &c, 5 * DAY),
        profile("drew", &d, 5 * DAY),
        list(&a, &[&b]),
        list(&b, &[&c]),
        list(&c, &[&d]),
        t.clone(),
    ];
    for (i, keys) in [&b, &c, &d].into_iter().enumerate() {
        let r = reply(&t, &t, &format!("Reply {i}."), None, None).unwrap();
        events.push(aged(r, keys, HOUR - i as u64));
    }
    publish(&url, &events).await;

    let paths = Paths::in_dir(dir.path().join("reader"));
    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    assert_eq!(reader.trust_depth(), 2);
    // Avery's npub, swapped elsewhere.
    assert!(reader.trust(a.public_key()).await.unwrap());
    let chain = [&a, &b, &c, &d];

    // Before a sync, Avery's list isn't here: only Avery is trusted, and
    // only by key.
    let mut before = Vec::new();
    for keys in chain {
        before.push(reader.author(&keys.public_key()).await.unwrap().trusted);
    }
    assert_eq!(before, [true, false, false, false]);
    sync(&reader).await;

    // Depth 2, the default: Avery, and Blake through Avery.
    assert_eq!(
        marks(&reader, &chain).await,
        ["avery ✓", "blake ✓ via avery", "casey", "drew"]
    );
    let view = reader.thread(&t.id).await.unwrap();
    let shown: Vec<String> = view.posts.iter().map(|p| mark(&p.author)).collect();
    assert_eq!(shown, ["avery ✓", "blake ✓ via avery", "casey", "drew"]);
    let others = reader.trusted_through_others().await.unwrap();
    assert_eq!(others.len(), 1);
    assert_eq!(others[0].pubkey, b.public_key());
    assert_eq!(others[0].via[0].pubkey, a.public_key());
    // Only the people the user trusts are on their own list.
    let trusted = reader.trusted().await.unwrap();
    assert_eq!(trusted.len(), 1);
    assert!(trusted[0].author.trusted_directly());

    // Depth 3 needs Blake's list, which the last sync didn't fetch.
    reader.set_trust_depth(3).unwrap();
    assert_eq!(
        marks(&reader, &chain).await,
        ["avery ✓", "blake ✓ via avery", "casey", "drew"]
    );
    sync(&reader).await;
    // Casey is three hops away; Drew, at four, is past the cap.
    assert_eq!(
        marks(&reader, &chain).await,
        [
            "avery ✓",
            "blake ✓ via avery",
            "casey ✓ via avery → blake",
            "drew"
        ]
    );
    let threads = reader.threads(&lisp()).await.unwrap();
    assert!(threads[0].author.trusted_directly());

    // Back to depth 1: only Avery, at once and offline.
    reader.set_trust_depth(1).unwrap();
    assert_eq!(
        marks(&reader, &chain).await,
        ["avery ✓", "blake", "casey", "drew"]
    );
    assert!(reader.trusted_through_others().await.unwrap().is_empty());

    // The depth is kept in the config, and goes from 1 to 3.
    for wrong in [0, 4] {
        assert!(matches!(
            reader.set_trust_depth(wrong),
            Err(Error::TrustDepth(n)) if n == wrong
        ));
    }
    reader.set_trust_depth(3).unwrap();
    drop(reader);
    let reopened = Kremvax::open(paths).await.unwrap();
    assert_eq!(reopened.trust_depth(), 3);
    assert_eq!(
        marks(&reopened, &chain).await[2],
        "casey ✓ via avery → blake"
    );

    // Untrusting Avery takes the whole chain with them.
    assert!(reopened.untrust(a.public_key()).await.unwrap());
    assert_eq!(
        marks(&reopened, &chain).await,
        ["avery", "blake", "casey", "drew"]
    );
}

#[tokio::test]
async fn not_trusting_a_troll_undoes_a_friends_vouch() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let [friend, good, troll, sock1, sock2]: [Keys; 5] = std::array::from_fn(|_| Keys::generate());
    let t = aged(
        thread(&lisp(), "Meet my friends", "Say hello."),
        &friend,
        DAY,
    );
    let mut events = vec![
        profile("frankie", &friend, 5 * DAY),
        profile("gale", &good, 5 * DAY),
        profile("rex", &troll, 5 * DAY),
        profile("sock one", &sock1, 5 * DAY),
        profile("sock two", &sock2, 5 * DAY),
        list(&friend, &[&good, &troll]),
        list(&troll, &[&sock1, &sock2]),
        t.clone(),
    ];
    for (i, keys) in [&good, &troll, &sock1, &sock2].into_iter().enumerate() {
        let r = reply(&t, &t, &format!("Reply {i}."), None, None).unwrap();
        events.push(aged(r, keys, HOUR - i as u64));
    }
    publish(&url, &events).await;

    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    reader.set_trust_depth(3).unwrap();
    assert!(reader.trust(friend.public_key()).await.unwrap());
    sync(&reader).await;
    sync(&reader).await;
    let everyone = [&friend, &good, &troll, &sock1, &sock2];
    assert_eq!(
        marks(&reader, &everyone).await,
        [
            "frankie ✓",
            "gale ✓ via frankie",
            "rex ✓ via frankie",
            "sock one ✓ via frankie → rex",
            "sock two ✓ via frankie → rex",
        ]
    );
    let published = reader.trust_list_event().await.unwrap().unwrap();

    // Not trusting Rex undoes Frankie's vouch, and Rex's own list stops
    // counting. Gale, also vouched for by Frankie, keeps the mark.
    assert!(reader.distrust(troll.public_key()).await.unwrap());
    assert!(!reader.distrust(troll.public_key()).await.unwrap());
    assert_eq!(
        marks(&reader, &everyone).await,
        [
            "frankie ✓",
            "gale ✓ via frankie",
            "rex ✗",
            "sock one",
            "sock two"
        ]
    );
    let view = reader.thread(&t.id).await.unwrap();
    let shown: Vec<String> = view.posts.iter().map(|p| mark(&p.author)).collect();
    assert_eq!(
        shown,
        [
            "frankie ✓",
            "gale ✓ via frankie",
            "rex ✗",
            "sock one",
            "sock two"
        ]
    );
    let distrusted = reader.distrusted().await.unwrap();
    assert_eq!(distrusted.len(), 1);
    assert_eq!(distrusted[0].author.name, "rex");

    // It is private: nothing was queued, and the relay has only the
    // reader's profile and the list naming Frankie.
    assert!(reader.outbox().unwrap().is_empty());
    sync(&reader).await;
    let theirs = fetch(&url, Filter::new().author(reader.public_key())).await;
    assert_eq!(theirs.len(), 2);
    let lists: Vec<&Event> = theirs
        .iter()
        .filter(|e| e.kind == Kind::FollowSet)
        .collect();
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].id, published.id);
    assert_eq!(trusted_in(lists[0]), [friend.public_key()]);

    // Undo it, and Rex and Rex's list count again.
    assert!(reader.undistrust(troll.public_key()).await.unwrap());
    assert!(!reader.undistrust(troll.public_key()).await.unwrap());
    assert_eq!(
        marks(&reader, &everyone).await[2..],
        [
            "rex ✓ via frankie",
            "sock one ✓ via frankie → rex",
            "sock two ✓ via frankie → rex",
        ]
    );

    // Muting Rex stops the list too, though Rex keeps the mark.
    reader.mute(Mute::Author(troll.public_key())).await.unwrap();
    assert_eq!(
        marks(&reader, &everyone).await[2..],
        ["rex ✓ via frankie", "sock one", "sock two"]
    );
    reader
        .unmute(Mute::Author(troll.public_key()))
        .await
        .unwrap();

    // Not trusting someone the reader trusts takes them off the public
    // list; trusting them again lifts it.
    assert!(reader.distrust(friend.public_key()).await.unwrap());
    assert_eq!(
        marks(&reader, &everyone).await,
        ["frankie ✗", "gale", "rex", "sock one", "sock two"]
    );
    let queued = reader.outbox().unwrap();
    assert_eq!(queued.len(), 1);
    assert!(trusted_in(&queued[0].event).is_empty());
    assert!(reader.trusted().await.unwrap().is_empty());
    assert!(reader.trust(friend.public_key()).await.unwrap());
    assert!(reader.distrusted().await.unwrap().is_empty());
    assert_eq!(marks(&reader, &everyone).await[0], "frankie ✓");
    sync(&reader).await;
    let lists = fetch(&url, trust_list_filter(&[reader.public_key()])).await;
    assert_eq!(trusted_in(&lists[0]), [friend.public_key()]);

    assert!(matches!(
        reader.distrust(reader.public_key()).await,
        Err(Error::DistrustSelf)
    ));
}

#[tokio::test]
async fn copies_of_people_trusted_through_others_are_flagged() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let [alice, bob, carol, fake_carol, fake_alice, john1, john2]: [Keys; 7] =
        std::array::from_fn(|_| Keys::generate());
    publish(
        &url,
        &[
            profile("alice", &alice, 5 * DAY),
            profile("bob", &bob, 5 * DAY),
            profile("carol", &carol, 5 * DAY),
            profile("john", &john1, 5 * DAY),
            profile("john", &john2, 5 * DAY),
            // Copies, made later. The copy of Carol posts, so the reader
            // fetches that profile.
            profile("carol", &fake_carol, DAY),
            aged(thread(&lisp(), "Hello", "Carol here."), &fake_carol, HOUR),
            profile("alice", &fake_alice, DAY),
            // Alice vouches for Carol and a John; Bob carelessly vouches
            // for the copy of Alice, and for another John.
            list(&alice, &[&carol, &john1]),
            list(&bob, &[&fake_alice, &john2]),
        ],
    )
    .await;
    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    assert!(reader.trust(alice.public_key()).await.unwrap());
    assert!(reader.trust(bob.public_key()).await.unwrap());
    sync(&reader).await;

    // A copy of someone trusted through Alice is flagged, as copies of
    // people trusted directly are. The copy of Alice is trusted through
    // Bob, but the reader trusts the real Alice more closely, so it is
    // flagged as well. Two Johns as close as each other are not.
    assert_eq!(
        marks(
            &reader,
            &[&alice, &carol, &fake_carol, &fake_alice, &john1, &john2]
        )
        .await,
        [
            "alice ✓",
            "carol ✓ via alice",
            "carol !",
            "alice ✓ via bob !",
            "john ✓ via alice",
            "john ✓ via bob",
        ]
    );

    // Trusting the copy of Carol warns about the Carol trusted through
    // Alice.
    let namesakes = reader.namesakes(&fake_carol.public_key()).await.unwrap();
    assert_eq!(namesakes.len(), 1);
    assert_eq!(namesakes[0].pubkey, carol.public_key());
    assert_eq!(namesakes[0].trust_path().as_deref(), Some("alice"));
    let namesakes = reader.namesakes(&alice.public_key()).await.unwrap();
    assert_eq!(namesakes.len(), 1);
    assert_eq!(namesakes[0].pubkey, fake_alice.public_key());
}
