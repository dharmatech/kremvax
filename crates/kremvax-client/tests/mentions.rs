//! Mentions (issue #7): a `nostr:npub1…` or `nostr:nprofile1…` link in a
//! post names a person. Reading them, through rust-nostr's in-process
//! relay.

mod common;

use common::*;
use kremvax_client::{Kremvax, Paths, ProfileUpdate};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

/// A new identity in `folder` whose profile, named `name`, is on the
/// relays. It subscribes to nothing.
async fn named(dir: &TempDir, folder: &str, name: &str, relays: &[RelayUrl]) -> Kremvax {
    let k = Kremvax::init(Paths::in_dir(dir.path().join(folder)), relays)
        .await
        .unwrap();
    k.set_profile(&ProfileUpdate {
        name: Some(name.to_string()),
        ..ProfileUpdate::default()
    })
    .await
    .unwrap();
    sync(&k).await;
    k
}

/// Someone you trust and someone who copied their name are mentioned in
/// a thread. Sync fetches the copy's profile though the copy wrote
/// nothing and isn't trusted, and the thread names both, marked as
/// authors are. A link in code is not a mention.
#[tokio::test]
async fn mentions_are_named_and_marked_as_authors_are() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let urls = std::slice::from_ref(&url);
    let you = person(&dir, "you", urls).await;
    let carol = person(&dir, "carol", urls).await;
    let nooga = named(&dir, "nooga", "nooga", urls).await;
    let copy = named(&dir, "copy", "nooga", urls).await;
    you.trust(nooga.public_key()).await.unwrap();

    let real = format!("nostr:{}", nooga.public_key().to_bech32().unwrap());
    let fake = format!(
        "nostr:{}",
        Nip19Profile::new(copy.public_key(), [url.clone()])
            .to_bech32()
            .unwrap()
    );
    let body = format!("Ask {real} about it, not {fake}.\n\n`{real}` is code.");
    let t = carol
        .post_thread(&lisp(), "Who knows?", &body)
        .await
        .unwrap();
    sync(&carol).await;
    sync(&you).await;

    let view = you.thread(&t.id).await.unwrap();
    let post = &view.posts[0];
    let body = post.body.as_deref().unwrap();
    assert_eq!(post.mentions.len(), 2, "{:?}", post.mentions);

    let (first, second) = (&post.mentions[0], &post.mentions[1]);
    assert_eq!(&body[first.range.clone()], real);
    assert_eq!(first.person.pubkey, nooga.public_key());
    assert_eq!(first.person.name, "nooga");
    assert!(first.person.trusted);
    assert!(!first.person.shares_trusted_name);

    assert_eq!(&body[second.range.clone()], fake);
    assert_eq!(second.person.pubkey, copy.public_key());
    assert_eq!(second.person.name, "nooga", "its profile was fetched");
    assert!(!second.person.trusted);
    assert!(second.person.shares_trusted_name);
}
