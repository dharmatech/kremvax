//! Mentions (issue #7): a `nostr:npub1…` or `nostr:nprofile1…` link in a
//! post names a person. Reading them, through rust-nostr's in-process
//! relay.

mod common;

use common::*;
use kremvax_client::compose::DraftError;
use kremvax_client::{Draft, Error, Kremvax, Paths, ProfileUpdate};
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

/// The `p` tags of `event`, in order.
fn tagged(event: &Event) -> Vec<PublicKey> {
    event.tags.public_keys().collect()
}

fn link(k: &Kremvax) -> String {
    format!("nostr:{}", k.public_key().to_bech32().unwrap())
}

fn draft(body: &str) -> Draft {
    Draft {
        group: Some(lisp().to_string()),
        subject: Some("Mentions".into()),
        body: body.to_string(),
    }
}

/// `@word`s name the people you trust, a pasted key names anyone, and
/// everyone named outside quotes is tagged. Code and quotes stay as
/// written, and a word that names nobody you trust stays text.
#[tokio::test]
async fn writing_turns_names_and_keys_into_tagged_mentions() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let urls = std::slice::from_ref(&url);
    let you = person(&dir, "you", urls).await;
    let nooga = named(&dir, "nooga", "nooga", urls).await;
    let gavr = named(&dir, "gavr", "gavr", urls).await;
    let copy = named(&dir, "copy", "nooga", urls).await;
    let stranger = Keys::generate().public_key();
    you.trust(nooga.public_key()).await.unwrap();
    you.trust(gavr.public_key()).await.unwrap();
    sync(&you).await;

    let body = format!(
        "Hi @Nooga and @gavr. @nobody? Ask {}, and @nobody again.\n\n\
         `@nooga` in code.\n\n> @gavr wrote {}",
        stranger.to_bech32().unwrap(),
        link(&copy)
    );
    let posted = you.post_draft(&draft(&body), None).await.unwrap();
    assert_eq!(
        posted.event.content,
        format!(
            "Hi {} and {}. @nobody? Ask nostr:{}, and @nobody again.\n\n\
             `@nooga` in code.\n\n> @gavr wrote {}",
            link(&nooga),
            link(&gavr),
            stranger.to_bech32().unwrap(),
            link(&copy)
        )
    );
    assert_eq!(
        tagged(&posted.event),
        vec![nooga.public_key(), gavr.public_key(), stranger]
    );
    let names: Vec<&str> = posted.mentioned.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names[..2], ["nooga", "gavr"]);
    assert!(posted.mentioned[0].trusted);
    assert!(
        !posted.mentioned[2].is_named(),
        "the stranger has no profile"
    );
    assert_eq!(posted.unmatched, ["nobody"]);

    // The thread shows them by name.
    let view = you.thread(&posted.event.id).await.unwrap();
    assert_eq!(view.posts[0].mentions.len(), 4, "quoted links show too");
}

/// Two people you trust by the same name, equally near: posting stops
/// and names both. Someone trusted directly wins over someone trusted
/// through others.
#[tokio::test]
async fn a_name_two_people_go_by_stops_the_post_unless_one_is_nearer() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let urls = std::slice::from_ref(&url);
    let you = person(&dir, "you", urls).await;
    let nooga = named(&dir, "nooga", "nooga", urls).await;
    let gavr = named(&dir, "gavr", "gavr", urls).await;
    let copy = named(&dir, "copy", "nooga", urls).await;

    // gavr trusts the copy, so you trust it through gavr.
    gavr.trust(copy.public_key()).await.unwrap();
    sync(&gavr).await;
    you.trust(nooga.public_key()).await.unwrap();
    you.trust(gavr.public_key()).await.unwrap();
    sync(&you).await;
    let seen = you.author(&copy.public_key()).await.unwrap();
    assert_eq!(seen.name, "nooga");
    assert!(seen.trusted && !seen.via.is_empty(), "trusted through gavr");
    let posted = you.post_draft(&draft("Hi @nooga"), None).await.unwrap();
    assert_eq!(tagged(&posted.event), vec![nooga.public_key()]);

    // Trusted directly too, the copy is as near as nooga.
    you.trust(copy.public_key()).await.unwrap();
    let before = you.outbox().unwrap().len();
    let err = you.post_draft(&draft("Hi @nooga"), None).await.unwrap_err();
    match err {
        Error::Draft(DraftError::AmbiguousMention { word, people }) => {
            assert_eq!(word, "nooga");
            assert_eq!(people.len(), 2, "{people:?}");
        }
        e => panic!("not an ambiguous mention: {e}"),
    }
    assert_eq!(you.outbox().unwrap().len(), before, "nothing was posted");
}

/// In a reply, mentioning the author of the post it answers doesn't tag
/// them twice: the reply tags them already.
#[tokio::test]
async fn a_reply_tags_each_person_once() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let urls = std::slice::from_ref(&url);
    let you = person(&dir, "you", urls).await;
    let nooga = person(&dir, "nooga", urls).await;
    sync(&nooga).await;
    you.trust(nooga.public_key()).await.unwrap();
    let t = nooga.post_thread(&lisp(), "Hello", "Hi all").await.unwrap();
    sync(&nooga).await;
    sync(&you).await;

    let reply = Draft {
        group: None,
        subject: None,
        body: "Thanks, @nooga!".into(),
    };
    let posted = you.post_draft(&reply, Some(&t.id)).await.unwrap();
    assert_eq!(posted.event.content, format!("Thanks, {}!", link(&nooga)));
    assert_eq!(tagged(&posted.event), vec![nooga.public_key()]);
    assert_eq!(posted.mentioned[0].pubkey, nooga.public_key());
}

/// A mention reaches the person it names, in a group they don't follow,
/// and is listed among their replies as only a mention. A reply that
/// quotes it tells them nothing new.
#[tokio::test]
async fn a_mention_reaches_whom_it_names_and_a_quote_of_it_does_not() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let urls = std::slice::from_ref(&url);
    let you = person(&dir, "you", urls).await;
    let carol = person(&dir, "carol", urls).await;
    let nooga = named(&dir, "nooga", "nooga", urls).await;
    you.trust(nooga.public_key()).await.unwrap();
    sync(&you).await;

    // In comp.lang.lisp, which nooga doesn't follow.
    let t = you
        .post_draft(&draft("What do you think, @nooga?"), None)
        .await
        .unwrap()
        .event;
    sync(&you).await;
    let report = sync(&nooga).await;
    assert_eq!(report.mentions, vec![t.id]);
    assert!(report.replies.is_empty());
    let found = nooga.replies_to_you().await.unwrap();
    assert_eq!(found.replies.len(), 1);
    let r = &found.replies[0];
    assert_eq!((r.id, r.thread, r.parent), (t.id, t.id, t.id));
    assert!(r.mentions_you && r.only_mentions() && r.unread);
    assert_eq!(r.group, lisp());

    // carol quotes it. nooga now follows the group, so the quote is
    // stored, but it is someone else's words.
    sync(&carol).await;
    carol
        .post_reply(&t.id, None, &format!("> {}\n\nMe too.", t.content))
        .await
        .unwrap();
    sync(&carol).await;
    nooga.subscribe(&lisp()).unwrap();
    let report = sync(&nooga).await;
    assert!(report.mentions.is_empty() && report.replies.is_empty());
    assert_eq!(nooga.replies_to_you().await.unwrap().replies.len(), 1);
}

/// Whom an `@word` can be completed to: everyone you trust who has a
/// name, people trusted directly before people trusted through others.
/// Not you, not someone you don't trust, and not someone trusted whose
/// profile hasn't been fetched.
#[tokio::test]
async fn the_people_you_trust_can_be_mentioned_by_name_nearest_first() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let urls = std::slice::from_ref(&url);
    let you = person(&dir, "you", urls).await;
    let kay = named(&dir, "kay", "Alan Kay", urls).await;
    let steele = named(&dir, "steele", "Guy Steele", urls).await;
    let sussman = named(&dir, "sussman", "Gerry Sussman", urls).await;
    let joy = named(&dir, "joy", "Bill Joy", urls).await;
    steele.trust(sussman.public_key()).await.unwrap();
    steele.trust(joy.public_key()).await.unwrap();
    sync(&steele).await;
    assert!(you.mentionable().await.unwrap().is_empty());

    you.trust(steele.public_key()).await.unwrap();
    you.trust(kay.public_key()).await.unwrap();
    you.trust(Keys::generate().public_key()).await.unwrap();
    you.distrust(joy.public_key()).await.unwrap();
    sync(&you).await;

    let people = you.mentionable().await.unwrap();
    let mut names: Vec<&str> = people.iter().map(|p| p.author.name.as_str()).collect();
    assert_eq!(names.pop(), Some("Gerry Sussman"), "through Guy Steele");
    names.sort();
    assert_eq!(names, ["Alan Kay", "Guy Steele"]);
    let sussman = people.last().unwrap();
    assert_eq!(sussman.author.trust_path().as_deref(), Some("Guy Steele"));
    assert!(sussman.matches("suss") && sussman.matches("GE"));
}

/// What to write for each of them: `@name` where that means them and
/// nobody else, and otherwise their link. Writing it mentions them.
#[tokio::test]
async fn what_to_write_mentions_the_person_it_is_for() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let urls = std::slice::from_ref(&url);
    let you = person(&dir, "you", urls).await;
    let kay = Kremvax::init(Paths::in_dir(dir.path().join("kay")), urls)
        .await
        .unwrap();
    kay.set_profile(&ProfileUpdate {
        name: Some("alankay".into()),
        display_name: Some("Alan Kay".into()),
        ..ProfileUpdate::default()
    })
    .await
    .unwrap();
    let knuth = named(&dir, "knuth", "Don Knuth", urls).await;
    let nooga = named(&dir, "nooga", "nooga", urls).await;
    // Another nooga, trusted through Kay, and two people called joy, both
    // trusted directly.
    let farther = named(&dir, "farther", "Nooga", urls).await;
    let joy = named(&dir, "joy", "joy", urls).await;
    let joy2 = named(&dir, "joy2", "JOY", urls).await;
    kay.trust(farther.public_key()).await.unwrap();
    sync(&kay).await;
    for k in [&kay, &knuth, &nooga, &joy, &joy2] {
        you.trust(k.public_key()).await.unwrap();
    }
    sync(&you).await;

    let people = you.mentionable().await.unwrap();
    assert_eq!(people.len(), 6);
    let write = |k: &Kremvax| {
        let person = people.iter().find(|p| p.author.pubkey == k.public_key());
        person.unwrap().write.clone()
    };
    let link = |k: &Kremvax| format!("nostr:{}", k.npub());
    assert_eq!(write(&kay), "@alankay", "the name that is one word");
    assert_eq!(write(&knuth), link(&knuth), "a name with a space");
    assert_eq!(write(&nooga), "@nooga", "the nearest");
    assert_eq!(write(&farther), link(&farther));
    assert_eq!(write(&joy), link(&joy), "two at the same distance");
    assert_eq!(write(&joy2), link(&joy2));
    let first = people
        .iter()
        .find(|p| p.author.pubkey == kay.public_key())
        .unwrap();
    assert_eq!(first.names(), ["Alan Kay", "alankay"]);
    assert_eq!(
        people[5].author.pubkey,
        farther.public_key(),
        "nearest first"
    );

    for person in &people {
        let text = format!("{}, what do you think?", person.write);
        let posted = you.post_draft(&draft(&text), None).await.unwrap();
        let told: Vec<PublicKey> = posted.mentioned.iter().map(|a| a.pubkey).collect();
        assert_eq!(told, [person.author.pubkey], "{text}");
        assert!(posted.unmatched.is_empty());
    }
}
