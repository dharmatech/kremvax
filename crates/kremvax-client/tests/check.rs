//! The short check: what it asks, all relays at the same time, and what
//! becomes of a question that a relay doesn't answer.

mod common;

use std::collections::BTreeSet;
use std::time::Duration;

use common::checking::*;
use common::unwilling::*;
use common::*;
use kremvax_client::asked::CheckQuestion;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::progress::Step;
use kremvax_client::traffic::Question;
use kremvax_client::{GroupName, Listener, SyncOptions};
use nostr_sdk::prelude::*;

#[tokio::test]
async fn it_asks_eight_questions() {
    let (_relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    k.subscribe(&GroupName::parse("sci.math").unwrap()).unwrap();
    let [friend, crank] = [Keys::generate(), Keys::generate()].map(|k| k.public_key());
    k.trust(friend).await.unwrap();
    k.distrust(crank).await.unwrap();
    // The first time, two more are about people the relay was never asked
    // about: see check_people.rs.
    check(&k).await;
    assert_eq!(doorman.asked(), 10);
    last_checked(&k, MARGIN);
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
    // They go out at the same time, and may arrive in any order.
    let asked: BTreeSet<String> = heard.iter().map(plain).collect();
    let expected = expected.iter().map(Filter::as_json).collect();
    assert_eq!(asked, expected);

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
    check(&k).await;
    doorman.heard();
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
    // Never more than eight at once: some relays take only 10.
    let (mut open, mut most) = (0, 0);
    for step in heard.iter().map(|p| &p.step) {
        match step {
            Step::Asking(_) => open += 1,
            Step::Answered { .. } => open -= 1,
            _ => {}
        }
        most = most.max(open);
    }
    assert_eq!((open, most), (0, 8));
    let named: usize = doorman
        .heard()
        .iter()
        .filter_map(|f| f.authors.as_ref().map(|a| a.len()))
        .sum();
    assert_eq!(named, 2 * 252);
}

/// Two relays that take their time are asked side by side, and each of them
/// everything together, so that the wait is for one answer and not for
/// sixteen. Each has a part of what is new: a like may come before the post it
/// is for.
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
    let by = Duration::from_millis(200);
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
    assert!(waited(0) >= by && waited(1) >= 2 * by);
    assert!(waited(0) < 4 * by && waited(1) < 8 * by, "{report:?}");
    assert_eq!(report.took.waiting, waited(0).max(waited(1)));
    assert!(report.took.connecting + report.took.waiting <= report.took.all);
    // All the questions are out before the first answer.
    let steps = heard.iter().map(|p| &p.step);
    let steps = steps.filter(|s| matches!(s, Step::Asking(_) | Step::Answered { .. }));
    let asked = steps.take_while(|s| matches!(s, Step::Asking(_)));
    assert_eq!(asked.count(), 16);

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
    for more in [1, 0] {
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
        // And one about the author of the thread, once it is here.
        assert_eq!(doorman.asked(), 8 + more);
        assert_eq!(have(&k, &[&t]).await, [true]);
        assert_eq!(k.thread(&t.id).await.unwrap().posts[0].likes.count, 0);
    }

    doorman.relent();
    check(&k).await;
    for filter in &doorman.heard()[..8] {
        let expected = if for_likes(filter) { 1_000 } else { MARGIN };
        assert!(about(from(filter), expected), "{filter:?}");
    }
    assert_eq!(k.thread(&t.id).await.unwrap().posts[0].likes.count, 1);
}

/// A relay that says "slow down" is asked nothing more. Its other answers, which
/// were on their way, count.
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

    // The question for likes by the names of groups.
    doorman.refuse(MachineReadablePrefix::RateLimited, |f| {
        f.kinds
            .as_ref()
            .is_some_and(|k| k.contains(&Kind::Reaction))
            && f.generic_tags.contains_key(&SingleLetterTag::LOWERCASE_T)
    });
    let report = check(&k).await;
    assert!(report.relays[0].cut_short && !report.relays[1].cut_short);
    // Only the other is asked who wrote the threads, too.
    assert_eq!((doorman.asked(), heard_by_good.asked()), (8, 9));
    assert_eq!(have(&k, &[&t, &elsewhere]).await, [true, true]);

    doorman.relent();
    check(&k).await;
    // They go out at the same time, and may arrive in any order.
    for filter in &doorman.heard()[..8] {
        let refused = filter.kinds.as_ref().unwrap().contains(&Kind::Reaction)
            && filter
                .generic_tags
                .contains_key(&SingleLetterTag::LOWERCASE_T);
        let expected = if refused { 1_000 } else { MARGIN };
        assert!(about(from(filter), expected), "{filter:?}");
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
    let asked = asked.load(std::sync::atomic::Ordering::SeqCst);
    assert!(asked <= 8, "and it was asked nothing more");
    assert!(k.threads(&lisp()).await.unwrap().len() <= 2);
    let report = check(&k).await;
    assert!(report.relays[0].problems.is_empty());
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 5);
}

/// Eight answers at once, as long as a check takes them, and a reader that is
/// held up, as by a terminal that has stopped. Nothing is lost.
#[tokio::test(flavor = "multi_thread")]
async fn long_answers_together_come_whole() {
    let (relay, url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let mine = k.post_thread(&lisp(), "Mine", "Mine").await.unwrap();
    check(&k).await;

    // Each of the replies and the likes answers two or three questions.
    let keys = Keys::generate();
    let mut all = Vec::new();
    for n in 0..430 {
        let r = reply(&mine, &mine, &format!("Re {n}"), None, None).unwrap();
        all.push(aged(r, &keys, 300 + n % 60));
        all.push(aged(
            like(&mine, Some(&lisp()), None),
            &Keys::generate(),
            n % 60,
        ));
    }
    for n in 0..60 {
        all.push(aged(thread(&lisp(), &format!("T{n}"), "x"), &keys, 400));
    }
    add(&relay, &all.iter().collect::<Vec<_>>()).await;

    let opts = SyncOptions {
        progress: Listener::new(|p| {
            if matches!(p.step, Step::Answered { .. }) {
                std::thread::sleep(Duration::from_millis(100));
            }
        }),
        // On a slow computer these take a while, and it isn't about that.
        timeout: Duration::from_secs(60),
        ..opts()
    };
    let report = k.short_check_with(&opts).await.unwrap();
    let said = &report.relays[0];
    assert!(said.problems.is_empty(), "{:?}", said.problems);
    let tally = said.traffic.asked[&Question::ShortCheck];
    // And once more where an answer may have been cut short.
    assert!(tally.items >= 3 * 430 + 2 * 430 + 2 * 60, "{tally:?}");
    assert_eq!(
        have(&k, &all.iter().collect::<Vec<_>>()).await,
        vec![true; all.len()]
    );
    assert_eq!(said.new, all.len());
}

/// What a listener hears adds up to what the report says.
#[tokio::test]
async fn a_listener_hears_every_question_and_its_answer() {
    let (relay, url, doorman) = guarded().await;
    let (_, other, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url, other]).await;
    check(&k).await;
    let t = aged(thread(&lisp(), "One", "One"), &Keys::generate(), 60);
    add(&relay, &[&t]).await;
    for refused in [false, true] {
        if refused {
            doorman.refuse(MachineReadablePrefix::Restricted, for_groups);
        }
        let (report, heard) = listen(&k).await;
        for relay in &report.relays {
            let steps: Vec<&Step> = heard
                .iter()
                .filter(|p| p.relay == relay.url)
                .map(|p| &p.step)
                .collect();
            let begun = steps
                .iter()
                .position(|s| matches!(s, Step::Checking { .. }));
            assert_eq!(steps[begun.unwrap()], &Step::Checking { questions: 8 });
            let mut open = Vec::new();
            let (mut questions, mut items, mut problems) = (0, 0, 0);
            for step in steps {
                match step {
                    Step::Asking(asked) => open.push(asked),
                    Step::Answered {
                        asked,
                        items: n,
                        problem,
                        ..
                    } => {
                        let ix = open.iter().position(|a| a == &asked);
                        open.remove(ix.expect("asked before"));
                        questions += 1;
                        items += n;
                        problems += usize::from(problem.is_some());
                    }
                    _ => {}
                }
            }
            let total = relay.traffic.total();
            assert!(open.is_empty());
            assert_eq!((questions, items), (total.count, total.items));
            assert_eq!(problems, total.failed);
            assert_eq!(problems, relay.problems.len());
        }
        let took = report.took;
        assert!(took.connecting + took.waiting <= took.all, "{took:?}");
    }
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
