//! Links from one post to another (spec section 4.4): writing and reading
//! them, and downloading a post that isn't in the local store, through
//! rust-nostr's in-process relay.

mod common;

use common::*;
use kremvax_client::{Downloaded, Draft, Error, Fetched, GroupName, Kremvax, Mute, Paths, text};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

fn draft(body: &str) -> Draft {
    Draft {
        group: Some(lisp().to_string()),
        subject: Some("Links".into()),
        body: body.to_string(),
    }
}

/// The `q` tags of `event`.
fn cited(event: &Event) -> Vec<Vec<String>> {
    event
        .tags
        .iter()
        .map(|t| t.as_slice().to_vec())
        .filter(|t| t[0] == "q")
        .collect()
}

async fn download(k: &Kremvax, id: &EventId) -> Downloaded {
    k.download_with(id, &opts()).await.unwrap()
}

/// Someone who follows no group, so has nothing but what they download.
async fn newcomer(dir: &TempDir, relays: &[RelayUrl]) -> Kremvax {
    Kremvax::init(Paths::in_dir(dir.path().join("newcomer")), relays)
        .await
        .unwrap()
}

/// Links outside quotes and code are cited, once each, with the post's
/// real author; a bare one becomes a link; nobody is told.
#[tokio::test]
async fn writing_cites_the_posts_linked_to() {
    let relay = MockRelay::run().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let urls = [relay.url().await];
    let you = person(&dir, "you", &urls).await;
    let kay = person(&dir, "kay", &urls).await;
    let post = async |body: &str| kay.post_thread(&lisp(), "T", body).await.unwrap().id;
    let (a, b, c) = (post("a").await, post("b").await, post("c").await);
    sync(&kay).await;
    sync(&you).await;

    let liar = Keys::generate().public_key();
    let unknown = EventId::from_byte_array([7; 32]);
    let (la, lb) = (text::post_url(&a, &liar), b.to_bech32().unwrap());
    let lc = text::post_url(&c, &kay.public_key());
    let lu = format!("nostr:{}", unknown.to_bech32().unwrap());
    let body = format!("See {la} and {lb}, {la} again, {lu}.\n\n`{lc}`\n\n> {lc}");
    let posted = you.post_draft(&draft(&body), None).await.unwrap();

    let written = format!("See {la} and nostr:{lb}, {la} again, {lu}.\n\n`{lc}`\n\n> {lc}");
    assert_eq!(posted.event.content, written);
    let author = kay.public_key().to_hex();
    assert_eq!(
        cited(&posted.event),
        [
            vec!["q".into(), a.to_hex(), String::new(), author.clone()],
            vec!["q".into(), b.to_hex(), String::new(), author.clone()],
            vec!["q".into(), unknown.to_hex()],
        ]
    );
    assert_eq!(posted.event.tags.public_keys().count(), 0, "nobody is told");

    // In a reply too, beside the tags for its thread and parent.
    let reply = you.post_reply(&a, None, &lc).await.unwrap();
    assert_eq!(
        cited(&reply),
        [vec!["q".into(), c.to_hex(), String::new(), author]]
    );
    let view = you.thread(&a).await.unwrap();
    assert_eq!(view.posts[1].id, reply.id);
    assert_eq!(view.posts[1].parent, Some(a));
}

/// What a link shows comes from the reader's own store, and follows what
/// happens to the post.
#[tokio::test]
async fn a_link_shows_the_post_as_the_reader_has_it() {
    let relay = MockRelay::run().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let urls = [relay.url().await];
    let you = person(&dir, "you", &urls).await;
    let kay = person(&dir, "kay", &urls).await;
    let root = kay.post_thread(&lisp(), "Macros", "One").await.unwrap();
    let quoting = "you wrote:\n> old\n\nMacros *are* functions.";
    let reply = kay.post_reply(&root.id, None, quoting).await.unwrap();
    let renamed = kay
        .post_reply(&reply.id, Some("Readers"), "Three")
        .await
        .unwrap();
    let nowhere = EventId::from_byte_array([9; 32]);
    let link = |id: &EventId| text::post_url(id, &kay.public_key());
    let body = format!(
        "{} {} {}\n\n> {}",
        link(&reply.id),
        link(&renamed.id),
        link(&nowhere),
        link(&root.id)
    );
    let t = kay.post_thread(&lisp(), "Links", &body).await.unwrap();
    sync(&kay).await;
    sync(&you).await;

    let view = you.thread(&t.id).await.unwrap();
    let post = &view.posts[0];
    let ids: Vec<EventId> = post.links.iter().map(|l| l.id).collect();
    assert_eq!(ids, [reply.id, renamed.id, nowhere, root.id]);
    assert_eq!(&body[post.links[0].range.clone()], link(&reply.id));
    let to = post.linked(&reply.id).unwrap();
    assert_eq!((to.thread, &to.group), (root.id, &lisp()));
    assert_eq!(
        (to.subject.as_str(), to.author.name.as_str()),
        ("Macros", "kay")
    );
    assert_eq!(to.excerpt, "Macros are functions.");
    assert!(!to.deleted && !to.muted);
    assert_eq!(post.linked(&renamed.id).unwrap().subject, "Readers");
    assert!(post.linked(&nowhere).is_none());

    kay.delete(&reply.id).await.unwrap();
    sync(&kay).await;
    sync(&you).await;
    you.mute(Mute::Author(kay.public_key())).await.unwrap();
    let to = you.linked_post(&reply.id).await.unwrap().unwrap();
    assert!(to.deleted && to.muted);
    assert_eq!(to.excerpt, "");
    assert_eq!(to.subject, "Macros");
}

/// A download brings the post linked to with the whole of its thread, and
/// the names of those in it, from whichever relay has them. The group is
/// not subscribed to.
#[tokio::test]
async fn downloading_brings_the_whole_thread() {
    let (near, far) = (
        MockRelay::run().await.unwrap(),
        MockRelay::run().await.unwrap(),
    );
    let (near, far) = (near.url().await, far.url().await);
    let dir = tempfile::tempdir().unwrap();
    let kay = person(&dir, "kay", std::slice::from_ref(&far)).await;
    let root = kay.post_thread(&lisp(), "Macros", "One").await.unwrap();
    let two = kay.post_reply(&root.id, None, "Two").await.unwrap();
    let three = kay.post_reply(&two.id, None, "Three").await.unwrap();
    let gone = kay.post_reply(&three.id, None, "Four").await.unwrap();
    sync(&kay).await;
    // Only one of the relays has the thread, and only the other has heard
    // that a post in it was deleted.
    let request = kay.delete(&gone.id).await.unwrap();
    publish(&near, &[request]).await;

    let you = newcomer(&dir, &[near, far]).await;
    assert!(you.linked_post(&two.id).await.unwrap().is_none());
    let got = download(&you, &two.id).await;
    assert_eq!(got.fetched, Fetched::Post { thread: root.id });
    assert_eq!(got.unanswered().count(), 0);
    assert_eq!(
        you.linked_post(&two.id).await.unwrap().unwrap().subject,
        "Macros"
    );
    let view = you.thread(&two.id).await.unwrap();
    assert_eq!(
        shape(&view.posts),
        [
            "kay: One",
            "└─ kay: Two",
            "   └─ kay: Three",
            "      └─ kay: (deleted)"
        ]
    );
    assert!(you.subscriptions().unwrap().is_empty());

    // Again brings nothing new, and does no harm.
    let again = download(&you, &two.id).await;
    assert_eq!(again.fetched, Fetched::Post { thread: root.id });
    assert_eq!(again.relays.iter().map(|r| r.new).sum::<usize>(), 0);
}

/// What can't be had is told apart: nobody has it, it isn't a post, its
/// thread is missing, or a relay didn't answer.
#[tokio::test]
async fn a_download_says_what_was_wrong() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let you = newcomer(&dir, std::slice::from_ref(&url)).await;
    let keys = Keys::generate();
    let nowhere = EventId::from_byte_array([9; 32]);
    let got = download(&you, &nowhere).await;
    assert_eq!(got.fetched, Fetched::NotFound);
    assert_eq!(got.unanswered().count(), 0);

    let note = aged(EventBuilder::new(Kind::TextNote, "gm"), &keys, HOUR);
    let thread = aged(
        kremvax_client::kremvax_core::thread(&lisp(), "T", "One"),
        &keys,
        HOUR,
    );
    let reply = kremvax_client::kremvax_core::reply(&thread, &thread, "Two", None, None).unwrap();
    let reply = aged(reply, &keys, HOUR);
    publish(&url, &[note.clone(), reply.clone()]).await;
    assert_eq!(download(&you, &note.id).await.fetched, Fetched::NotAPost);
    assert!(you.linked_post(&note.id).await.unwrap().is_none());
    assert_eq!(
        download(&you, &reply.id).await.fetched,
        Fetched::ThreadMissing
    );
    assert!(you.linked_post(&reply.id).await.unwrap().is_none());

    // The thread turns up later.
    publish(&url, std::slice::from_ref(&thread)).await;
    let got = download(&you, &reply.id).await;
    assert_eq!(got.fetched, Fetched::Post { thread: thread.id });

    let dead = RelayUrl::parse("ws://127.0.0.1:9").unwrap();
    you.add_relay(&dead).unwrap();
    let got = download(&you, &nowhere).await;
    assert_eq!(got.fetched, Fetched::NotFound);
    assert_eq!(got.unanswered().collect::<Vec<_>>(), [&dead]);
}

/// A post in a group of another client, which a scan leaves out, is
/// brought when a link leads there.
#[tokio::test]
async fn a_post_in_a_one_word_group_can_be_downloaded() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dir = tempfile::tempdir().unwrap();
    let you = newcomer(&dir, std::slice::from_ref(&url)).await;
    let group = GroupName::parse("asknostr").unwrap();
    let thread = kremvax_client::kremvax_core::thread(&group, "Which relay?", "One");
    let thread = aged(thread, &Keys::generate(), HOUR);
    publish(&url, std::slice::from_ref(&thread)).await;
    assert!(matches!(
        you.thread(&thread.id).await,
        Err(Error::NotFound(_))
    ));
    let got = download(&you, &thread.id).await;
    assert_eq!(got.fetched, Fetched::Post { thread: thread.id });
    assert_eq!(
        you.thread(&thread.id).await.unwrap().subject,
        "Which relay?"
    );
}
