//! Threads by number, not by age: the first sync of a group, asking for
//! older ones, and Browse after a quiet time.

mod common;

use std::time::Duration;

use common::unwilling::*;
use common::*;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::{
    GroupName, Kremvax, OlderReport, Paths, ScanOptions, SyncOptions, SyncReport,
};
use nostr_sdk::prelude::*;
use rusqlite::Connection;
use tempfile::TempDir;

/// [`opts`], with `n` threads at once, the first time too: recent ones don't
/// all come.
fn at_once(n: usize) -> SyncOptions {
    SyncOptions {
        threads_at_once: n,
        first_window: Duration::ZERO,
        ..opts()
    }
}

async fn sync_few(k: &Kremvax, n: usize) -> SyncReport {
    k.sync_with(&at_once(n)).await.unwrap()
}

async fn older(k: &Kremvax, n: usize) -> OlderReport {
    k.older_threads_with(&lisp(), &at_once(n)).await.unwrap()
}

/// `n` threads in comp.lang.lisp, the newest first, `gap` seconds apart and
/// the first of them from `newest` seconds ago.
fn threads(n: u64, newest: u64, gap: u64, keys: &Keys) -> Vec<Event> {
    (0..n)
        .map(|i| {
            let t = thread(&lisp(), &format!("T{i}"), "x");
            aged(t, keys, newest + i * gap)
        })
        .collect()
}

async fn add_all(relay: &LocalRelay, events: &[Event]) {
    for event in events {
        relay.add_event(event.clone()).await.unwrap();
    }
}

/// The subjects in the thread list, sorted by number: `T0`, `T1`...
async fn subjects(k: &Kremvax) -> Vec<String> {
    let mut all: Vec<String> = k
        .threads(&lisp())
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.subject)
        .collect();
    all.sort_by_key(|s| s[1..].parse::<u64>().unwrap_or(u64::MAX));
    all
}

fn first(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("T{i}")).collect()
}

/// The state database of the person `name`, as something else than Kremvax
/// would open it.
fn state_db(dir: &TempDir, name: &str) -> Connection {
    Connection::open(Paths::in_dir(dir.path().join(name)).state_db()).unwrap()
}

/// Make it that of an older Kremvax, which looked back so many days.
fn forget_how_far_back(dir: &TempDir, name: &str) {
    state_db(dir, name)
        .execute("DROP TABLE reached", [])
        .unwrap();
}

#[tokio::test]
async fn a_quiet_group_comes_whole_however_old() {
    let (relay, url, doorman) = guarded().await;
    let keys = Keys::generate();
    let ages = threads(5, DAY, 100 * DAY, &keys);
    let answer = reply(&ages[4], &ages[4], "Still true", None, None).unwrap();
    let answer = aged(answer, &keys, 300 * DAY);
    add_all(&relay, &ages).await;
    add_all(&relay, std::slice::from_ref(&answer)).await;

    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let report = sync(&k).await;
    assert!(report.relays[0].problems.is_empty());
    assert_eq!(subjects(&k).await, first(5));
    assert_eq!(k.thread(&ages[4].id).await.unwrap().posts.len(), 2);
    assert!(!k.may_have_older(&lisp()).unwrap());

    // From then on, only what is new is asked for.
    doorman.heard();
    sync(&k).await;
    let heard = doorman.heard();
    let about: Vec<&Filter> = heard.iter().filter(|f| for_groups(f)).collect();
    assert_eq!(about.len(), 1);
    assert_eq!(
        about[0].since,
        Some(Timestamp::from(ages[0].created_at.as_secs() - 600))
    );
}

/// A flood of new threads takes the first hundred places. What others wrote
/// in the last 30 days comes all the same, whether the group is followed or
/// looked into.
#[tokio::test]
async fn a_flood_does_not_push_out_recent_threads() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let keys = Keys::generate();
    add_all(&relay, &threads(620, HOUR, 60, &Keys::generate())).await;
    let real = aged(thread(&lisp(), "Real", "x"), &keys, 25 * DAY);
    let old = aged(thread(&lisp(), "Old", "x"), &keys, 40 * DAY);
    add_all(&relay, &[real.clone(), old.clone()]).await;

    let dir = tempfile::tempdir().unwrap();
    let follower = person(&dir, "follower", std::slice::from_ref(&url)).await;
    sync(&follower).await;
    let visitor = Kremvax::init(Paths::in_dir(dir.path().join("visitor")), &[url])
        .await
        .unwrap();
    // A scan also asks for whatever is under the name, which would find them
    // all: leave that out.
    let look = ScanOptions {
        first_limit: 1,
        ..scan_opts()
    };
    visitor.scan_with(Some(&lisp()), &look).await.unwrap();
    for k in [&follower, &visitor] {
        assert_eq!(subjects(k).await.len(), 621);
        assert!(k.thread(&real.id).await.is_ok());
        // Older than that, they come by number.
        assert!(k.thread(&old.id).await.is_err());
        assert!(k.may_have_older(&lisp()).unwrap());
        let report = older(k, 100).await;
        assert_eq!((report.threads, report.more), (1, false));
        assert!(k.thread(&old.id).await.is_ok());
    }
}

#[tokio::test]
async fn a_busy_group_comes_a_hundred_at_a_time() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let keys = Keys::generate();
    // From an hour ago to eight months ago.
    add_all(&relay, &threads(230, HOUR, DAY, &keys)).await;

    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    sync(&k).await;
    assert_eq!(subjects(&k).await, first(100));
    assert!(k.may_have_older(&lisp()).unwrap());
    // Syncing doesn't go further back.
    assert_eq!(sync(&k).await.new_events(), 0);
    assert!(k.may_have_older(&lisp()).unwrap());

    let report = older(&k, 100).await;
    assert_eq!((report.threads, report.more), (100, true));
    assert_eq!(subjects(&k).await, first(200));
    let report = older(&k, 100).await;
    assert_eq!((report.threads, report.more), (30, false));
    assert_eq!(subjects(&k).await, first(230));
    assert!(!k.may_have_older(&lisp()).unwrap());

    // There is no more to ask for.
    let report = older(&k, 100).await;
    assert_eq!((report.threads, report.more), (0, false));
    let asked = &report.relays[0].traffic.asked;
    assert!(asked.is_empty(), "{asked:?}");
}

/// What goes with older threads comes with them, and what is new in the
/// others still comes with the next sync.
#[tokio::test]
async fn older_threads_come_with_replies_likes_and_deletions() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let (carol, dave) = (Keys::generate(), Keys::generate());
    let ts = threads(15, DAY, DAY, &carol);
    let old = &ts[12];
    let profile = Metadata::new().name("dave");
    let profile = EventBuilder::new(Kind::Metadata, profile.as_json());
    let answer = aged(
        reply(old, old, "An answer", None, None).unwrap(),
        &dave,
        12 * DAY,
    );
    let regretted = aged(
        reply(old, &answer, "Never mind", None, None).unwrap(),
        &dave,
        11 * DAY,
    );
    let liked = aged(like(&answer, None, None), &carol, 11 * DAY);
    let gone = EventBuilder::new(Kind::EventDeletion, "").tags([
        Tag::parse(["e", &regretted.id.to_hex()]).unwrap(),
        Tag::parse(["k", "1111"]).unwrap(),
    ]);
    let gone = aged(gone, &dave, 10 * DAY);
    add_all(&relay, &ts).await;
    add_all(&relay, &[aged(profile, &dave, 30 * DAY), answer.clone()]).await;
    add_all(&relay, &[regretted.clone(), liked, gone]).await;

    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    sync_few(&k, 10).await;
    assert_eq!(subjects(&k).await, first(10));
    // Meanwhile, someone answers a thread that is here, and later the old
    // one, which must not hide the first answer.
    let fresh = aged(
        reply(&ts[0], &ts[0], "Fresh", None, None).unwrap(),
        &dave,
        HOUR,
    );
    let later = aged(reply(old, old, "Me too", None, None).unwrap(), &dave, 60);
    add_all(&relay, &[fresh, later]).await;

    let report = older(&k, 10).await;
    assert!(report.relays[0].problems.is_empty());
    assert_eq!((report.threads, report.more), (5, false));
    let view = k.thread(&old.id).await.unwrap();
    let post = view.posts.iter().find(|p| p.id == answer.id).unwrap();
    assert_eq!(post.author.name, "dave");
    assert_eq!(post.likes.count, 1);
    assert_eq!(k.thread(&ts[0].id).await.unwrap().posts.len(), 1);

    sync_few(&k, 10).await;
    assert_eq!(k.thread(&ts[0].id).await.unwrap().posts.len(), 2);
}

/// A refusal, a "slow down" or a lost connection isn't "that was all".
#[tokio::test]
async fn a_relay_that_refuses_may_still_have_older_ones() {
    let (relay, url, doorman) = guarded().await;
    let keys = Keys::generate();
    add_all(&relay, &threads(25, DAY, DAY, &keys)).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;

    // At the first sync, too.
    for prefix in [
        MachineReadablePrefix::Restricted,
        MachineReadablePrefix::RateLimited,
    ] {
        doorman.refuse(prefix, for_groups);
        assert_eq!(sync_few(&k, 10).await.relays[0].problems.len(), 1);
        assert_eq!(subjects(&k).await.len(), 0);
    }
    doorman.relent();
    sync_few(&k, 10).await;
    assert_eq!(subjects(&k).await, first(10));

    for prefix in [
        MachineReadablePrefix::Restricted,
        MachineReadablePrefix::RateLimited,
    ] {
        doorman.refuse(prefix, for_groups);
        let report = older(&k, 10).await;
        assert_eq!(report.relays[0].problems.len(), 1);
        assert_eq!((report.threads, report.more), (0, true));
    }
    doorman.relent();
    assert_eq!(older(&k, 10).await.threads, 10);
    assert_eq!(subjects(&k).await, first(20));
    let report = older(&k, 10).await;
    assert_eq!((report.threads, report.more), (5, false));
}

/// What a relay sent before it hung up is kept, and the rest is asked for
/// again.
#[tokio::test]
async fn a_relay_that_hangs_up_may_still_have_older_ones() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let keys = Keys::generate();
    add_all(&relay, &threads(25, DAY, DAY, &keys)).await;
    let (url, _) = cut_after(&relay.url().await, 4).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let report = sync_few(&k, 10).await;
    assert!(report.relays[0].cut_short);
    assert_eq!(subjects(&k).await, first(4));
    sync_few(&k, 10).await;
    assert_eq!(subjects(&k).await, first(10));
    assert!(k.may_have_older(&lisp()).unwrap());
}

/// khatru answers a question for more than its cap with a quarter of it.
#[tokio::test]
async fn a_relay_that_sends_little_at_once_is_asked_again() {
    let (relay, url, doorman) = guarded().await;
    doorman.cap(80);
    let keys = Keys::generate();
    add_all(&relay, &threads(130, 40 * DAY, HOUR, &keys)).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    sync(&k).await;
    assert_eq!(subjects(&k).await, first(100));
    let report = older(&k, 100).await;
    assert_eq!((report.threads, report.more), (30, false));
}

/// Replies in strict NIP-22 style come with the threads, and don't count as
/// threads.
#[tokio::test]
async fn replies_that_name_the_group_are_not_counted_as_threads() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let keys = Keys::generate();
    let ts = threads(15, DAY, DAY, &keys);
    let loose: Vec<Event> = (0..30)
        .map(|i| {
            let tags = [
                Tag::parse(["I", &lisp().identifier()]).unwrap(),
                Tag::parse(["K", "#"]).unwrap(),
                Tag::parse(["e", &ts[14].id.to_hex()]).unwrap(),
                Tag::parse(["k", "1111"]).unwrap(),
            ];
            let post = EventBuilder::new(Kind::Comment, format!("{i}")).tags(tags);
            aged(post, &keys, HOUR + i)
        })
        .collect();
    add_all(&relay, &ts).await;
    add_all(&relay, &loose).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    sync_few(&k, 10).await;
    // The first ten, and the one they are all in.
    let mut expected = first(10);
    expected.push("T14".into());
    assert_eq!(subjects(&k).await, expected);
    assert_eq!(k.thread(&ts[14].id).await.unwrap().posts.len(), 31);
    let report = older(&k, 10).await;
    assert_eq!((report.threads, report.more), (4, false));
    assert_eq!(subjects(&k).await, first(15));
}

/// Posts dated far ahead are dropped. They must not use up the number.
#[tokio::test]
async fn threads_from_the_future_leave_room_for_the_others() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let keys = Keys::generate();
    for i in 0..20u64 {
        let at = Timestamp::from(Timestamp::now().as_secs() + 30 * DAY + i);
        let t = thread(&lisp(), "Buy", "x").custom_created_at(at);
        relay.add_event(t.finalize(&keys).unwrap()).await.unwrap();
    }
    add_all(&relay, &threads(5, DAY, DAY, &keys)).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    sync_few(&k, 10).await;
    assert_eq!(subjects(&k).await, first(5));
    assert!(!k.may_have_older(&lisp()).unwrap());
}

/// More threads in one second than are asked for at once: asking goes on
/// all the same.
#[tokio::test]
async fn many_threads_in_one_second_do_not_hold_it_up() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let keys = Keys::generate();
    let mut all = threads(60, 2 * DAY, 0, &keys);
    let old = aged(thread(&lisp(), "Old", "x"), &keys, 90 * DAY);
    all.push(old.clone());
    add_all(&relay, &all).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    sync_few(&k, 25).await;
    assert_eq!(subjects(&k).await.len(), 25);
    for _ in 0..4 {
        if !older(&k, 25).await.more {
            break;
        }
    }
    assert!(!k.may_have_older(&lisp()).unwrap());
    assert!(k.thread(&old.id).await.is_ok());
}

/// Each relay is asked from where it was left off, and about the threads
/// that others had.
#[tokio::test]
async fn relays_with_different_threads_each_go_back_on_their_own() {
    let a = LocalRelay::builder().build();
    a.run().await.unwrap();
    let (b, b_url, b_doorman) = guarded().await;
    let urls = [a.url().await, b_url.clone()];
    let keys = Keys::generate();
    let ts = threads(30, DAY, DAY, &keys);
    // The first has them all. The second has a few, and a reply to an old
    // one that the first lacks.
    add_all(&a, &ts).await;
    add_all(&b, &ts[..5]).await;
    let answer = aged(
        reply(&ts[15], &ts[15], "Only here", None, None).unwrap(),
        &keys,
        3 * DAY,
    );
    add_all(&b, std::slice::from_ref(&answer)).await;

    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &urls).await;
    sync_few(&k, 10).await;
    assert_eq!(subjects(&k).await, first(10));
    assert!(k.may_have_older(&lisp()).unwrap());

    b_doorman.heard();
    let report = older(&k, 10).await;
    assert_eq!((report.threads, report.more), (10, true));
    assert!(!b_doorman.heard().iter().any(for_groups), "it has no more");
    assert_eq!(k.thread(&ts[15].id).await.unwrap().posts.len(), 2);

    // Without the relay that had more, there is nothing to wait for.
    k.remove_relay(&urls[0]).unwrap();
    assert!(!k.may_have_older(&lisp()).unwrap());
}

/// A relay that can't be reached is asked the next time.
#[tokio::test]
async fn a_relay_that_was_away_still_has_older_ones() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let keys = Keys::generate();
    add_all(&relay, &threads(15, DAY, DAY, &keys)).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[relay.url().await]).await;
    sync_few(&k, 10).await;
    relay.shutdown();
    let report = older(&k, 10).await;
    assert!(!report.relays[0].connected);
    assert_eq!((report.threads, report.more), (0, true));
}

/// A group followed with a Kremvax that looked back 30 days: one look
/// further, and then no more questions than before.
#[tokio::test]
async fn a_group_followed_with_an_older_version_gets_one_look_back() {
    let (relay, url, doorman) = guarded().await;
    let keys = Keys::generate();
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", std::slice::from_ref(&url)).await;
    let new = threads(1, DAY, 0, &keys);
    add_all(&relay, &new).await;
    sync(&k).await;
    drop(k);
    forget_how_far_back(&dir, "reader");
    // What that version left out.
    let old = aged(thread(&lisp(), "Old", "x"), &keys, 40 * DAY);
    let answer = aged(
        reply(&old, &old, "Yes", None, None).unwrap(),
        &keys,
        39 * DAY,
    );
    add_all(&relay, &[old.clone(), answer]).await;

    let k = Kremvax::open(Paths::in_dir(dir.path().join("reader")))
        .await
        .unwrap();
    assert!(!k.may_have_older(&lisp()).unwrap(), "not known yet");
    doorman.heard();
    sync(&k).await;
    let asked = |heard: Vec<Filter>| heard.iter().filter(|f| for_groups(f)).count();
    assert_eq!(asked(doorman.heard()), 2);
    assert_eq!(k.thread(&old.id).await.unwrap().posts.len(), 2);
    sync(&k).await;
    assert_eq!(asked(doorman.heard()), 1);
}

/// The look back brings no gap: what is new since the last sync comes too,
/// however much it is.
#[tokio::test]
async fn an_update_after_a_long_time_leaves_no_gap() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let keys = Keys::generate();
    let ts = threads(40, HOUR, DAY, &keys);
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    add_all(&relay, &ts[30..]).await;
    sync(&k).await;
    drop(k);
    forget_how_far_back(&dir, "reader");
    add_all(&relay, &ts[..30]).await;
    let k = Kremvax::open(Paths::in_dir(dir.path().join("reader")))
        .await
        .unwrap();
    sync_few(&k, 10).await;
    assert_eq!(subjects(&k).await, first(40));
    // It was asked for the newest ten only, so it may have more.
    assert!(k.may_have_older(&lisp()).unwrap());
    let report = older(&k, 10).await;
    assert_eq!((report.threads, report.more), (0, false));
}

/// A relay says "slow down" after the replies to a thread that is new here,
/// and before its likes. The likes are older than others already seen.
#[tokio::test]
async fn likes_cut_off_after_the_replies_arrive_later() {
    let (relay, url, doorman) = guarded().await;
    let (carol, dave) = (Keys::generate(), Keys::generate());
    let ts = threads(12, DAY, DAY, &carol);
    add_all(&relay, &ts).await;
    let on = |post: &Event, secs_ago: u64| aged(like(post, None, None), &dave, secs_ago);
    add_all(&relay, &[on(&ts[0], HOUR), on(&ts[11], 5 * DAY)]).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    sync_few(&k, 10).await;
    let likes = async |post: &Event| k.thread(&post.id).await.unwrap().posts[0].likes.count;
    assert_eq!(likes(&ts[0]).await, 1);

    doorman.refuse(MachineReadablePrefix::RateLimited, |f| {
        f.kinds
            .as_ref()
            .is_some_and(|k| k.contains(&Kind::Reaction))
    });
    let report = older(&k, 10).await;
    assert_eq!(report.threads, 2);
    assert_eq!(likes(&ts[11]).await, 0);
    doorman.relent();
    sync_few(&k, 10).await;
    assert_eq!(likes(&ts[11]).await, 1);
}

fn scan_opts() -> ScanOptions {
    ScanOptions {
        timeout: opts().timeout,
        ..ScanOptions::default()
    }
}

async fn found(k: &Kremvax) -> Vec<String> {
    let list = k.browse(None, 30).await.unwrap();
    list.groups
        .iter()
        .flat_map(|n| n.walk())
        .filter(|n| n.own.is_some())
        .map(|n| n.group.to_string())
        .collect()
}

/// Browse finds groups nobody has posted to for months, for new people and
/// for those who first looked with an older version.
#[tokio::test]
async fn browse_finds_groups_that_have_been_quiet_for_long() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let keys = Keys::generate();
    let quiet = GroupName::parse("rec.music.classical").unwrap();
    let t = aged(thread(&quiet, "Bach", "x"), &keys, 400 * DAY);
    let answer = aged(reply(&t, &t, "Yes", None, None).unwrap(), &keys, 399 * DAY);
    let recent = threads(1, DAY, 0, &keys);

    let dir = tempfile::tempdir().unwrap();
    let reader = |name: &str| Paths::in_dir(dir.path().join(name));
    let relays = [url];
    let before = Kremvax::init(reader("before"), &relays).await.unwrap();
    add_all(&relay, &recent).await;
    before.scan_with(None, &scan_opts()).await.unwrap();
    drop(before);
    forget_how_far_back(&dir, "before");
    add_all(&relay, &[t.clone(), answer]).await;

    let new = Kremvax::init(reader("new"), &relays).await.unwrap();
    let before = Kremvax::open(reader("before")).await.unwrap();
    for k in [&new, &before] {
        k.scan_with(None, &scan_opts()).await.unwrap();
        assert_eq!(found(k).await, ["comp.lang.lisp", "rec.music.classical"]);
        assert_eq!(k.thread(&t.id).await.unwrap().posts.len(), 2);
        let again = k.scan_with(None, &scan_opts()).await.unwrap();
        assert!(again.relays[0].received < 6, "only the newest again");
    }

    // Looking only under one name, too.
    let part = Kremvax::init(reader("part"), &relays).await.unwrap();
    let rec = GroupName::parse("rec").unwrap();
    part.scan_with(Some(&rec), &scan_opts()).await.unwrap();
    assert_eq!(found(&part).await, ["rec.music.classical"]);
}

/// Looking into a group in Browse goes as far back as following it, and
/// following it afterwards goes on from there.
#[tokio::test]
async fn a_group_looked_into_first_can_be_followed_from_there() {
    let relay = LocalRelay::builder().build();
    relay.run().await.unwrap();
    let url = relay.url().await;
    let keys = Keys::generate();
    // Written by a client that adds no index tags, so that only the question
    // about this group finds them.
    let plain = |i: u64| {
        let tags = [
            Tag::parse(["I", &lisp().identifier()]).unwrap(),
            Tag::parse(["K", "#"]).unwrap(),
            Tag::parse(["i", &lisp().identifier()]).unwrap(),
            Tag::parse(["k", "#"]).unwrap(),
            Tag::parse(["subject", &format!("T{i}")]).unwrap(),
        ];
        let post = EventBuilder::new(Kind::Comment, "x").tags(tags);
        aged(post, &keys, (i + 1) * DAY)
    };
    let ts: Vec<Event> = (0..130).map(plain).collect();
    add_all(&relay, &ts).await;
    let dir = tempfile::tempdir().unwrap();
    let k = Kremvax::init(Paths::in_dir(dir.path()), &[url])
        .await
        .unwrap();
    k.scan_with(Some(&lisp()), &scan_opts()).await.unwrap();
    assert_eq!(subjects(&k).await, first(100));
    assert!(k.may_have_older(&lisp()).unwrap());
    k.subscribe(&lisp()).unwrap();
    sync(&k).await;
    let report = older(&k, 100).await;
    assert_eq!((report.threads, report.more), (30, false));
}
