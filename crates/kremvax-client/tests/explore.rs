//! Scanning and browsing groups (spec section 3.3) through rust-nostr's
//! in-process relay.

mod common;

use std::time::Duration;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::{
    Activity, BrowseList, GroupName, GroupNode, Kremvax, Paths, ScanOptions, ScanReport,
};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

fn name(s: &str) -> GroupName {
    GroupName::parse(s).unwrap()
}

fn scan_opts() -> ScanOptions {
    ScanOptions {
        timeout: opts().timeout,
        ..ScanOptions::default()
    }
}

/// A new identity with no subscriptions.
async fn reader(dir: &TempDir, who: &str, relays: &[RelayUrl]) -> Kremvax {
    Kremvax::init(Paths::in_dir(dir.path().join(who)), relays)
        .await
        .unwrap()
}

async fn scan(k: &Kremvax, prefix: Option<&str>) -> ScanReport {
    let prefix = prefix.map(name);
    let report = k.scan_with(prefix.as_ref(), &scan_opts()).await.unwrap();
    for r in &report.relays {
        assert!(r.problems.is_empty(), "{}: {:?}", r.url, r.problems);
    }
    report
}

/// A thread as Amethyst writes one in a hashtag group: the group as root
/// scope, no subject, and a `t` tag for each hashtag in its text.
fn foreign_thread(group: &str, hashtags: &[&str], keys: &Keys, secs_ago: u64) -> Event {
    let id = format!("#{group}");
    let mut tags = vec![
        Tag::parse(["I", &id]).unwrap(),
        Tag::parse(["K", "#"]).unwrap(),
        Tag::parse(["i", &id]).unwrap(),
        Tag::parse(["k", "#"]).unwrap(),
        Tag::parse(["client", "Amethyst"]).unwrap(),
    ];
    tags.extend(hashtags.iter().map(|h| Tag::parse(["t", h]).unwrap()));
    aged(
        EventBuilder::new(Kind::Comment, format!("hello {group}")).tags(tags),
        keys,
        secs_ago,
    )
}

/// A NIP-22 comment on a note, with a hashtag that is also a group name.
fn comment_on_note(hashtag: &str, keys: &Keys) -> (Event, Event) {
    let note = aged(EventBuilder::new(Kind::TextNote, "gm"), keys, 2 * HOUR);
    let id = note.id.to_hex();
    let comment = aged(
        EventBuilder::new(Kind::Comment, "nice").tags([
            Tag::parse(["E", &id]).unwrap(),
            Tag::parse(["K", "1"]).unwrap(),
            Tag::parse(["e", &id]).unwrap(),
            Tag::parse(["k", "1"]).unwrap(),
            Tag::parse(["t", hashtag]).unwrap(),
        ]),
        keys,
        HOUR,
    );
    (note, comment)
}

/// The groups in a tree, leaving out names that are only branches.
fn names(tree: &[GroupNode]) -> Vec<&str> {
    tree.iter()
        .flat_map(|n| n.walk())
        .filter(|n| n.own.is_some())
        .map(|n| n.group.as_str())
        .collect()
}

fn tops(tree: &[GroupNode]) -> Vec<&str> {
    tree.iter().map(|n| n.group.as_str()).collect()
}

fn find<'a>(list: &'a BrowseList, group: &str) -> &'a Activity {
    list.find(&name(group))
        .and_then(|(n, _)| n.own.as_ref())
        .unwrap_or_else(|| panic!("{group} is not listed"))
}

#[tokio::test]
async fn scan_a_prefix_on_two_relays_and_browse_it() {
    let a = MockRelay::run().await.unwrap();
    let b = MockRelay::run().await.unwrap();
    let urls = [a.url().await, b.url().await];
    let (carol, dave) = (Keys::generate(), Keys::generate());

    // Under comp: a busy group, a quiet old one at a middle level, and a
    // group whose only posts are on the second relay.
    let lisp = aged(thread(&name("comp.lang.lisp"), "Macros", "x"), &carol, DAY);
    let r1 = aged(reply(&lisp, &lisp, "a", None, None).unwrap(), &dave, HOUR);
    let r2 = aged(reply(&lisp, &r1, "b", None, None).unwrap(), &carol, 30 * 60);
    let lang = aged(thread(&name("comp.lang"), "Old", "x"), &carol, 60 * DAY);
    let plan9 = aged(
        thread(&name("comp.os.plan9"), "9front", "x"),
        &dave,
        2 * DAY,
    );
    // Not under comp.
    let music = aged(thread(&name("rec.music"), "Bach", "x"), &dave, DAY);
    // Collides with the index tag: a comment on a note tagged "comp".
    let (note, collision) = comment_on_note("comp", &dave);
    for e in [&lisp, &r1, &lang, &music, &note, &collision] {
        a.add_event(e.clone()).await.unwrap();
    }
    for e in [&lisp, &r2, &plan9] {
        b.add_event(e.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", &urls).await;
    let report = scan(&alice, Some("comp")).await;
    assert!(!report.everything);
    assert_eq!(report.prefixes, [name("comp")]);
    assert_eq!(report.relays[0].new, 3, "lisp, r1 and lang");
    assert_eq!(report.relays[1].new, 2, "r2 and plan9");
    assert_eq!(report.relays[1].duplicates, 1);

    // The collision was not kept, nor the note it points at.
    assert!(alice.thread(&collision.id).await.is_err());
    assert!(alice.thread(&note.id).await.is_err());

    let list = alice.browse(Some(&name("comp")), 30).await.unwrap();
    assert_eq!(list.recent_days, 30);
    assert_eq!(
        names(&list.groups),
        ["comp.lang", "comp.lang.lisp", "comp.os.plan9"]
    );
    assert!(list.other_clients.is_empty());
    assert_eq!(tops(&list.groups), ["comp"]);
    let comp = &list.groups[0];
    assert_eq!(tops(&comp.children), ["comp.lang", "comp.os"]);
    assert_eq!((comp.own.as_ref(), comp.groups), (None, 3));
    assert_eq!((comp.total.posts, comp.total.people()), (5, 2));
    let busy = find(&list, "comp.lang.lisp");
    assert_eq!(
        (
            busy.threads,
            busy.recent_threads,
            busy.posts,
            busy.recent_posts
        ),
        (1, 1, 3, 3)
    );
    assert_eq!(busy.people(), 2);
    assert_eq!(busy.last_post_at, Some(r2.created_at));
    let old = find(&list, "comp.lang");
    assert_eq!((old.threads, old.recent_threads, old.posts), (1, 0, 1));
    assert!(list.subscribed.is_empty());

    // Peek: the threads read from the store, without subscribing.
    let threads = alice.threads(&name("comp.lang.lisp")).await.unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].replies, 2);
    assert_eq!(alice.thread(&lisp.id).await.unwrap().posts.len(), 3);

    // Subscribing marks the group, and a subscribed group with no posts
    // is listed too.
    alice.subscribe(&name("comp.lang.lisp")).unwrap();
    alice.subscribe(&name("comp.lang.forth")).unwrap();
    let list = alice.browse(Some(&name("comp.lang")), 30).await.unwrap();
    assert_eq!(
        names(&list.groups),
        ["comp.lang", "comp.lang.forth", "comp.lang.lisp"]
    );
    assert_eq!(tops(&list.groups), ["comp.lang"]);
    assert!(list.subscribed.contains(&name("comp.lang.lisp")));
    assert_eq!(find(&list, "comp.lang.forth").posts, 0);
    assert_eq!(find(&list, "comp.lang.forth").last_post_at, None);
}

#[tokio::test]
async fn scan_everything_splits_off_groups_from_other_clients() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let (carol, dave) = (Keys::generate(), Keys::generate());

    let kremvax = aged(
        thread(&name("nostr.apps.kremvax"), "About", "x"),
        &carol,
        DAY,
    );
    let answer = aged(
        reply(&kremvax, &kremvax, "hi", None, None).unwrap(),
        &dave,
        HOUR,
    );
    let test = aged(thread(&name("test.kremvax"), "Test", "x"), &carol, HOUR);
    let asknostr = foreign_thread("asknostr", &[], &dave, 3 * HOUR);
    // Hashtags that happen to include the group's own name are not index
    // tags.
    let xmr = foreign_thread("xmr", &["XMR", "xmr", "Monero", "monero"], &dave, 2 * HOUR);
    let strict = aged(
        EventBuilder::new(Kind::Comment, "strict NIP-22 reply").tags([
            Tag::parse(["I", "#asknostr"]).unwrap(),
            Tag::parse(["K", "#"]).unwrap(),
            Tag::parse(["e", &asknostr.id.to_hex()]).unwrap(),
            Tag::parse(["k", "1111"]).unwrap(),
        ]),
        &carol,
        HOUR,
    );
    // Another client's group that is also a branch above Kremvax groups.
    let nostr = foreign_thread("nostr", &["nostr", "bitcoin"], &dave, 4 * HOUR);
    // Too old for the scan of everything.
    let stale = foreign_thread("foodstr", &[], &dave, 40 * DAY);
    let (note, collision) = comment_on_note("nostr", &dave);
    for e in [
        &kremvax, &answer, &test, &asknostr, &xmr, &strict, &nostr, &stale, &note, &collision,
    ] {
        relay.add_event(e.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    let report = scan(&alice, None).await;
    assert!(report.everything);
    assert_eq!(report.prefixes, [name("nostr"), name("test")]);
    assert!(!report.relays[0].capped);
    assert_eq!(
        report.relays[0].new, 7,
        "six posts rooted at a hashtag, then the reply under nostr"
    );

    let list = alice.browse(None, 30).await.unwrap();
    assert_eq!(
        names(&list.groups),
        ["nostr", "nostr.apps.kremvax", "test.kremvax"]
    );
    assert_eq!(tops(&list.groups), ["nostr", "test"]);
    assert_eq!(names(&list.other_clients), ["asknostr", "xmr"]);
    // nostr has only other clients' posts, but stays above its Kremvax
    // groups rather than being listed twice.
    let (node, other) = list.find(&name("nostr")).unwrap();
    assert!(!other);
    assert!(!node.own.as_ref().unwrap().indexed);
    assert_eq!((node.total.posts, node.groups), (3, 2));
    assert_eq!(find(&list, "nostr.apps.kremvax").posts, 2);
    assert_eq!(find(&list, "asknostr").posts, 2);
    assert_eq!(find(&list, "asknostr").people(), 2);
    assert!(list.find(&name("xmr")).unwrap().1);

    // A group from another client can be read like any other.
    let view = alice.thread(&strict.id).await.unwrap();
    assert_eq!(view.id, asknostr.id);
    assert_eq!(view.posts.len(), 2);

    // Once someone answers there from Kremvax, the group has a Kremvax post.
    alice
        .post_reply(&asknostr.id, None, "From Kremvax")
        .await
        .unwrap();
    let list = alice.browse(None, 30).await.unwrap();
    assert_eq!(
        names(&list.groups),
        ["asknostr", "nostr", "nostr.apps.kremvax", "test.kremvax"]
    );
    assert_eq!(names(&list.other_clients), ["xmr"]);
}

#[tokio::test]
async fn a_reply_counts_by_its_index_tags_until_its_thread_arrives() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let carol = Keys::generate();
    let lisp = name("comp.lang.lisp");

    // A thread older than the first scan's window, with a recent reply:
    // the scan fetches the thread by id.
    let old = aged(thread(&lisp, "Old", "x"), &carol, 120 * DAY);
    let late = aged(reply(&old, &old, "late", None, None).unwrap(), &carol, HOUR);
    // A reply whose thread no relay has.
    let lost = aged(thread(&lisp, "Lost", "x"), &carol, 2 * DAY);
    let orphan = aged(
        reply(&lost, &lost, "orphan", None, None).unwrap(),
        &carol,
        DAY,
    );
    for e in [&late, &old, &orphan] {
        relay.add_event(e.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    scan(&alice, Some("comp")).await;
    let list = alice.browse(None, 30).await.unwrap();
    let a = find(&list, "comp.lang.lisp");
    assert_eq!(
        (a.threads, a.posts, a.recent_threads, a.recent_posts),
        (1, 3, 0, 2)
    );

    // The lost thread turns up: it now counts as a thread.
    relay.add_event(lost.clone()).await.unwrap();
    scan(&alice, Some("comp")).await;
    let list = alice.browse(None, 30).await.unwrap();
    let a = find(&list, "comp.lang.lisp");
    assert_eq!((a.threads, a.posts, a.recent_threads), (2, 4, 1));
}

#[tokio::test]
async fn scanning_again_asks_only_for_what_is_new_and_publishes_nothing() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let carol = Keys::generate();
    let t = aged(thread(&name("comp.lang.lisp"), "T", "x"), &carol, DAY);
    relay.add_event(t.clone()).await.unwrap();

    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    // Something waits in the outbox; a scan must not send it.
    let mine = alice
        .post_thread(&name("comp.lang.lisp"), "Mine", "not yet")
        .await
        .unwrap();

    let report = scan(&alice, Some("comp")).await;
    assert_eq!(report.relays[0].new, 1);
    assert_eq!(report.relays[0].accepted, 0);
    let position = |filter: &str| {
        alice
            .sync_positions()
            .unwrap()
            .into_iter()
            .find(|p| p.filter == filter)
            .map(|p| p.newest)
    };
    assert_eq!(position("t:comp"), Some(t.created_at));
    assert_eq!(position("threads #comp"), None, "no threads in comp itself");

    // The next scan asks from ten minutes before the position: the thread
    // comes back, and the new reply.
    let r = aged(reply(&t, &t, "y", None, None).unwrap(), &carol, 60);
    relay.add_event(r.clone()).await.unwrap();
    let report = scan(&alice, Some("comp")).await;
    assert_eq!(report.relays[0].new, 1);
    assert!(
        report.relays[0].received <= 2,
        "{}",
        report.relays[0].received
    );
    assert_eq!(position("t:comp"), Some(r.created_at));

    assert_eq!(alice.outbox().unwrap().len(), 1);
    assert!(alice.thread(&mine.id).await.unwrap().posts[0].pending);
    let bob = reader(&dir, "bob", std::slice::from_ref(&url)).await;
    scan(&bob, Some("comp")).await;
    assert!(
        bob.thread(&mine.id).await.is_err(),
        "the relay never got it"
    );
}

#[tokio::test]
async fn the_scan_of_everything_stops_at_its_limit() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let dave = Keys::generate();
    let mut threads = Vec::new();
    for i in 0..30u64 {
        let t = foreign_thread(&format!("group{i}"), &[], &dave, HOUR + i * 60);
        relay.add_event(t.clone()).await.unwrap();
        threads.push(t);
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    let opts = ScanOptions {
        everything_limit: 25,
        timeout: Duration::from_secs(5),
        ..ScanOptions::default()
    };
    let report = alice.scan_with(None, &opts).await.unwrap();
    assert!(report.relays[0].capped);
    assert_eq!(report.relays[0].new, 25);
    let list = alice.browse(None, 30).await.unwrap();
    assert_eq!(list.other_clients.len(), 25);
    // The newest were kept.
    assert!(
        list.other_clients
            .iter()
            .any(|g| g.group.as_str() == "group0")
    );
    assert!(
        !list
            .other_clients
            .iter()
            .any(|g| g.group.as_str() == "group29")
    );
}
