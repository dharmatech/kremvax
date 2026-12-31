//! Sending posts to relays on this machine, among them a scripted one that
//! refuses, hangs up and stays silent.

mod common;

use std::collections::HashSet;
use std::time::Duration;

use common::*;
use kremvax_core::{reply, thread};
use kremvax_relays::ask::Failure;
use kremvax_relays::local::{Local, Result};
use kremvax_relays::report;
use kremvax_relays::results::Results;
use kremvax_relays::send::{self, Books, Pace, Taken};
use nostr_sdk::prelude::*;

/// 2 at once, and then one every fifth of a second.
const PACE: Pace = Pace {
    at_once: 2,
    every: Duration::from_millis(200),
};

/// Books in memory.
#[derive(Default)]
struct Notes {
    rested_at: u64,
    taken: Vec<(EventId, Taken)>,
    unwanted: HashSet<EventId>,
    waits: usize,
}

impl Books for Notes {
    fn wanted(&mut self, event: &Event) -> Result<bool> {
        Ok(!self.unwanted.contains(&event.id))
    }
    fn rested_at(&mut self) -> Result<u64> {
        Ok(self.rested_at)
    }
    fn set_rested_at(&mut self, at: u64) -> Result<()> {
        self.rested_at = at;
        Ok(())
    }
    fn waiting(&mut self, _: Duration) {
        self.waits += 1;
    }
    fn taken(&mut self, event: &Event, taken: Taken) -> Result<()> {
        self.taken.push((event.id, taken));
        Ok(())
    }
}

async fn send_all(
    url: &RelayUrl,
    events: &[Event],
    notes: &mut Notes,
) -> std::result::Result<(), Failure> {
    send::send(url, events, PACE, &waits(), notes)
        .await
        .unwrap()
}

#[tokio::test]
async fn posts_go_one_at_a_time_in_order_and_slowly() {
    let events = threads(&Keys::generate(), 5);
    let (url, seen) = scripted(Script::default()).await;
    let mut notes = Notes::default();
    send_all(&url, &events, &mut notes).await.unwrap();
    let sent: Vec<EventId> = notes.taken.iter().map(|(id, _)| *id).collect();
    assert_eq!(sent, events.iter().map(|e| e.id).collect::<Vec<_>>());
    assert!(notes.taken.iter().all(|(_, t)| *t == Taken::New));
    // Two at once, then three with a wait before each.
    assert_eq!(notes.waits, 3);
    let got = received(&seen, "EVENT");
    assert_eq!(got.len(), 5);
    let gap = |a: usize, b: usize| (got[b].0 - got[a].0).as_millis();
    assert!(gap(0, 1) < 150, "{}", gap(0, 1));
    for (a, b) in [(2, 3), (3, 4)] {
        assert!((150..600).contains(&gap(a, b)), "{}", gap(a, b));
    }
    // Starting again at once doesn't start with two at once.
    let more = threads(&Keys::generate(), 1);
    send_all(&url, &more, &mut notes).await.unwrap();
    assert_eq!(notes.waits, 4);
}

#[tokio::test]
async fn it_stops_at_the_first_refusal() {
    let events = threads(&Keys::generate(), 5);
    for wait in [None, Some("1000")] {
        let (url, seen) = scripted(Script {
            takes: Some(3),
            then: Then::Refuse("rate-limited: slow down, please", wait),
            ..Script::default()
        })
        .await;
        let mut notes = Notes::default();
        let result = send_all(&url, &events, &mut notes).await;
        assert!(
            matches!(&result, Err(Failure::Refused(why)) if why.contains("slow down")),
            "{wait:?}: {result:?}"
        );
        assert_eq!(notes.taken.len(), 3);
        assert_eq!(count(&seen, "EVENT"), 4);
        // The next one has to wait longer than between two posts.
        let now = send::now_ms();
        assert!(PACE.next(notes.rested_at, now) > now + 400);
    }
}

#[tokio::test]
async fn it_stops_when_no_answer_comes() {
    let events = threads(&Keys::generate(), 4);
    for (then, hung_up) in [(Then::HangUp, true), (Then::SayNothing, false)] {
        let (url, seen) = scripted(Script {
            takes: Some(1),
            then,
            ..Script::default()
        })
        .await;
        let mut notes = Notes::default();
        let result = send_all(&url, &events, &mut notes).await;
        match result {
            Err(Failure::NotReached(_)) => assert!(hung_up),
            Err(Failure::Unfinished(_)) => assert!(!hung_up),
            other => panic!("{other:?}"),
        }
        assert_eq!(notes.taken.len(), 1);
        assert_eq!(count(&seen, "EVENT"), 2);
        let now = send::now_ms();
        assert!(PACE.next(notes.rested_at, now) > now + 400);
    }
}

#[tokio::test]
async fn a_quiet_connection_that_closed_is_opened_again() {
    let events = threads(&Keys::generate(), 4);
    let (url, seen) = scripted(Script {
        closes: true,
        ..Script::default()
    })
    .await;
    // Every post after a wait, so that the closing is noticed.
    let mut notes = Notes {
        rested_at: send::now_ms() + 200,
        ..Notes::default()
    };
    send_all(&url, &events, &mut notes).await.unwrap();
    assert_eq!(notes.taken.len(), 4);
    assert_eq!(count(&seen, "EVENT"), 4);
}

#[tokio::test]
async fn posts_it_has_count_and_unwanted_ones_stay_here() {
    let events = threads(&Keys::generate(), 3);
    let relay = relay_with(&events[..1]).await;
    let mut notes = Notes {
        unwanted: HashSet::from([events[1].id]),
        ..Notes::default()
    };
    let url = relay.url().await;
    send_all(&url, &events, &mut notes).await.unwrap();
    assert_eq!(
        notes.taken,
        [(events[0].id, Taken::Had), (events[2].id, Taken::New)]
    );
}

#[tokio::test]
async fn nothing_goes_to_a_relay_elsewhere() {
    let events = threads(&Keys::generate(), 1);
    // An address kept for documentation, where nobody answers.
    let url = RelayUrl::parse("ws://192.0.2.1:7777").unwrap();
    let mut notes = Notes::default();
    let result = send::send(&url, &events, PACE, &waits(), &mut notes).await;
    assert!(result.unwrap_err().to_string().contains("this computer"));
    assert_eq!(notes.rested_at, 0);
}

fn marked(keys: &Keys, tag: [&str; 1]) -> Event {
    thread(&group(GROUP), "Not to pass on", "Hello")
        .tag(Tag::parse(tag).unwrap())
        .finalize(keys)
        .unwrap()
}

#[tokio::test]
async fn a_parcel_is_one_group_without_what_should_not_go() {
    let bob = Keys::generate();
    let theirs = threads(&bob, 2);
    let (dir, paths, k, source) = home_and_source(&theirs).await;
    let mine = k.post_thread(&group(GROUP), "Mine", "Hello").await.unwrap();
    k.sync().await.unwrap();
    let answer = reply(&mine, &mine, "Welcome", None, None)
        .unwrap()
        .finalize(&bob)
        .unwrap();
    let under = thread(&group("comp.lang.lisp.scheme"), "Under it", "Hello")
        .finalize(&bob)
        .unwrap();
    source.add_event(answer.clone()).await.unwrap();
    k.subscribe(&group("comp.lang.lisp.scheme")).unwrap();
    source.add_event(under.clone()).await.unwrap();
    let secret = marked(&bob, ["-"]);
    source.add_event(secret.clone()).await.unwrap();
    k.sync().await.unwrap();

    let local = Local::load(&paths).unwrap();
    assert!(ids(&local.posts).contains(&under.id));
    let own = local.parcel(&group(GROUP), false);
    assert_eq!(ids(own.posts.iter().copied()), ids([&mine]));
    let all = local.parcel(&group(GROUP), true);
    assert_eq!(
        ids(all.posts.iter().copied()),
        ids([&theirs[0], &theirs[1], &mine, &answer])
    );
    // Oldest first, so a thread comes before its replies.
    assert!(all.posts.is_sorted_by_key(|e| e.created_at));
    assert_eq!(ids(all.kept_back.iter().copied()), ids([&secret]));

    // The user's own posts are compared with the relay's copies of those
    // alone: others there aren't posts we lack.
    let relay = relay_with(&[mine.clone(), theirs[0].clone(), under]).await;
    let question = local.question_about(&own);
    let url = relay.url().await;
    let outcome = kremvax_relays::ask::check(&url, &question, true, &waits(), |_, _| {}).await;
    let answer = outcome.result.unwrap();
    assert!(answer.lacks.is_empty());
    assert_eq!(answer.extra, Some(HashSet::new()));
    drop(dir);
}

#[tokio::test]
async fn a_deletion_follows_a_post_that_was_sent() {
    let ann = Keys::generate();
    let events = threads(&ann, 3);
    let (_dir, paths, k, source) = home_and_source(&events).await;
    // The backup relay got all three before one was deleted.
    let backup = relay_with(&events).await;
    let url = backup.url().await;
    let deletion = EventBuilder::new(Kind::EventDeletion, "")
        .tags([Tag::parse(["e", &events[1].id.to_hex()]).unwrap()])
        .finalize(&ann)
        .unwrap();
    source.add_event(deletion.clone()).await.unwrap();
    k.sync().await.unwrap();

    let local = Local::load(&paths).unwrap();
    let parcel = local.parcel(&group(GROUP), true);
    assert_eq!(parcel.posts.len(), 2);
    // Either way of asking finds that the post is still there.
    for negentropy in [true, false] {
        let question = local.question_about(&parcel);
        let waits = waits();
        let check = kremvax_relays::ask::check(&url, &question, negentropy, &waits, |_, _| {});
        let answer = check.await.result.unwrap();
        assert_eq!(ids(&parcel.to_send(&answer.lacks)), ids([&deletion]));
    }
    assert_eq!(
        local.describe(&deletion).split(" · ").next(),
        Some("request to delete Thread 1")
    );
    send_all(&url, &[deletion], &mut Notes::default())
        .await
        .unwrap();
    // The relay obeyed, and there is nothing left to send.
    let question = local.question_about(&parcel);
    let after = kremvax_relays::ask::check(&url, &question, true, &waits(), |_, _| {}).await;
    let answer = after.result.unwrap();
    assert_eq!(answer.lacks, ids([&events[1]]));
    assert!(parcel.to_send(&answer.lacks).is_empty());
}

#[test]
fn backup_relays_are_kept_with_what_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let file = Results::path(Some(dir.path())).unwrap();
    let (url, other) = (
        RelayUrl::parse("wss://relay.example").unwrap(),
        RelayUrl::parse("wss://relay.example/").unwrap(),
    );
    let mut results = Results::default();
    assert!(results.add_backup(&url));
    assert!(!results.add_backup(&other));
    let event = &threads(&Keys::generate(), 1)[0];
    results.relay_mut(&url).rested_at = 7;
    results.taken(&url, &event.id, true, Timestamp::now());
    results.save(&file).unwrap();
    let mut results = Results::load(&file).unwrap();
    assert_eq!(results.backup_urls(), std::slice::from_ref(&url));
    assert_eq!(results.relay(&url).sent.len(), 1);
    // Why it stopped stays known until the relay takes a post again.
    let refused = Failure::Refused("rate-limited: slow down".into());
    results.stopped(&url, &refused, Timestamp::now());
    let shown = report::relay(&Local::default(), &results.relay(&url), Timestamp::now());
    let stopped = "sending stopped just now: refused: rate-limited: slow down".to_string();
    assert!(shown.contains(&stopped), "{shown:?}");
    results.taken(&url, &event.id, true, Timestamp::now());
    assert_eq!(results.relay(&url).stopped, None);
    // Removing and adding it again doesn't make sending faster.
    assert!(results.remove_backup(&other));
    assert!(!results.remove_backup(&url));
    let left = results.relay(&url);
    assert_eq!((left.sent.len(), left.rested_at), (0, 7));
    // A file from the first version, without the newer fields.
    std::fs::write(
        &file,
        r#"{"relays":{"wss://relay.example":{"negentropy":true}}}"#,
    )
    .unwrap();
    let old = Results::load(&file).unwrap();
    assert_eq!(old.relay(&url).negentropy, Some(true));
    assert!(old.backups.is_empty());
}
