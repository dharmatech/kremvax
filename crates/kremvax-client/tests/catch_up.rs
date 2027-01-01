//! Catching up: a short check, and then in full what is due
//! (`docs/design/short-check.md`, sections 1 and 3).

mod common;

use std::time::Duration;

use common::checking::*;
use common::unwilling::*;
use common::*;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::{
    Error, GroupName, Kremvax, Paths, ProfileUpdate, SyncOptions, SyncReport, Waiting,
};
use nostr_sdk::prelude::*;

fn group(name: &str) -> GroupName {
    GroupName::parse(name).unwrap()
}

/// What a relay was asked after the check: about which groups in full, in
/// order, and how many other questions.
fn in_full(heard: &[Filter]) -> (Vec<String>, usize) {
    let mut groups: Vec<String> = Vec::new();
    let mut others = 0;
    for filter in heard.iter().skip(8) {
        match filter.generic_tags.get(&SingleLetterTag::UPPERCASE_I) {
            Some(names) => groups.extend(names.iter().cloned()),
            None => others += 1,
        }
    }
    groups.dedup();
    (groups, others)
}

fn whole_groups(report: &SyncReport) -> Vec<usize> {
    report.relays.iter().map(|r| r.whole).collect()
}

/// The first time everything is due, then nothing for a day.
#[tokio::test]
async fn with_nothing_due_it_is_eight_questions() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    k.subscribe(&group("sci.math")).unwrap();
    let friend = Keys::generate();
    k.trust(friend.public_key()).await.unwrap();
    for n in 0..30 {
        let t = aged(thread(&lisp(), &format!("T{n}"), "x"), &friend, DAY + n);
        add(&relay, &[&t]).await;
    }
    let report = catch_up(&k).await;
    assert_eq!(whole_groups(&report), [2]);
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 30);
    assert_eq!(
        report.relays[0].only_whole, 0,
        "the first time doesn't count"
    );
    assert_eq!(report.relays[0].waiting, None);

    doorman.heard();
    for k in [&k, &Kremvax::open(k.paths().clone()).await.unwrap()] {
        for hours in [0, 11, 12] {
            time_passes(k, "%", hours * HOUR);
            let report = catch_up(k).await;
            assert_eq!(whole_groups(&report), [0]);
            assert_eq!((doorman.asked(), report.relays[0].new), (8, 0));
        }
        // The last full answer was 23 hours ago.
        time_passes(k, "%", HOUR);
        let report = catch_up(k).await;
        assert_eq!(whole_groups(&report), [2]);
        assert!(doorman.asked() > 16);
    }
}

/// A post that came too late for the checks comes with the whole sync, which
/// says so.
#[tokio::test]
async fn what_only_the_whole_sync_finds_is_counted() {
    let (relay, url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let keys = Keys::generate();
    add(
        &relay,
        &[&aged(thread(&lisp(), "One", "One"), &keys, 2 * DAY)],
    )
    .await;
    catch_up(&k).await;
    let late = aged(thread(&lisp(), "Late", "Late"), &keys, 5 * HOUR);
    let l = aged(like(&late, None, None), &Keys::generate(), 4 * HOUR);
    add(&relay, &[&late, &l]).await;
    let report = catch_up(&k).await;
    assert_eq!(report.relays[0].new, 0);

    time_passes(&k, "#%", DAY);
    let on_time = aged(thread(&lisp(), "On time", "On time"), &keys, 60);
    add(&relay, &[&on_time]).await;
    let report = catch_up(&k).await;
    let relay = &report.relays[0];
    assert_eq!((relay.new, relay.whole, relay.only_whole), (3, 1, 2));
    assert_eq!(report.new_posts, 2);
}

/// An old thread that a check brings is asked about with its group, when that
/// is due, and not twice.
#[tokio::test]
async fn old_threads_are_asked_about_once() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", std::slice::from_ref(&url)).await;
    let few = SyncOptions {
        threads_at_once: 1,
        first_window: Duration::from_secs(DAY),
        ..opts()
    };
    k.catch_up_with(&few).await.unwrap();
    for (n, days) in [(1, 1), (2, 0)] {
        let keys = Keys::generate();
        let old = aged(thread(&lisp(), "Old", "Old"), &keys, 60 * DAY);
        let early = reply(&old, &old, "Early", None, None).unwrap();
        let early = aged(early, &keys, 50 * DAY);
        let alive = reply(&old, &old, "Alive", None, None).unwrap();
        add(&relay, &[&old, &early, &aged(alive, &keys, 5)]).await;
        time_passes(&k, "#%", days * DAY);
        doorman.heard();
        k.catch_up_with(&few).await.unwrap();
        let heard = doorman.heard();
        assert_eq!(heard.iter().filter(|f| for_replies(f)).count(), 1);
        assert_eq!(k.threads(&lisp()).await.unwrap().len(), n);
        assert_eq!(k.thread(&old.id).await.unwrap().posts.len(), 3);
        assert!(asked_about(&k, &url, &old.id));
    }
}

#[tokio::test]
async fn following_a_group_asks_about_that_group_alone() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    catch_up(&k).await;
    let math = group("sci.math");
    let keys = Keys::generate();
    let t = aged(thread(&math, "Sums", "Sums"), &keys, 9 * DAY);
    add(&relay, &[&t]).await;
    doorman.heard();
    for by_timer in [false, true] {
        k.subscribe(&math).unwrap();
        let opts = SyncOptions { by_timer, ..opts() };
        let report = k.catch_up_with(&opts).await.unwrap();
        assert_eq!(whole_groups(&report), [1]);
        assert_eq!(in_full(&doorman.heard()).0, ["#sci.math"]);
        assert_eq!(report.relays[0].only_whole, 0);
        assert_eq!(have(&k, &[&t]).await, [true]);

        // Followed again after a while, it is asked about in full again,
        // since no check named it.
        k.unsubscribe(&math).unwrap();
        check(&k).await;
        time_passes(&k, "#sci.math", 60);
        doorman.heard();
    }
}

#[tokio::test]
async fn a_new_relay_is_asked_about_everything() {
    let (_one, one_url, one_heard) = guarded().await;
    let (two, two_url, two_heard) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[one_url]).await;
    catch_up(&k).await;
    one_heard.heard();
    let t = aged(thread(&lisp(), "T", "T"), &Keys::generate(), 9 * DAY);
    add(&two, &[&t]).await;
    k.add_relay(&two_url).unwrap();
    let report = catch_up(&k).await;
    assert_eq!(whole_groups(&report), [0, 1]);
    let (groups, others) = in_full(&one_heard.heard());
    // Who wrote the thread, whom this relay wasn't asked about.
    assert_eq!((groups.len(), others), (0, 1));
    assert!(in_full(&two_heard.heard()).1 > 5);
    assert_eq!(have(&k, &[&t]).await, [true]);
}

/// People are asked about once a day, also when the groups are every hour.
#[tokio::test]
async fn everyone_trusted_is_asked_about_once_a_day() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let friend = Keys::generate();
    k.trust(friend.public_key()).await.unwrap();
    let hourly = SyncOptions {
        whole_after: Duration::from_secs(HOUR),
        by_timer: true,
        ..opts()
    };
    k.catch_up_with(&hourly).await.unwrap();
    // A profile that came too late for the checks.
    let profile = Metadata::new().name("friend");
    let profile = EventBuilder::new(Kind::Metadata, profile.as_json());
    add(&relay, &[&aged(profile, &friend, 30 * DAY)]).await;
    doorman.heard();

    let of_people = |heard: &[Filter]| {
        let about = heard.iter().skip(8).filter(|f| {
            let friend = friend.public_key();
            f.authors.as_ref().is_some_and(|a| a.contains(&friend))
        });
        about.count()
    };
    for (hours, groups, people) in [(1, 1, 0), (22, 1, 0), (1, 1, 2), (1, 1, 0)] {
        time_passes(&k, "%", hours * HOUR);
        let report = k.catch_up_with(&hourly).await.unwrap();
        assert_eq!(whole_groups(&report), [groups]);
        assert_eq!(of_people(&doorman.heard()), people, "after {hours} more");
    }
    let friend = k.profile(&friend.public_key()).await.unwrap();
    assert_eq!(friend.unwrap().name.as_deref(), Some("friend"));
}

/// A relay that answers so many questions in a while, and then none. Each
/// sync goes on with the groups it wasn't asked about yet.
#[tokio::test]
async fn a_strict_relay_gets_through_all_groups_in_a_few_syncs() {
    futures::future::join(strict(true), strict(false)).await;
}

async fn strict(by_timer: bool) {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = Kremvax::init(Paths::in_dir(dir.path()), &[url])
        .await
        .unwrap();
    let keys = Keys::generate();
    let groups: Vec<GroupName> = (0..30).map(|i| group(&format!("comp.g{i:02}"))).collect();
    for g in &groups {
        k.subscribe(g).unwrap();
        let t = aged(thread(g, "T", "T"), &keys, DAY);
        let r = aged(reply(&t, &t, "R", None, None).unwrap(), &keys, HOUR);
        add(&relay, &[&t, &r]).await;
    }
    let opts = SyncOptions { by_timer, ..opts() };
    let mut complete = Vec::new();
    for _ in 0..3 {
        doorman.allow(60);
        let report = k.catch_up_with(&opts).await.unwrap();
        let mut n = 0;
        for g in &groups {
            let threads = k.threads(g).await.unwrap();
            n += usize::from(threads.iter().any(|t| t.replies == 1));
        }
        complete.push(n);
        if n < 28 {
            let left = report.relays[0].waiting.unwrap();
            assert!(left.groups >= 30 - n && left.until.is_none(), "{left:?}");
        }
    }
    // 60 questions less the check's 8 are 13 groups. The next sync goes on
    // with the others, and then with the one that each was cut short with:
    // at once, or after an hour if a timer starts it.
    assert_eq!(complete[..2], [13, 26]);
    if by_timer {
        assert_eq!(complete[2], 28);
        doorman.allow(60);
        time_passes(&k, "%", HOUR);
    }
    let report = k.catch_up_with(&opts).await.unwrap();
    assert_eq!(report.relays[0].waiting, None);
}

/// One group that a relay always says "slow down" about doesn't keep it from
/// being asked about the others.
#[tokio::test]
async fn a_group_that_never_works_is_asked_about_last() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = Kremvax::init(Paths::in_dir(dir.path()), &[url])
        .await
        .unwrap();
    for name in ["comp.a", "comp.b", "comp.c"] {
        k.subscribe(&group(name)).unwrap();
        let t = aged(thread(&group(name), "T", "T"), &Keys::generate(), DAY);
        add(&relay, &[&t]).await;
    }
    doorman.refuse(MachineReadablePrefix::RateLimited, |f| {
        let groups = f.generic_tags.get(&SingleLetterTag::UPPERCASE_I);
        groups.is_some_and(|g| g.len() == 1 && g.contains("#comp.a"))
    });
    let report = catch_up(&k).await;
    assert_eq!(report.relays[0].waiting.unwrap().groups, 3);
    time_passes(&k, "%", 60);
    let report = catch_up(&k).await;
    assert_eq!(report.relays[0].waiting.unwrap().groups, 1);
    for name in ["comp.b", "comp.c"] {
        assert_eq!(k.threads(&group(name)).await.unwrap().len(), 1);
    }
}

/// What a relay doesn't answer stays due. A timer leaves it alone for an
/// hour, and the user doesn't have to wait.
#[tokio::test]
async fn what_was_refused_waits_an_hour_unless_the_user_asks() {
    let (_relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let t = k.post_thread(&lisp(), "T", "T").await.unwrap();
    doorman.refuse(MachineReadablePrefix::Restricted, for_replies);
    let asked_about = |heard: Vec<Filter>| {
        let id = t.id.to_hex();
        let replies = heard.iter().filter(|f| {
            let threads = f.generic_tags.get(&SingleLetterTag::UPPERCASE_E);
            threads.is_some_and(|ids| ids.contains(&id))
        });
        replies.count()
    };
    let waits = |report: &SyncReport| report.relays[0].waiting;
    let report = catch_up_by_timer(&k).await;
    assert_eq!(asked_about(doorman.heard()), 1);
    let waiting = waits(&report).unwrap();
    let Waiting {
        groups,
        you,
        people,
        until,
    } = waiting;
    assert_eq!((groups, you, people), (1, false, false));
    let wait = until.unwrap().as_secs() - Timestamp::now().as_secs();
    assert!((HOUR - 10..=HOUR).contains(&wait));

    time_passes(&k, "%", 40 * 60);
    let report = catch_up_by_timer(&k).await;
    assert_eq!(asked_about(doorman.heard()), 0);
    assert!(waits(&report).unwrap().until.is_some());
    time_passes(&k, "%", 20 * 60);
    catch_up_by_timer(&k).await;
    assert_eq!(asked_about(doorman.heard()), 1);
    for _ in 0..2 {
        let report = catch_up(&k).await;
        assert_eq!(asked_about(doorman.heard()), 1);
        assert_eq!(waits(&report).unwrap().until, None);
    }
    doorman.relent();
    let report = catch_up(&k).await;
    assert_eq!(asked_about(doorman.heard()), 1);
    assert_eq!(waits(&report), None);
    catch_up(&k).await;
    assert_eq!(doorman.asked(), 8);
}

/// After importing a key, the user can't change their profile until it was
/// fetched, so that doesn't wait, whoever starts the sync.
#[tokio::test]
async fn the_profile_of_an_imported_key_does_not_wait() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let keys = Keys::generate();
    let profile = Metadata::new().name("alice").about("Lisp since 1985.");
    let profile = EventBuilder::new(Kind::Metadata, profile.as_json());
    add(&relay, &[&aged(profile, &keys, DAY)]).await;
    let Ok(nsec) = keys.secret_key().to_bech32();
    let paths = Paths::in_dir(dir.path());
    let k = Kremvax::import(paths, &nsec, &[url]).await.unwrap();
    k.subscribe(&lisp()).unwrap();
    let change = ProfileUpdate {
        name: Some("alice2".into()),
        ..ProfileUpdate::default()
    };
    doorman.refuse(MachineReadablePrefix::RateLimited, everything);
    for _ in 0..2 {
        catch_up_by_timer(&k).await;
        assert!(matches!(
            k.set_profile(&change).await,
            Err(Error::OwnEventsNotFetched)
        ));
    }
    doorman.relent();
    catch_up_by_timer(&k).await;
    k.set_profile(&change).await.unwrap();
    let after = k.profile(&k.public_key()).await.unwrap().unwrap();
    assert_eq!(after.about.as_deref(), Some("Lisp since 1985."));
}

/// A whole sync by itself, as after importing a key, leaves no gap before
/// the first check.
#[tokio::test]
async fn checks_go_on_where_a_whole_sync_began() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    sync(&k).await;
    time_passes(&k, "%", 5 * HOUR);
    let t = aged(thread(&lisp(), "T", "T"), &Keys::generate(), 4 * HOUR);
    add(&relay, &[&t]).await;
    doorman.heard();
    let report = catch_up(&k).await;
    assert_eq!(whole_groups(&report), [0]);
    assert!(about(from(&doorman.heard()[0]), 5 * HOUR + MARGIN));
    assert_eq!(have(&k, &[&t]).await, [true]);
}

/// More than a check takes, from people the user doesn't know. Someone they
/// trust comes through, the other group isn't hidden, and the flood comes
/// once. Every group is then asked about, but for a timer once an hour.
#[tokio::test]
async fn a_flood_hides_nothing_and_comes_once() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let (friend, math) = (Keys::generate(), group("sci.math"));
    k.subscribe(&math).unwrap();
    k.trust(friend.public_key()).await.unwrap();
    let little = |by_timer| SyncOptions {
        max_checked: 25,
        by_timer,
        ..opts()
    };
    k.catch_up_with(&little(true)).await.unwrap();

    let spam = async |name: &str| {
        for n in 0..40 {
            let t = thread(&lisp(), &format!("{name} {n}"), "Buy!");
            add(&relay, &[&aged(t, &Keys::generate(), n)]).await;
        }
    };
    spam("One").await;
    let theirs = aged(thread(&lisp(), "Hello", "Hello"), &friend, 300);
    let hidden = aged(thread(&math, "Sums", "Sums"), &Keys::generate(), 290);
    add(&relay, &[&theirs, &hidden]).await;
    doorman.heard();
    // The groups were asked about a moment ago, so a timer waits.
    let report = k.catch_up_with(&little(true)).await.unwrap();
    assert_eq!(whole_groups(&report), [0]);
    assert!(report.relays[0].problems.iter().any(|p| p
        == "more than 25 posts and deletions at once: took the newest, and those of the people \
            you trust"));
    assert_eq!(have(&k, &[&theirs, &hidden]).await, [true, false]);
    let waiting = report.relays[0].waiting.unwrap();
    assert!(waiting.groups == 2 && waiting.until.is_some());

    // It doesn't come again, and the groups are due in an hour.
    let report = k.catch_up_with(&little(true)).await.unwrap();
    assert!(report.relays[0].problems.is_empty());
    assert!(
        report.relays[0].received < 15,
        "{}",
        report.relays[0].received
    );
    time_passes(&k, "#%", HOUR);
    let report = k.catch_up_with(&little(true)).await.unwrap();
    assert_eq!(whole_groups(&report), [2]);
    assert_eq!(have(&k, &[&hidden]).await, [true]);
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 41);

    // The user needn't wait.
    last_checked(&k, MARGIN);
    spam("Two").await;
    let report = k.catch_up_with(&little(false)).await.unwrap();
    assert_eq!(whole_groups(&report), [2]);
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 81);
    assert_eq!(report.relays[0].waiting, None);
}

/// A flood of likes of the user's own post is about the user, and no reason to
/// ask about the groups.
#[tokio::test]
async fn a_flood_about_the_user_asks_about_the_user() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    // In a group they don't follow.
    let mine = k.post_thread(&group("sci.math"), "M", "M").await.unwrap();
    catch_up(&k).await;
    for n in 0..40 {
        let l = aged(like(&mine, None, None), &Keys::generate(), n);
        add(&relay, &[&l]).await;
    }
    doorman.heard();
    let little = SyncOptions {
        max_checked: 25,
        ..opts()
    };
    let report = k.catch_up_with(&little).await.unwrap();
    assert_eq!(whole_groups(&report), [0]);
    assert_eq!(k.thread(&mine.id).await.unwrap().posts[0].likes.count, 40);
}
