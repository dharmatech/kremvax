//! Using a key from another Nostr client, through rust-nostr's in-process
//! relay: the key's profile and trust list are on relays already, and
//! Kremvax must not replace them before it has fetched them.

mod common;

use common::*;
use kremvax_client::trust::{TRUST_LIST_ID, trust_list, trust_list_filter, trusted_in};
use kremvax_client::{Error, Kremvax, Paths, ProfileUpdate, lookup_profile};
use nostr_sdk::prelude::*;

fn nsec(keys: &Keys) -> String {
    let Ok(nsec) = keys.secret_key().to_bech32();
    nsec
}

fn profile_event(profile: &Metadata) -> EventBuilder {
    EventBuilder::new(Kind::Metadata, profile.as_json())
}

fn name_only(name: &str) -> ProfileUpdate {
    ProfileUpdate {
        name: Some(name.to_string()),
        ..ProfileUpdate::default()
    }
}

#[tokio::test]
async fn an_imported_key_keeps_its_profile_and_trust_list() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let (alice, bob, carol, dave) = (
        Keys::generate(),
        Keys::generate(),
        Keys::generate(),
        Keys::generate(),
    );

    // Alice's profile, made in another client, with fields Kremvax
    // doesn't edit, and the trust list she made with Kremvax elsewhere.
    let profile = Metadata::new()
        .name("alice")
        .display_name("Alice Liddell")
        .about("Lisp since 1985.")
        .picture(Url::parse("https://example.com/alice.png").unwrap())
        .nip05("alice@example.com")
        .lud16("alice@wallet.example.com");
    let list = aged(
        trust_list(&[carol.public_key(), bob.public_key()]),
        &alice,
        2 * DAY,
    );
    publish(
        &url,
        &[
            aged(profile_event(&profile), &alice, 5 * DAY),
            aged(profile_event(&Metadata::new().name("bob")), &bob, 5 * DAY),
            aged(
                profile_event(&Metadata::new().name("carol")),
                &carol,
                5 * DAY,
            ),
            list.clone(),
        ],
    )
    .await;

    // Before importing, the key can be checked against the relays.
    let urls = std::slice::from_ref(&url);
    let found = lookup_profile(urls, alice.public_key(), opts().timeout)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.name.as_deref(), Some("alice"));
    // A relay that can't be reached doesn't stop the others.
    let closed = RelayUrl::parse("ws://127.0.0.1:1").unwrap();
    let mixed = [closed, url.clone()];
    let found = lookup_profile(&mixed, alice.public_key(), opts().timeout)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.nip05, profile.nip05);
    let nobody = lookup_profile(urls, dave.public_key(), opts().timeout)
        .await
        .unwrap();
    assert!(nobody.is_none());

    let k = Kremvax::import(Paths::in_dir(dir.path().join("alice")), &nsec(&alice), urls)
        .await
        .unwrap();
    assert_eq!(k.public_key(), alice.public_key());

    // Until a sync, her profile and trust list can't change, but she
    // can read and post.
    assert!(!k.own_events_fetched().unwrap());
    assert!(matches!(
        k.set_profile(&name_only("al")).await,
        Err(Error::OwnEventsNotFetched)
    ));
    assert!(matches!(
        k.trust(dave.public_key()).await,
        Err(Error::OwnEventsNotFetched)
    ));
    assert!(matches!(
        k.untrust(bob.public_key()).await,
        Err(Error::OwnEventsNotFetched)
    ));
    assert!(k.outbox().unwrap().is_empty());
    k.subscribe(&lisp()).unwrap();
    k.post_thread(&lisp(), "Hello", "Back again.")
        .await
        .unwrap();
    assert_eq!(k.outbox().unwrap().len(), 1);

    sync(&k).await;

    // The sync fetched both and took on the trust list, in its order.
    assert!(k.own_events_fetched().unwrap());
    assert!(k.outbox().unwrap().is_empty());
    let trusted = k.trusted().await.unwrap();
    let names: Vec<&str> = trusted.iter().map(|t| t.author.name.as_str()).collect();
    // Most recent first, so the list's order reversed.
    assert_eq!(names, ["bob", "carol"]);
    assert!(trusted.iter().all(|t| t.trusted_at == list.created_at));

    // Changing the profile keeps every field it doesn't touch.
    let event = k
        .set_profile(&ProfileUpdate {
            about: Some("Lisp since 1984.".into()),
            ..ProfileUpdate::default()
        })
        .await
        .unwrap();
    let changed = Metadata::from_json(&event.content).unwrap();
    assert_eq!(changed.about.as_deref(), Some("Lisp since 1984."));
    assert_eq!(changed.name, profile.name);
    assert_eq!(changed.display_name, profile.display_name);
    assert_eq!(changed.picture, profile.picture);
    assert_eq!(changed.nip05, profile.nip05);
    assert_eq!(changed.lud16, profile.lud16);

    // Trusting someone adds them to the list she had.
    assert!(k.trust(dave.public_key()).await.unwrap());
    sync(&k).await;
    let lists = fetch(&url, trust_list_filter(&[alice.public_key()])).await;
    let newest = lists.iter().max_by_key(|e| e.created_at).unwrap();
    assert_eq!(newest.tags.identifier().as_deref(), Some(TRUST_LIST_ID));
    assert_eq!(
        trusted_in(newest),
        [carol.public_key(), bob.public_key(), dave.public_key()]
    );
    let profiles = fetch(
        &url,
        Filter::new()
            .kind(Kind::Metadata)
            .author(alice.public_key()),
    )
    .await;
    let newest = profiles.iter().max_by_key(|e| e.created_at).unwrap();
    let on_relay = Metadata::from_json(&newest.content).unwrap();
    assert_eq!(on_relay.nip05, profile.nip05);
    assert_eq!(on_relay.about.as_deref(), Some("Lisp since 1984."));
}

#[tokio::test]
async fn an_import_stays_held_back_until_a_relay_answers() {
    let dir = tempfile::tempdir().unwrap();
    let alice = Keys::generate();
    // Nothing listens on port 1.
    let closed = RelayUrl::parse("ws://127.0.0.1:1").unwrap();
    let k = Kremvax::import(
        Paths::in_dir(dir.path().join("alice")),
        &alice.secret_key().to_secret_hex(),
        std::slice::from_ref(&closed),
    )
    .await
    .unwrap();
    let report = sync(&k).await;
    assert!(!report.relays[0].connected);
    assert!(!k.own_events_fetched().unwrap());
    assert!(matches!(
        k.set_profile(&name_only("alice")).await,
        Err(Error::OwnEventsNotFetched)
    ));
    assert!(matches!(
        lookup_profile(
            std::slice::from_ref(&closed),
            alice.public_key(),
            opts().timeout
        )
        .await,
        Err(Error::Relay(_))
    ));

    // A relay that answers, with nothing of hers: she starts from scratch.
    let relay = MockRelay::run().await.unwrap();
    k.add_relay(&relay.url().await).unwrap();
    sync(&k).await;
    assert!(k.own_events_fetched().unwrap());
    assert!(k.trusted().await.unwrap().is_empty());
    k.set_profile(&name_only("alice")).await.unwrap();
}

#[tokio::test]
async fn an_import_never_replaces_a_key_or_writes_a_bad_one() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path().join("home"));
    let urls = [RelayUrl::parse("ws://127.0.0.1:1").unwrap()];
    let alice = Keys::generate();

    let npub = alice.public_key().to_bech32().unwrap();
    assert!(matches!(
        Kremvax::import(paths.clone(), &npub, &urls).await,
        Err(Error::PublicKeyGiven)
    ));
    assert!(matches!(
        Kremvax::import(paths.clone(), "not a key", &urls).await,
        Err(Error::NotASecretKey)
    ));
    assert!(!paths.has_identity());
    assert!(!paths.config_file.exists());

    let made = Kremvax::init(paths.clone(), &urls).await.unwrap();
    // A key made here has nothing to fetch first.
    assert!(made.own_events_fetched().unwrap());
    made.set_profile(&name_only("made here")).await.unwrap();
    let mine = made.public_key();
    drop(made);
    assert!(matches!(
        Kremvax::import(paths.clone(), &nsec(&alice), &urls).await,
        Err(Error::AlreadyInitialized(_))
    ));
    assert_eq!(Kremvax::open(paths).await.unwrap().public_key(), mine);
}
