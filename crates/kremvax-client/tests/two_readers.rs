//! Two readers with the same key and the same relays: one makes whole syncs
//! only, and the other short checks, or catches up. What each finds, case by
//! case (`docs/design/short-check.md`, section 10).

mod common;

use std::time::Duration;

use common::checking::*;
use common::unwilling::*;
use common::*;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::{GroupName, Kremvax, Paths, SyncOptions, SyncReport};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

fn group(name: &str) -> GroupName {
    GroupName::parse(name).unwrap()
}

fn lang() -> GroupName {
    group("comp.lang")
}

fn math() -> GroupName {
    group("sci.math")
}

fn answer(thread: &Event, parent: &Event, body: &str) -> EventBuilder {
    reply(thread, parent, body, None, None).unwrap()
}

/// As a client writes it that doesn't know of groups: no `t` tags.
fn untagged(event: EventBuilder, keys: &Keys, secs_ago: u64) -> Event {
    let signed = aged(event, keys, secs_ago);
    let tags = signed.tags.iter().filter(|t| t.kind() != "t").cloned();
    let plain = EventBuilder::new(signed.kind, signed.content.clone()).tags(tags);
    aged(plain, keys, secs_ago)
}

fn delete(event: &Event, group: Option<&GroupName>) -> EventBuilder {
    let names = group.map(|g| Tag::hashtag(g.as_str()));
    EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::parse(["e", &event.id.to_hex()]).unwrap())
        .tags(names)
}

/// Whole syncs here don't take threads older than five days.
fn few() -> SyncOptions {
    SyncOptions {
        threads_at_once: 1,
        first_window: Duration::from_secs(5 * DAY),
        ..opts()
    }
}

async fn whole(k: &Kremvax) -> SyncReport {
    k.sync_with(&few()).await.unwrap()
}

struct Readers {
    me: Keys,
    checks: Kremvax,
    whole: Kremvax,
}

/// The two, who follow comp.lang and sci.math and have synced.
async fn readers(dir: &TempDir, relays: &[RelayUrl]) -> Readers {
    let me = Keys::generate();
    let Ok(nsec) = me.secret_key().to_bech32();
    let home = async |name: &str| {
        let paths = Paths::in_dir(dir.path().join(name));
        let k = Kremvax::import(paths, &nsec, relays).await.unwrap();
        for group in [lang(), math()] {
            k.subscribe(&group).unwrap();
        }
        whole(&k).await;
        k
    };
    let (checks, whole) = (home("checks").await, home("whole").await);
    Readers { me, checks, whole }
}

/// Everything a reader shows: the threads of each group with their posts,
/// whether each was deleted, and how many like it.
async fn shows(k: &Kremvax) -> Vec<String> {
    let mut out = Vec::new();
    for group in k.subscriptions().unwrap() {
        for thread in k.threads(&group).await.unwrap() {
            for post in k.thread(&thread.id).await.unwrap().posts {
                let body = post.body.as_deref().unwrap_or("(deleted)");
                out.push(format!(
                    "{group}: {} {body}, {}",
                    post.prefix, post.likes.count
                ));
            }
        }
    }
    out.sort();
    out
}

/// What happened, and who finds it: a check, and a whole sync.
struct Case {
    what: &'static str,
    event: Event,
    check: bool,
    whole: bool,
}

#[tokio::test]
async fn what_each_of_them_finds() {
    let relay = MockRelay::run().await.unwrap();
    let url = relay.url().await;
    let [author, fan] = [Keys::generate(), Keys::generate()];

    // Before.
    let t = aged(thread(&lang(), "T", "T"), &author, DAY);
    let r = aged(answer(&t, &t, "R"), &author, DAY - 60);
    let r2 = aged(answer(&t, &t, "R2"), &author, DAY - 120);
    let l = aged(like(&t, Some(&lang()), None), &fan, DAY - 180);
    let quiet = aged(thread(&math(), "Quiet", "Quiet"), &author, 2 * DAY);
    let old = aged(thread(&lang(), "Old", "Old"), &author, 60 * DAY);
    for event in [&t, &r, &r2, &l, &quiet, &old] {
        relay.add_event(event.clone()).await.unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let both = readers(&dir, std::slice::from_ref(&url)).await;
    // The user's own posts: one in a group they follow, and one below it.
    let mine = aged(answer(&t, &t, "Mine"), &both.me, HOUR);
    let below = aged(thread(&lisp(), "Below", "Below"), &both.me, HOUR);
    let l_mine = aged(like(&below, None, None), &fan, HOUR - 60);
    let asks = aged(answer(&below, &below, "Asks"), &author, HOUR - 120);
    for event in [&mine, &below, &l_mine, &asks] {
        relay.add_event(event.clone()).await.unwrap();
    }
    for k in [&both.checks, &both.whole] {
        whole(k).await;
        assert_eq!(
            have(k, &[&t, &r, &r2, &l, &quiet, &mine, &below, &l_mine, &asks]).await,
            [true; 9]
        );
        assert_eq!(have(k, &[&old]).await, [false]);
    }

    // And since then.
    let case = |what, event, check, whole| Case {
        what,
        event,
        check,
        whole,
    };
    let new = aged(thread(&lang(), "New", "New"), &author, 90);
    let bare = Tag::parse(["I", "#comp.lang"]).unwrap();
    let bare = EventBuilder::new(Kind::Comment, "Bare").tag(bare);
    let cases = [
        case("a thread", new.clone(), true, true),
        case(
            "a reply",
            aged(answer(&t, &r, "Yes"), &author, 80),
            true,
            true,
        ),
        case(
            "a like",
            aged(like(&new, Some(&lang()), None), &fan, 70),
            true,
            true,
        ),
        case(
            "a like taken back",
            aged(delete(&l, Some(&lang())), &fan, 60),
            true,
            true,
        ),
        case(
            "a deleted post",
            aged(delete(&r, Some(&lang())), &author, 60),
            true,
            true,
        ),
        case(
            "a thread from another client",
            aged(bare, &author, 50),
            true,
            true,
        ),
        case(
            "a like of the user's post from another client",
            aged(like(&below, None, None), &author, 50),
            true,
            true,
        ),
        case(
            "a reply that doesn't name the group",
            untagged(answer(&t, &r2, "Hm"), &author, 40),
            false,
            true,
        ),
        case(
            "the same, to the user",
            untagged(answer(&t, &mine, "Hm, you"), &author, 40),
            true,
            true,
        ),
        case(
            "a reply to the user in a group below",
            aged(answer(&below, &below, "You"), &author, 40),
            true,
            true,
        ),
        case(
            "a like without tags",
            aged(like(&r2, None, None), &fan, 30),
            false,
            true,
        ),
        case(
            "a deletion request without tags",
            aged(delete(&r2, None), &author, 30),
            false,
            true,
        ),
        case(
            "a like of the user's post taken back, in a group below",
            aged(delete(&l_mine, Some(&lisp())), &fan, 30),
            false,
            true,
        ),
        case(
            "a post that arrived an hour late",
            aged(thread(&math(), "Late", "Late"), &author, HOUR),
            false,
            true,
        ),
        case(
            "a reply in an old thread that isn't here",
            aged(answer(&old, &old, "Alive"), &author, 20),
            true,
            false,
        ),
    ];
    for case in &cases {
        relay.add_event(case.event.clone()).await.unwrap();
    }
    check(&both.checks).await;
    whole(&both.whole).await;
    let found = async |k: &Kremvax| {
        let mut found = Vec::new();
        for case in &cases {
            if have(k, &[&case.event]).await == [true] {
                found.push(case.what);
            }
        }
        found
    };
    let expected = |picks: fn(&Case) -> bool| -> Vec<&str> {
        cases.iter().filter(|c| picks(c)).map(|c| c.what).collect()
    };
    assert_eq!(found(&both.checks).await, expected(|c| c.check));
    assert_eq!(found(&both.whole).await, expected(|c| c.whole));

    // One whole sync finds the rest, and then only the old thread is left
    // that the other doesn't have.
    whole(&both.checks).await;
    assert_eq!(found(&both.checks).await, expected(|_| true));
    let mut shown = shows(&both.checks).await;
    shown.retain(|line| !line.contains("Old") && !line.contains("Alive"));
    assert_eq!(shown, shows(&both.whole).await);
    // Catching up with everything due is a check and a whole sync.
    let everything = SyncOptions {
        whole_after: Duration::ZERO,
        ..few()
    };
    both.whole.catch_up_with(&everything).await.unwrap();
    assert_eq!(shows(&both.checks).await, shows(&both.whole).await);
}

/// Threads in `group`, and answers and likes of them, written in the last
/// minutes.
fn chatter(group: &GroupName, n: u64, keys: &Keys) -> Vec<Event> {
    let mut out = Vec::new();
    for i in 0..n {
        let t = thread(group, &format!("{group} {i}"), &format!("{group} {i}"));
        let t = aged(t, keys, 300 - i);
        out.push(aged(answer(&t, &t, &format!("Re {i}")), keys, 200 - i));
        out.push(aged(
            like(&t, Some(group), None),
            &Keys::generate(),
            100 - i,
        ));
        out.push(t);
    }
    out
}

/// What is in the way of a good answer.
enum Trouble {
    None,
    /// The relay refuses these questions, with this reason, at first.
    Refuses(MachineReadablePrefix, Refuses),
    /// The first connection is lost after so many items.
    HangsUp(usize),
    /// A check takes so many items.
    Flood(usize),
}

/// The same things happen on the same relays. However much stands in the
/// way, catching up shows the same as whole syncs do, once the relays answer.
async fn same_in_the_end(trouble: Trouble, parts: usize, posts: u64) {
    let mut relays = Vec::new();
    for _ in 0..parts {
        relays.push(guarded().await);
    }
    let mut urls: Vec<RelayUrl> = relays.iter().map(|(_, url, _)| url.clone()).collect();
    let dir = tempfile::tempdir().unwrap();
    let both = readers(&dir, &urls).await;
    catch_up(&both.checks).await;

    let keys = Keys::generate();
    let mut events = chatter(&lang(), posts, &keys);
    events.extend(chatter(&math(), 4, &Keys::generate()));
    // Each relay has a part: a like may be on another than its post.
    for (ix, event) in events.iter().enumerate() {
        add(&relays[ix % parts].0, &[event]).await;
    }
    let mut opts = opts();
    let mut syncs = 1;
    match trouble {
        Trouble::None => {}
        Trouble::Refuses(why, which) => {
            relays[0].2.refuse(why, which);
            syncs = 2;
        }
        Trouble::HangsUp(after) => {
            urls[0] = cut_after(&urls[0], after).await.0;
            both.checks.remove_relay(&relays[0].1).unwrap();
            both.checks.add_relay(&urls[0]).unwrap();
            syncs = 2;
        }
        Trouble::Flood(most) => opts.max_checked = most,
    }
    for sync in 1..=syncs {
        let report = both.checks.catch_up_with(&opts).await.unwrap();
        let problems = report.relays.iter().any(|r| !r.problems.is_empty());
        let expected = sync < syncs || opts.max_checked < 500;
        assert_eq!(problems, expected, "{:?}", report.relays);
        relays[0].2.relent();
    }
    whole(&both.whole).await;
    // What one relay has of a thread, another may only tell once it is known.
    whole(&both.whole).await;
    let (ours, theirs) = (shows(&both.checks).await, shows(&both.whole).await);
    assert_eq!(theirs.len(), 2 * (posts as usize + 4));
    assert_eq!(ours, theirs);
}

#[tokio::test]
async fn three_relays_that_each_have_a_part() {
    same_in_the_end(Trouble::None, 3, 6).await;
}

#[tokio::test]
async fn a_relay_that_refuses_one_of_the_questions() {
    let refusals: [Refuses; 4] = [
        |f| f.generic_tags.contains_key(&SingleLetterTag::LOWERCASE_T),
        |f| {
            f.kinds
                .as_ref()
                .is_some_and(|k| k.contains(&Kind::Reaction))
        },
        for_groups,
        everything,
    ];
    futures::future::join_all(refusals.map(|which| {
        let why = MachineReadablePrefix::Restricted;
        same_in_the_end(Trouble::Refuses(why, which), 1, 4)
    }))
    .await;
}

#[tokio::test]
async fn a_relay_that_says_slow_down() {
    let refusals: [Refuses; 3] = [
        |f| {
            f.kinds
                .as_ref()
                .is_some_and(|k| k.contains(&Kind::Reaction))
        },
        for_groups,
        everything,
    ];
    futures::future::join_all(refusals.map(|which| {
        let why = MachineReadablePrefix::RateLimited;
        same_in_the_end(Trouble::Refuses(why, which), 2, 4)
    }))
    .await;
}

#[tokio::test]
async fn a_relay_that_hangs_up_after_a_few_items() {
    let after = [0, 1, 7, 20];
    futures::future::join_all(after.map(|n| same_in_the_end(Trouble::HangsUp(n), 1, 6))).await;
}

/// Posts and likes, more than a check takes.
#[tokio::test]
async fn a_flood() {
    let cases = [(1, 40), (2, 40)];
    futures::future::join_all(
        cases.map(|(parts, posts)| same_in_the_end(Trouble::Flood(25), parts, posts)),
    )
    .await;
}

/// The window and a terminal may sync at the same time.
#[tokio::test]
async fn two_programs_at_once() {
    for whole_syncs in [false, true] {
        let (relay, url, _) = guarded().await;
        let dir = tempfile::tempdir().unwrap();
        let both = readers(&dir, std::slice::from_ref(&url)).await;
        let events = chatter(&lang(), 20, &Keys::generate());
        add(&relay, &events.iter().collect::<Vec<_>>()).await;
        let one = both.checks;
        let two = Kremvax::open(one.paths().clone()).await.unwrap();
        let sync = async |k: &Kremvax| {
            if whole_syncs {
                whole(k).await
            } else {
                catch_up(k).await
            }
        };
        let (a, b) = tokio::join!(sync(&one), sync(&two));
        assert!(a.relays[0].problems.is_empty() && b.relays[0].problems.is_empty());
        let new = a.relays[0].new + b.relays[0].new;
        assert_eq!(new, events.len(), "each item once");
        whole(&both.whole).await;
        assert_eq!(shows(&one).await, shows(&both.whole).await);
    }
}
