//! What a listener hears while a sync runs, against what the sync reports
//! once it is over.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::unwilling::*;
use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::progress::{Asked, Step};
use kremvax_client::traffic::Question;
use kremvax_client::{GroupName, Kremvax, Listener, Progress, SyncOptions, SyncReport};
use nostr_sdk::prelude::*;

/// Sync, and return every step heard of.
async fn listen(k: &Kremvax) -> (SyncReport, Vec<Progress>) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let tell = heard.clone();
    let opts = SyncOptions {
        progress: Listener::new(move |p| tell.lock().unwrap().push(p)),
        ..opts()
    };
    let report = k.sync_with(&opts).await.unwrap();
    let heard = std::mem::take(&mut *heard.lock().unwrap());
    (report, heard)
}

/// The steps with one relay.
fn with(heard: &[Progress], relay: &RelayUrl) -> Vec<Step> {
    let theirs = heard.iter().filter(|p| &p.relay == relay);
    theirs.map(|p| p.step.clone()).collect()
}

/// Check that the steps of every relay are in order, and add up to what the
/// report says.
fn agree(report: &SyncReport, heard: &[Progress]) {
    for relay in &report.relays {
        let steps = with(heard, &relay.url);
        assert_eq!(steps[0], Step::Connecting);
        let Step::Connected { problem, .. } = &steps[1] else {
            panic!("not connected first: {:?}", steps[1]);
        };
        assert_eq!(problem.is_none(), relay.connected);
        if let Some(why) = problem {
            assert_eq!(&relay.problems, std::slice::from_ref(why));
            assert_eq!(steps.len(), 2, "nothing more with {}", relay.url);
            continue;
        }
        let (mut questions, mut sent, mut items) = (0, 0, 0);
        let (mut new, mut duplicates, mut waited) = (0, 0, Duration::ZERO);
        for (ix, step) in steps.iter().enumerate().skip(2) {
            let before = &steps[ix - 1];
            match step {
                Step::Connecting | Step::Connected { .. } => panic!("connected twice"),
                Step::Checking { .. } => panic!("a whole sync has no check"),
                Step::Asking(asked) => {
                    assert!(matches!(&steps[ix + 1], Step::Answered { asked: a, .. } if a == asked))
                }
                Step::Answered { took, items: n, .. } => {
                    assert!(matches!(before, Step::Asking(_)));
                    questions += 1;
                    items += n;
                    waited += *took;
                }
                Step::Stored {
                    new: n,
                    duplicates: d,
                } => {
                    assert!(n + d > 0);
                    new += n;
                    duplicates += d;
                }
                Step::Offering => assert!(matches!(&steps[ix + 1], Step::Offered { .. })),
                Step::Offered { took, .. } => {
                    assert!(matches!(before, Step::Offering));
                    sent += 1;
                    waited += *took;
                }
            }
        }
        let total = relay.traffic.total();
        assert_eq!((questions, items), (total.count, total.items));
        assert_eq!(sent, relay.traffic.sent.count);
        assert_eq!(waited, total.waited);
        assert_eq!((new, duplicates), (relay.new, relay.duplicates));
    }
    let took = report.took;
    assert!(took.connecting + took.waiting <= took.all, "{took:?}");
}

/// The groups asked about, in order, each once.
fn groups(steps: &[Step]) -> Vec<(String, usize, usize)> {
    let mut groups = Vec::new();
    for step in steps {
        if let Step::Asking(Asked { group: Some(g), .. }) = step {
            groups.push((g.name.to_string(), g.number, g.of));
        }
    }
    groups.dedup();
    groups
}

#[tokio::test]
async fn a_listener_hears_every_step() {
    let (one, two) = (
        MockRelay::run().await.unwrap(),
        MockRelay::run().await.unwrap(),
    );
    let (one, two) = (one.url().await, two.url().await);
    // A port nothing listens on.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let down = RelayUrl::parse(&format!("ws://127.0.0.1:{port}")).unwrap();
    let keys = Keys::generate();
    let t = aged(thread(&lisp(), "One", "One"), &keys, DAY);
    let r = aged(reply(&t, &t, "Two", None, None).unwrap(), &keys, HOUR);
    publish(&one, &[t.clone(), r]).await;
    publish(&two, &[t]).await;

    let dir = tempfile::tempdir().unwrap();
    let relays = [one.clone(), two.clone(), down];
    let k = person(&dir, "reader", &relays).await;
    k.subscribe(&GroupName::parse("sci.math").unwrap()).unwrap();
    k.post_thread(&lisp(), "Mine", "Mine").await.unwrap();

    // The profile and the post go to both relays at once, so the wait for
    // them is in the time of each, and once in the sum.
    let (report, heard) = listen(&k).await;
    agree(&report, &heard);
    let waited = |ix: usize| report.relays[ix].traffic.total().waited;
    let sent = report.relays[0].traffic.sent;
    assert_eq!(sent.count, 2);
    assert_eq!(sent.waited, report.relays[1].traffic.sent.waited);
    assert_eq!(report.took.waiting, waited(0) + waited(1) - sent.waited);

    for relay in [&one, &two] {
        let steps = with(&heard, relay);
        let lisp = ("comp.lang.lisp".to_string(), 1, 2);
        assert_eq!(groups(&steps), [lisp, ("sci.math".to_string(), 2, 2)]);
        // What isn't asked group by group names none.
        let to_you = |s: &&Step| matches!(s, Step::Asking(a) if a.question == Question::RepliesToYou && a.group.is_none());
        assert_eq!(steps.iter().filter(to_you).count(), 2);
    }

    // With nothing new and nothing to send.
    let (report, heard) = listen(&k).await;
    agree(&report, &heard);
    assert_eq!(report.new_events(), 0);
    assert!(!heard.iter().any(|p| p.step == Step::Offering));
}

/// A refusal is told with the question it was for, and a relay that wants
/// to be left alone isn't heard of again.
#[tokio::test]
async fn a_listener_hears_of_problems() {
    let (relay, url, doorman) = guarded().await;
    let t = aged(thread(&lisp(), "One", "One"), &Keys::generate(), DAY);
    add(&relay, &[&t]).await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", std::slice::from_ref(&url)).await;

    doorman.refuse(MachineReadablePrefix::Restricted, for_replies);
    let (report, heard) = listen(&k).await;
    agree(&report, &heard);
    let refused: Vec<(Question, String)> = with(&heard, &url)
        .into_iter()
        .filter_map(|step| match step {
            Step::Answered {
                asked,
                problem: Some(why),
                ..
            } => Some((asked.question, why)),
            _ => None,
        })
        .collect();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].0, Question::Replies);
    assert_eq!(report.relays[0].problems, [refused[0].1.clone()]);

    doorman.refuse(MachineReadablePrefix::RateLimited, for_replies);
    let (report, heard) = listen(&k).await;
    agree(&report, &heard);
    assert!(report.relays[0].cut_short);
    let last = with(&heard, &url).pop().unwrap();
    assert!(
        matches!(&last, Step::Answered { problem: Some(why), .. } if why.contains("slow down")),
        "{last:?}"
    );
}
