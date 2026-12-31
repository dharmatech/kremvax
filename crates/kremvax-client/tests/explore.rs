//! Scanning and browsing groups (spec section 3.3) through rust-nostr's
//! in-process relay.

mod common;

use std::time::Duration;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::{
    Activity, BrowseList, DraftError, Error, GroupName, GroupNode, Kremvax, Paths, ScanOptions,
    ScanReport,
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
        .and_then(|n| n.own.as_ref())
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

/// A profile, so that it shows whether a scan fetched it.
fn profile(name: &str, keys: &Keys) -> Event {
    let metadata = Metadata::new().name(name);
    aged(
        EventBuilder::new(Kind::Metadata, metadata.as_json()),
        keys,
        DAY,
    )
}

/// Which of `events` are stored.
async fn stored<'a>(k: &Kremvax, events: &[(&'a str, &Event)]) -> Vec<&'a str> {
    let mut out = Vec::new();
    for (what, event) in events {
        if k.resolve_post(&event.id.to_hex()).await.is_ok() {
            out.push(*what);
        }
    }
    out
}

#[tokio::test]
async fn a_scan_drops_posts_in_top_level_names_and_browse_shows_them_as_headings() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let (carol, erin, dave) = (Keys::generate(), Keys::generate(), Keys::generate());

    let kremvax = aged(
        thread(&name("nostr.apps.kremvax"), "About", "x"),
        &carol,
        DAY,
    );
    let answer = aged(
        reply(&kremvax, &kremvax, "hi", None, None).unwrap(),
        &erin,
        HOUR,
    );
    let test = aged(thread(&name("test.kremvax"), "Test", "x"), &carol, HOUR);
    // A group with a dot, from a client that writes no index tags.
    let food = foreign_thread("alt.food", &["sourdough"], &erin, 2 * HOUR);

    let asknostr = foreign_thread("asknostr", &[], &dave, 3 * HOUR);
    let strict = aged(
        EventBuilder::new(Kind::Comment, "strict NIP-22 reply").tags([
            Tag::parse(["I", "#asknostr"]).unwrap(),
            Tag::parse(["K", "#"]).unwrap(),
            Tag::parse(["e", &asknostr.id.to_hex()]).unwrap(),
            Tag::parse(["k", "1111"]).unwrap(),
        ]),
        &dave,
        HOUR,
    );
    let xmr = foreign_thread("xmr", &["XMR", "xmr", "Monero", "monero"], &dave, 2 * HOUR);
    // The one hashtag is the group's own name, as in a Kremvax post.
    let siamstr = foreign_thread("siamstr", &["siamstr"], &dave, 2 * HOUR);
    // In a top-level name with Kremvax groups under it: one the scan of
    // everything finds, and one found only by its hashtag, for being old.
    let nostr = foreign_thread("nostr", &["nostr"], &dave, 4 * HOUR);
    let old_nostr = foreign_thread("nostr", &["nostr", "bitcoin"], &dave, 60 * DAY);
    let (note, collision) = comment_on_note("nostr", &dave);
    for e in [
        &kremvax, &answer, &test, &food, &asknostr, &strict, &xmr, &siamstr, &nostr, &old_nostr,
        &note, &collision,
    ] {
        relay.add_event(e.clone()).await.unwrap();
    }
    for (who, keys) in [("carol", &carol), ("erin", &erin), ("dave", &dave)] {
        relay.add_event(profile(who, keys)).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    let report = scan(&alice, None).await;
    assert!(report.everything);
    assert_eq!(
        report.prefixes,
        [name("nostr"), name("test")],
        "not siamstr"
    );
    assert!(!report.relays[0].capped);
    assert_eq!(report.relays[0].new, 6, "four posts and two profiles");
    let posts = [
        ("kremvax", &kremvax),
        ("answer", &answer),
        ("test", &test),
        ("food", &food),
        ("asknostr", &asknostr),
        ("strict", &strict),
        ("xmr", &xmr),
        ("siamstr", &siamstr),
        ("nostr", &nostr),
        ("old_nostr", &old_nostr),
        ("collision", &collision),
    ];
    assert_eq!(
        stored(&alice, &posts).await,
        ["kremvax", "answer", "test", "food"]
    );
    for (keys, known) in [(&carol, true), (&erin, true), (&dave, false)] {
        let profile = alice.profile(&keys.public_key()).await.unwrap();
        assert_eq!(profile.is_some(), known);
    }

    let list = alice.browse(None, 30).await.unwrap();
    assert_eq!(names(&list.groups), ["nostr.apps.kremvax", "test.kremvax"]);
    assert_eq!(tops(&list.groups), ["nostr", "test"]);
    let heading = list.find(&name("nostr")).unwrap();
    assert_eq!((heading.total.posts, heading.groups), (2, 1));

    // A group with a dot but no Kremvax posts is listed once followed.
    alice.subscribe(&name("alt.food")).unwrap();
    let list = alice.browse(None, 30).await.unwrap();
    assert_eq!(find(&list, "alt.food").posts, 1);
    assert!(list.follows(list.find(&name("alt.food")).unwrap()));

    // The dropped posts count as seen: what was new is asked for next time.
    let report = scan(&alice, None).await;
    assert_eq!(report.new_events(), 0);
    let positions = alice.sync_positions().unwrap();
    let everything = positions.iter().find(|p| p.filter == "K:#").unwrap();
    assert_eq!(everything.newest, test.created_at.max(strict.created_at));
}

#[tokio::test]
async fn a_followed_top_level_name_syncs_and_stays_out_of_browse() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let (carol, dave) = (Keys::generate(), Keys::generate());
    let ask = name("asknostr");
    let relays_thread = aged(thread(&name("nostr.relays"), "Relays", "x"), &carol, DAY);
    let first = foreign_thread("asknostr", &["asknostr"], &dave, 3 * HOUR);
    for e in [&relays_thread, &first] {
        relay.add_event(e.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    // Scans before the group is followed keep nothing, and don't make the
    // sync after it miss anything.
    scan(&alice, None).await;
    assert_eq!(scan(&alice, Some("asknostr")).await.new_events(), 0);
    assert!(alice.browse(Some(&ask), 30).await.unwrap().is_empty());
    assert!(alice.threads(&ask).await.unwrap().is_empty());

    alice.subscribe(&ask).unwrap();
    alice.subscribe(&name("nostr")).unwrap();
    sync(&alice).await;
    assert_eq!(alice.threads(&ask).await.unwrap().len(), 1);

    // Answering works, and doesn't bring the group into Browse.
    alice
        .post_reply(&first.id, None, "From Kremvax")
        .await
        .unwrap();
    sync(&alice).await;
    assert_eq!(alice.thread(&first.id).await.unwrap().posts.len(), 2);
    let list = alice.browse(None, 30).await.unwrap();
    assert_eq!(names(&list.groups), ["nostr.relays"]);
    assert_eq!(list.subscribed, [ask.clone(), name("nostr")].into());
    // Following nostr doesn't mark the heading.
    let heading = list.find(&name("nostr")).unwrap();
    assert_eq!((heading.own.as_ref(), heading.total.posts), (None, 1));
    assert!(!list.follows(heading));

    // A new thread doesn't go there.
    let refused = alice.post_thread(&ask, "Hello", "Anyone?").await;
    assert!(
        matches!(&refused, Err(Error::Draft(DraftError::TopLevelGroup(g))) if *g == ask),
        "{refused:?}"
    );
    assert!(alice.outbox().unwrap().is_empty());

    // While the group is followed, a scan keeps its posts too.
    let second = foreign_thread("asknostr", &["asknostr"], &dave, 2 * HOUR);
    relay.add_event(second.clone()).await.unwrap();
    let report = scan(&alice, None).await;
    assert_eq!(report.new_events(), 1);
    assert_eq!(report.prefixes, [name("nostr")]);

    // Afterwards what was stored stays, and new posts are dropped again.
    alice.unsubscribe(&ask).unwrap();
    let third = foreign_thread("asknostr", &["asknostr"], &dave, HOUR);
    relay.add_event(third.clone()).await.unwrap();
    let report = scan(&alice, None).await;
    assert_eq!(report.new_events(), 0);
    assert_eq!(report.prefixes, [name("nostr")]);
    assert_eq!(alice.threads(&ask).await.unwrap().len(), 2);
    let list = alice.browse(None, 30).await.unwrap();
    assert_eq!(names(&list.groups), ["nostr.relays"]);
}

#[tokio::test]
async fn a_scan_judges_a_reply_by_the_group_of_its_thread() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let (carol, dave) = (Keys::generate(), Keys::generate());

    // Threads too old for this scan to find except by id. It finds the
    // replies by their hashtag, `nostr`.
    let ours = aged(
        thread(&name("nostr.relays"), "Relays", "x"),
        &carol,
        120 * DAY,
    );
    let theirs = foreign_thread("nostr", &["nostr", "bitcoin"], &dave, 120 * DAY);
    let answers = |thread: &Event, hashtags: &[&str], text: &str| {
        let mut tags = vec![
            Tag::parse(["E", &thread.id.to_hex()]).unwrap(),
            Tag::parse(["K", "1111"]).unwrap(),
            Tag::parse(["e", &thread.id.to_hex()]).unwrap(),
            Tag::parse(["k", "1111"]).unwrap(),
        ];
        tags.extend(hashtags.iter().map(|h| Tag::parse(["t", h]).unwrap()));
        aged(
            EventBuilder::new(Kind::Comment, text).tags(tags),
            &dave,
            HOUR,
        )
    };
    // Another client's reply to our thread, with one hashtag in its text.
    let to_ours = answers(&ours, &["nostr"], "Love #nostr");
    // A Kremvax reply to their thread copies its hashtags.
    let to_theirs = aged(
        reply(&theirs, &theirs, "Copied", None, None).unwrap(),
        &carol,
        HOUR,
    );
    // Replies to a thread no relay has: only their tags are left to go by.
    let gone = foreign_thread("nostr", &[], &dave, DAY);
    let lost = answers(&gone, &["nostr"], "Lost");
    // Something to make the scan ask under nostr.
    let recent = aged(thread(&name("nostr.apps"), "Apps", "x"), &carol, DAY);
    for e in [&ours, &theirs, &to_ours, &to_theirs, &lost, &recent] {
        relay.add_event(e.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let alice = reader(&dir, "alice", std::slice::from_ref(&url)).await;
    let opts = ScanOptions {
        everything_limit: 1,
        first_limit: 4,
        ..scan_opts()
    };
    let report = alice.scan_with(None, &opts).await.unwrap();
    assert_eq!(report.prefixes, [name("nostr")]);
    let posts = [
        ("ours", &ours),
        ("to_ours", &to_ours),
        ("theirs", &theirs),
        ("to_theirs", &to_theirs),
        ("lost", &lost),
        ("recent", &recent),
    ];
    assert_eq!(stored(&alice, &posts).await, ["ours", "to_ours", "recent"]);
    let list = alice.browse(None, 30).await.unwrap();
    assert_eq!(names(&list.groups), ["nostr.apps", "nostr.relays"]);
    assert_eq!(find(&list, "nostr.relays").posts, 2);
}

#[tokio::test]
async fn a_reply_counts_by_its_index_tags_until_its_thread_arrives() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let carol = Keys::generate();
    let lisp = name("comp.lang.lisp");

    // A thread older than what the first scan takes, with a recent reply:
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
    let opts = ScanOptions {
        first_limit: 2,
        ..scan_opts()
    };
    let report = alice.scan_with(Some(&name("comp")), &opts).await.unwrap();
    assert!(report.relays[0].capped);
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
    // Each under a top-level name of its own, so that asking for more under
    // the names found doesn't bring the rest.
    for i in 0..30u64 {
        let group = name(&format!("top{i}.group"));
        let t = aged(thread(&group, "T", "x"), &dave, HOUR + i * 60);
        relay.add_event(t).await.unwrap();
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
    // The newest were kept.
    let mut kept = names(&list.groups);
    kept.sort_by_key(|g| g[3..g.len() - 6].parse::<u64>().unwrap());
    let newest: Vec<String> = (0..25).map(|i| format!("top{i}.group")).collect();
    assert_eq!(kept, newest);
}
