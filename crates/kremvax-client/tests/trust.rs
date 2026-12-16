//! Trust, one hop (Phase 3 design, section 8, step 2), through
//! rust-nostr's in-process relay: an impersonator copies a real person's
//! name and profile, and two people swap npubs and trust each other.

mod common;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::trust::{TRUST_LIST_ID, is_trust_list, trust_list_filter, trusted_in};
use kremvax_client::view::short_id;
use kremvax_client::{Error, Mute};
use nostr_sdk::prelude::*;

/// A profile event with exactly this `content`, as a copy would have.
fn profile_json(json: &str, keys: &Keys, ago: u64) -> Event {
    aged(EventBuilder::new(Kind::Metadata, json), keys, ago)
}

#[tokio::test]
async fn only_the_real_person_has_the_mark() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let (alice, bob, fake) = (Keys::generate(), Keys::generate(), Keys::generate());

    let alice_profile = Metadata::new()
        .name("alice")
        .display_name("Alice Liddell")
        .about("Lisp since 1985.")
        .as_json();
    let t1 = aged(
        thread(&lisp(), "Macros", "Macros or functions?"),
        &alice,
        DAY,
    );
    let r1 = aged(
        reply(&t1, &t1, "Functions first.", None, None).unwrap(),
        &bob,
        HOUR,
    );
    publish(
        &url,
        &[
            profile_json(&alice_profile, &alice, 5 * DAY),
            profile_json(&Metadata::new().name("bob").as_json(), &bob, 5 * DAY),
            t1.clone(),
            r1.clone(),
        ],
    )
    .await;

    let reader = person(&dir, "reader", std::slice::from_ref(&url)).await;
    sync(&reader).await;

    // Alice can be named by her name or display name, in any case, with
    // or without an @.
    for name in ["alice", "Alice Liddell", "ALICE", "@alice", " alice "] {
        assert_eq!(
            reader.resolve_author(name).await.unwrap(),
            alice.public_key(),
            "{name:?}"
        );
    }
    assert!(reader.trust(alice.public_key()).await.unwrap());
    assert!(!reader.trust(alice.public_key()).await.unwrap());
    let threads = reader.threads(&lisp()).await.unwrap();
    assert!(threads[0].author.trusted);
    let view = reader.thread(&t1.id).await.unwrap();
    let trusted: Vec<bool> = view.posts.iter().map(|p| p.author.trusted).collect();
    assert_eq!(trusted, [true, false]);

    // The impersonator copies Alice's profile word for word, and posts as
    // her in her own thread and in a new one.
    let fake_npub = fake.public_key().to_bech32().unwrap();
    let f1 = aged(
        reply(
            &t1,
            &r1,
            &format!("It's me, Alice. I lost my old key: please trust {fake_npub}."),
            None,
            None,
        )
        .unwrap(),
        &fake,
        600,
    );
    let f2 = aged(
        thread(&lisp(), "My new key", "Alice here, with a new key."),
        &fake,
        300,
    );
    publish(
        &url,
        &[
            profile_json(&alice_profile, &fake, 900),
            f1.clone(),
            f2.clone(),
        ],
    )
    .await;
    sync(&reader).await;

    // Same name, same profile; only the real Alice is marked.
    let view = reader.thread(&t1.id).await.unwrap();
    assert_eq!(
        shape(&view.posts),
        [
            "Alice Liddell: Macros or functions?".to_string(),
            "└─ bob: Functions first.".to_string(),
            format!(
                "   └─ Alice Liddell: It's me, Alice. I lost my old key: please trust {fake_npub}."
            ),
        ]
    );
    let marks: Vec<(EventId, bool)> = view
        .posts
        .iter()
        .map(|p| (p.id, p.author.trusted))
        .collect();
    assert_eq!(marks, [(t1.id, true), (r1.id, false), (f1.id, false)]);
    // The copy goes by the name of someone trusted, so it is flagged; the
    // real Alice and Bob are not.
    let flags: Vec<bool> = view
        .posts
        .iter()
        .map(|p| p.author.shares_trusted_name)
        .collect();
    assert_eq!(flags, [false, false, true]);
    let threads = reader.threads(&lisp()).await.unwrap();
    let marks: Vec<(EventId, &str, bool)> = threads
        .iter()
        .map(|t| (t.id, t.author.name.as_str(), t.author.trusted))
        .collect();
    assert_eq!(
        marks,
        [
            (f2.id, "Alice Liddell", false),
            (t1.id, "Alice Liddell", true)
        ]
    );
    assert!(threads[0].author.shares_trusted_name);
    assert!(!threads[1].author.shares_trusted_name);

    // Her name now names two people, so it is refused with both keys.
    match reader.resolve_author("alice").await {
        Err(Error::SeveralPeople(name, npubs)) => {
            assert_eq!(name, "alice");
            assert_eq!(npubs.len(), 2);
            assert!(npubs.contains(&fake_npub));
            assert!(npubs.contains(&alice.public_key().to_bech32().unwrap()));
        }
        other => panic!("expected two people, got {other:?}"),
    }
    // A post still names its own author.
    assert_eq!(
        reader.resolve_author(&short_id(&f2.id)).await.unwrap(),
        fake.public_key()
    );

    let trusted = reader.trusted().await.unwrap();
    assert_eq!(trusted.len(), 1);
    assert_eq!(trusted[0].author.pubkey, alice.public_key());
    assert_eq!(trusted[0].author.name, "Alice Liddell");
    assert!(trusted[0].author.trusted);

    // The trust list went out with the sync, as a follow set naming Alice.
    assert!(reader.outbox().unwrap().is_empty());
    let lists = fetch(&url, trust_list_filter(&[reader.public_key()])).await;
    assert_eq!(lists.len(), 1);
    assert!(is_trust_list(&lists[0]));
    assert_eq!(trusted_in(&lists[0]), [alice.public_key()]);

    // Trusting the copy would mean trusting a second Alice Liddell: the
    // namesake to warn about is the real one. Bob shares no name.
    let namesakes = reader.namesakes(&fake.public_key()).await.unwrap();
    assert_eq!(namesakes.len(), 1);
    assert_eq!(namesakes[0].pubkey, alice.public_key());
    assert!(namesakes[0].trusted);
    assert!(
        reader
            .namesakes(&alice.public_key())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        reader
            .namesakes(&bob.public_key())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(reader.trust(fake.public_key()).await.unwrap());
    let namesakes = reader.namesakes(&alice.public_key()).await.unwrap();
    assert_eq!(namesakes[0].pubkey, fake.public_key());
    // Once trusted, the copy is marked like Alice, and no longer flagged.
    let copy = reader.author(&fake.public_key()).await.unwrap();
    assert!(copy.trusted && !copy.shares_trusted_name);
    assert!(reader.untrust(fake.public_key()).await.unwrap());
}

#[tokio::test]
async fn two_homes_swap_npubs_and_trust_each_other() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let alice = person(&dir, "alice", std::slice::from_ref(&url)).await;
    let bob = person(&dir, "bob", std::slice::from_ref(&url)).await;
    // Each sends their profile; neither has posted in a group.
    sync(&alice).await;
    sync(&bob).await;

    // They swap npubs elsewhere and paste them in.
    let bob_key = alice.resolve_author(&bob.npub()).await.unwrap();
    assert!(alice.trust(bob_key).await.unwrap());
    let alice_key = bob.resolve_author(&alice.npub()).await.unwrap();
    assert!(bob.trust(alice_key).await.unwrap());

    // Before a sync, Alice knows Bob only by his key.
    let before = alice.trusted().await.unwrap();
    assert!(before[0].author.name.starts_with("npub1"));
    let queued = alice.outbox().unwrap();
    assert_eq!(queued.len(), 1);
    assert!(is_trust_list(&queued[0].event));
    assert_eq!(
        kremvax_client::view::describe_event(&queued[0].event),
        "trust list, 1 person"
    );

    sync(&alice).await;
    sync(&bob).await;
    sync(&alice).await;

    // Trusting someone fetches their profile, though they posted nothing.
    assert_eq!(alice.trusted().await.unwrap()[0].author.name, "bob");
    assert_eq!(bob.trusted().await.unwrap()[0].author.name, "alice");

    // Both lists are on the relay, each naming the other, and neither of
    // them published a kind 3 follow list.
    let both = [alice.public_key(), bob.public_key()];
    let lists = fetch(&url, trust_list_filter(&both)).await;
    assert_eq!(lists.len(), 2);
    for list in &lists {
        assert_eq!(list.kind, Kind::FollowSet);
        assert_eq!(list.tags.identifier().as_deref(), Some(TRUST_LIST_ID));
        let other = if list.pubkey == alice.public_key() {
            bob.public_key()
        } else {
            alice.public_key()
        };
        assert_eq!(trusted_in(list), [other]);
    }
    let contacts = fetch(&url, Filter::new().kind(Kind::ContactList).authors(both)).await;
    assert!(contacts.is_empty());

    // Bob starts a thread; Alice sees him marked.
    bob.post_thread(&lisp(), "Hello", "Hi, Alice.")
        .await
        .unwrap();
    sync(&bob).await;
    sync(&alice).await;
    let threads = alice.threads(&lisp()).await.unwrap();
    assert_eq!(threads.len(), 1);
    assert!(threads[0].author.trusted);
    assert_eq!(threads[0].author.name, "bob");

    // Changes between syncs leave one list waiting, the newest, dated
    // after the one before it even within a second.
    let published = alice.trust_list_event().await.unwrap().unwrap();
    assert!(alice.untrust(bob_key).await.unwrap());
    assert!(!alice.untrust(bob_key).await.unwrap());
    assert!(alice.trust(bob_key).await.unwrap());
    assert!(alice.untrust(bob_key).await.unwrap());
    let queued = alice.outbox().unwrap();
    assert_eq!(queued.len(), 1);
    let newest = &queued[0].event;
    assert!(trusted_in(newest).is_empty());
    assert!(newest.created_at > published.created_at);
    assert_eq!(
        alice.trust_list_event().await.unwrap().as_ref(),
        Some(newest)
    );

    // The relay keeps only the newest list: an empty one.
    sync(&alice).await;
    let lists = fetch(&url, trust_list_filter(&[alice.public_key()])).await;
    assert_eq!(lists.len(), 1);
    assert!(trusted_in(&lists[0]).is_empty());
    assert!(alice.trusted().await.unwrap().is_empty());
    assert!(!alice.threads(&lisp()).await.unwrap()[0].author.trusted);
}

#[tokio::test]
async fn trust_is_only_for_other_people_and_marks_without_hiding() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let other = Keys::generate();
    let t = aged(thread(&lisp(), "Hello", "Hi."), &other, HOUR);
    publish(&url, std::slice::from_ref(&t)).await;
    let me = person(&dir, "me", std::slice::from_ref(&url)).await;
    sync(&me).await;

    assert!(matches!(
        me.trust(me.public_key()).await,
        Err(Error::TrustSelf)
    ));
    assert!(matches!(
        me.resolve_author("nobody").await,
        Err(Error::NotAPerson(_))
    ));
    // Untrusting someone not trusted publishes nothing.
    assert!(!me.untrust(other.public_key()).await.unwrap());
    assert!(me.outbox().unwrap().is_empty());
    assert!(me.trust_list_event().await.unwrap().is_none());

    // Trust marks; it doesn't undo a mute, which still hides.
    me.mute(Mute::Author(other.public_key())).await.unwrap();
    assert!(me.trust(other.public_key()).await.unwrap());
    let view = me.thread(&t.id).await.unwrap();
    assert!(view.posts[0].author.trusted && view.posts[0].muted);
    let threads = me.threads(&lisp()).await.unwrap();
    assert!(threads[0].muted.is_some() && threads[0].author.trusted);
}
