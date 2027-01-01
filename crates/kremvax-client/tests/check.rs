//! The short check: what it asks, all relays at the same time, and what
//! becomes of a question that a relay doesn't answer.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::unwilling::*;
use common::*;
use kremvax_client::asked::CheckQuestion;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::progress::Step;
use kremvax_client::traffic::Question;
use kremvax_client::{GroupName, Kremvax, Listener, Progress, SyncOptions, SyncReport};
use nostr_sdk::prelude::*;
use rusqlite::{Connection, params};

const MARGIN: u64 = 10 * 60;

async fn check(k: &Kremvax) -> SyncReport {
    k.short_check_with(&opts()).await.unwrap()
}

/// Check, and return every step heard of.
async fn listen(k: &Kremvax) -> (SyncReport, Vec<Progress>) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let tell = heard.clone();
    let opts = SyncOptions {
        progress: Listener::new(move |p| tell.lock().unwrap().push(p)),
        ..opts()
    };
    let report = k.short_check_with(&opts).await.unwrap();
    let heard = std::mem::take(&mut *heard.lock().unwrap());
    (report, heard)
}

/// As if the last check had been `secs` ago: every question is asked from
/// then on.
fn last_checked(k: &Kremvax, secs: u64) {
    let conn = Connection::open(k.paths().state_db()).unwrap();
    let at = Timestamp::now().as_secs() - secs;
    conn.execute(
        "UPDATE asked SET at = ?1 WHERE what LIKE 'check %'",
        params![at as i64],
    )
    .unwrap();
}

/// How many seconds before now a question asked from.
fn from(filter: &Filter) -> u64 {
    Timestamp::now().as_secs() - filter.since.unwrap().as_secs()
}

/// Within a few seconds of the time expected, for a slow computer.
fn about(secs: u64, expected: u64) -> bool {
    (expected..expected + 10).contains(&secs)
}

async fn have(k: &Kremvax, events: &[&Event]) -> Vec<bool> {
    let mut out = Vec::new();
    for event in events {
        out.push(k.resolve(&event.id.to_hex()[..16]).await.is_ok());
    }
    out
}

#[tokio::test]
async fn it_asks_eight_questions() {
    let (_relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    k.subscribe(&GroupName::parse("sci.math").unwrap()).unwrap();
    let [friend, crank] = [Keys::generate(), Keys::generate()].map(|k| k.public_key());
    k.trust(friend).await.unwrap();
    k.distrust(crank).await.unwrap();
    let report = check(&k).await;
    assert!(report.relays[0].problems.is_empty());

    let heard = doorman.heard();
    assert_eq!(heard.len(), 8);
    let me = k.public_key();
    let (from, to) = (heard[0].since.unwrap(), heard[0].until.unwrap());
    assert!(about(Timestamp::now().as_secs() - from.as_secs(), MARGIN));
    assert!(to > Timestamp::now(), "a clock may be a little fast");
    let plain = |f: &Filter| {
        assert!(f.since.unwrap() == from && f.limit == Some(500));
        let f = f.clone().remove_since().remove_until().remove_limit();
        f.as_json()
    };
    let comments = || Filter::new().kind(Kind::Comment);
    let likes = || Filter::new().kind(Kind::Reaction);
    let names = ["comp.lang.lisp", "sci.math"];
    let set = Filter::new()
        .kind(Kind::FollowSet)
        .identifier("kremvax-trust");
    let expected = [
        comments().custom_tag(SingleLetterTag::LOWERCASE_P, me.to_hex()),
        comments().custom_tag(SingleLetterTag::UPPERCASE_P, me.to_hex()),
        likes()
            .custom_tag(SingleLetterTag::LOWERCASE_P, me.to_hex())
            .custom_tag(SingleLetterTag::LOWERCASE_K, "1111"),
        comments().kind(Kind::EventDeletion).hashtags(names),
        likes().hashtags(names),
        comments().custom_tags(
            SingleLetterTag::UPPERCASE_I,
            names.map(|name| format!("#{name}")),
        ),
        set.authors([me, friend]),
        Filter::new()
            .kind(Kind::Metadata)
            .authors([me, friend, crank]),
    ];
    for (asked, expected) in heard.iter().zip(&expected) {
        assert_eq!(plain(asked), expected.as_json());
    }

    // In the statistics, they are one kind.
    let traffic = &report.relays[0].traffic;
    assert_eq!(
        traffic.asked.keys().collect::<Vec<_>>(),
        [&Question::ShortCheck]
    );
    assert_eq!(traffic.total().count, 8);
}

#[tokio::test]
async fn without_groups_five_are_left() {
    let (_relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    k.unsubscribe(&lisp()).unwrap();
    check(&k).await;
    assert_eq!(doorman.asked(), 5);
}

/// A question names 200 people at most. What is left comes after one of each
/// kind.
#[tokio::test]
async fn many_people_take_more_questions() {
    let (_relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let keys = Keys::generate();
    let mut friends: Vec<PublicKey> = vec![keys.public_key()];
    friends.extend((0..250).map(|_| Keys::generate().public_key()));
    for friend in &friends {
        k.trust(*friend).await.unwrap();
    }
    let (_, heard) = listen(&k).await;
    let asked: Vec<CheckQuestion> = heard
        .iter()
        .filter_map(|p| match &p.step {
            Step::Asking(asked) => asked.check,
            _ => None,
        })
        .collect();
    let mut expected = CheckQuestion::ALL.to_vec();
    expected.extend([CheckQuestion::TrustLists, CheckQuestion::Profiles]);
    assert_eq!(asked, expected);
    let named: usize = doorman
        .heard()
        .iter()
        .filter_map(|f| f.authors.as_ref().map(|a| a.len()))
        .sum();
    assert_eq!(named, 2 * 252);
}

/// Two relays that take their time are asked side by side, and each has a
/// part of what is new: a like may come before the post it is for.
#[tokio::test]
async fn slow_relays_are_asked_at_the_same_time() {
    let (one, two) = (
        MockRelay::run().await.unwrap(),
        MockRelay::run().await.unwrap(),
    );
    let keys = Keys::generate();
    let t = aged(thread(&lisp(), "One", "One"), &keys, 60);
    let r = aged(reply(&t, &t, "Two", None, None).unwrap(), &keys, 50);
    let l = aged(like(&r, Some(&lisp()), None), &Keys::generate(), 40);
    for event in [&l, &r] {
        one.add_event(event.clone()).await.unwrap();
    }
    two.add_event(t.clone()).await.unwrap();
    let by = Duration::from_millis(60);
    let relays = [
        late(&one.url().await, by).await,
        late(&two.url().await, 2 * by).await,
    ];
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &relays).await;
    // Its profile, sent before, isn't what this is about.
    sync(&person(&dir, "other", &relays).await).await;
    check(&k).await;
    last_checked(&k, MARGIN);

    let (report, heard) = listen(&k).await;
    assert!(report.relays.iter().all(|r| r.problems.is_empty()));
    let waited = |ix: usize| report.relays[ix].traffic.total().waited;
    assert!(waited(0) >= 8 * by && waited(1) >= 16 * by);
    assert_eq!(report.took.waiting, waited(0).max(waited(1)));
    assert!(report.took.connecting + report.took.waiting <= report.took.all);
    // While the second was busy with its first question, the first was asked.
    let asking: Vec<&RelayUrl> = heard
        .iter()
        .filter(|p| matches!(p.step, Step::Asking(_)))
        .map(|p| &p.relay)
        .collect();
    assert_eq!(asking.len(), 16);
    assert_ne!(asking[0], asking[1]);

    let view = k.thread(&t.id).await.unwrap();
    assert_eq!(view.posts.len(), 2);
    assert_eq!(view.posts[1].likes.count, 1);
}

/// A question that one relay refuses is asked from the same time at the next
/// check. The others go on, and so do the other relays.
#[tokio::test]
async fn a_refused_question_does_not_hold_back_the_others() {
    let (relay, url, doorman) = guarded().await;
    let other = MockRelay::run().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url, other.url().await]).await;
    fn for_likes(f: &Filter) -> bool {
        f.kinds
            .as_ref()
            .is_some_and(|k| k.contains(&Kind::Reaction))
            && f.generic_tags.contains_key(&SingleLetterTag::LOWERCASE_T)
    }
    let keys = Keys::generate();
    let t = aged(thread(&lisp(), "One", "One"), &keys, 900);
    let l = aged(like(&t, Some(&lisp()), None), &Keys::generate(), 850);
    add(&relay, &[&t, &l]).await;

    // Also if it is refused the first time it is asked.
    for _ in 0..2 {
        doorman.refuse(MachineReadablePrefix::Restricted, for_likes);
        check(&k).await;
        last_checked(&k, 1_000);
        doorman.heard();
        let report = check(&k).await;
        assert_eq!(
            report.relays[0].problems,
            ["refused a question (restricted: not now); it will be asked again"]
        );
        assert!(report.relays[1].problems.is_empty());
        assert_eq!(doorman.asked(), 8);
        assert_eq!(have(&k, &[&t]).await, [true]);
        assert_eq!(k.thread(&t.id).await.unwrap().posts[0].likes.count, 0);
    }

    doorman.relent();
    check(&k).await;
    for filter in doorman.heard() {
        let expected = if for_likes(&filter) { 1_000 } else { MARGIN };
        assert!(about(from(&filter), expected), "{filter:?}");
    }
    assert_eq!(k.thread(&t.id).await.unwrap().posts[0].likes.count, 1);
}

/// A relay that says "slow down" is asked nothing more. What it answered
/// before counts.
#[tokio::test]
async fn slow_down_ends_the_check_with_that_relay_alone() {
    let (relay, url, doorman) = guarded().await;
    let (good, good_url, heard_by_good) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url, good_url]).await;
    check(&k).await;
    last_checked(&k, 1_000);
    let t = aged(thread(&lisp(), "One", "One"), &Keys::generate(), 900);
    let elsewhere = aged(thread(&lisp(), "Two", "Two"), &Keys::generate(), 900);
    add(&relay, &[&t]).await;
    add(&good, &[&elsewhere]).await;
    doorman.heard();
    heard_by_good.heard();

    // The fifth question, for likes by the names of groups.
    doorman.refuse(MachineReadablePrefix::RateLimited, |f| {
        f.kinds
            .as_ref()
            .is_some_and(|k| k.contains(&Kind::Reaction))
            && f.generic_tags.contains_key(&SingleLetterTag::LOWERCASE_T)
    });
    let report = check(&k).await;
    assert!(report.relays[0].cut_short && !report.relays[1].cut_short);
    assert_eq!((doorman.asked(), heard_by_good.asked()), (5, 8));
    assert_eq!(have(&k, &[&t, &elsewhere]).await, [true, true]);

    doorman.relent();
    check(&k).await;
    let heard = doorman.heard();
    assert_eq!(heard.len(), 8);
    for (ix, filter) in heard.iter().enumerate() {
        let expected = if ix < 4 { MARGIN } else { 1_000 };
        assert!(about(from(filter), expected), "{ix}: {filter:?}");
    }
}

/// When a relay hangs up in the middle of an answer, what came is kept, and
/// the rest comes at the next check.
#[tokio::test]
async fn hanging_up_loses_nothing() {
    let relay = MockRelay::run().await.unwrap();
    let keys = Keys::generate();
    let mut threads = Vec::new();
    for n in 1..=5 {
        let t = aged(thread(&lisp(), &format!("T{n}"), "x"), &keys, n * 60);
        relay.add_event(t.clone()).await.unwrap();
        threads.push(t);
    }
    let (url, asked) = cut_after(&relay.url().await, 2).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let report = check(&k).await;
    assert_eq!(
        report.relays[0].problems,
        ["hung up before it was done; the rest will be asked for next time"]
    );
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 4);
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 2);
    let report = check(&k).await;
    assert!(report.relays[0].problems.is_empty());
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 5);
}

/// The window runs it on threads of its own.
#[tokio::test]
async fn it_can_run_on_any_thread() {
    fn any_thread<T: Send>(_: T) {}
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[]).await;
    let opts = opts();
    any_thread(k.short_check_with(&opts));
}
