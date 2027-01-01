//! Whom a short check asks about, and for what
//! (`docs/design/short-check.md`, section 5).

mod common;

use common::checking::*;
use common::unwilling::*;
use common::*;
use kremvax_client::kremvax_core::{like, thread};
use kremvax_client::trust::{TRUST_LIST_KIND, trust_list};
use kremvax_client::{Kremvax, Mute};
use nostr_sdk::prelude::*;

fn named(keys: &Keys, name: &str, secs_ago: u64) -> Event {
    let profile = Metadata::new().name(name);
    aged(
        EventBuilder::new(Kind::Metadata, profile.as_json()),
        keys,
        secs_ago,
    )
}

fn trusting(keys: &Keys, people: &[&Keys], secs_ago: u64) -> Event {
    let people: Vec<PublicKey> = people.iter().map(|k| k.public_key()).collect();
    aged(trust_list(&people), keys, secs_ago)
}

async fn name(k: &Kremvax, who: &Keys) -> Option<String> {
    let profile = k.profile(&who.public_key()).await.unwrap();
    profile.and_then(|p| p.name)
}

/// The questions about people beyond the eight: whom each asks about, of
/// which kind, and whether from a time on.
fn more(heard: &[Filter]) -> Vec<(Kind, usize, bool)> {
    let about_people = heard.iter().skip(8).filter_map(|f| {
        let kind = *f.kinds.as_ref()?.iter().next()?;
        Some((kind, f.authors.as_ref()?.len(), f.since.is_some()))
    });
    about_people.collect()
}

#[tokio::test]
async fn changed_profiles_and_lists_come_with_every_check() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let [friend, theirs, crank] = [(); 3].map(|()| Keys::generate());
    k.trust(friend.public_key()).await.unwrap();
    k.distrust(crank.public_key()).await.unwrap();
    let old = [
        named(&friend, "friend", DAY),
        named(&theirs, "theirs", DAY),
        named(&crank, "crank", DAY),
        trusting(&friend, &[&theirs], DAY),
    ];
    add(&relay, &old.iter().collect::<Vec<_>>()).await;
    check(&k).await;
    assert_eq!(name(&k, &theirs).await.as_deref(), Some("theirs"));

    let nsec = std::fs::read_to_string(k.paths().secret_key_file()).unwrap();
    let me = Keys::parse(nsec.trim()).unwrap();
    let people = [&me, &friend, &theirs, &crank];
    for (n, who) in people.into_iter().enumerate() {
        // The user's own was made a moment ago.
        let at = Timestamp::now() + 2u64;
        let profile = Metadata::new().name(format!("new {n}"));
        let profile = EventBuilder::new(Kind::Metadata, profile.as_json());
        let profile = profile.custom_created_at(at).finalize(who).unwrap();
        add(&relay, &[&profile]).await;
    }
    let another = Keys::generate();
    let more_people = trusting(&friend, &[&theirs, &another], 30);
    let another = named(&another, "another", 9 * DAY);
    add(&relay, &[&more_people, &another]).await;
    doorman.heard();
    let report = check(&k).await;
    for (n, who) in people.into_iter().enumerate() {
        assert_eq!(name(&k, who).await, Some(format!("new {n}")));
    }
    // The list names someone new, whose profile is asked for right after.
    assert_eq!(more(&doorman.heard()), [(Kind::Metadata, 1, false)]);
    assert_eq!(k.trusted_through_others().await.unwrap().len(), 2);
    assert_eq!(report.relays[0].new, 6);

    check(&k).await;
    assert_eq!(doorman.asked(), 8);
}

/// Trusting someone brings their list and profile, then the profiles of the
/// people they trust, however old. Once.
#[tokio::test]
async fn someone_new_is_asked_about_in_full() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    check(&k).await;
    let [friend, theirs, far] = [(); 3].map(|()| Keys::generate());
    let old = [
        named(&friend, "friend", 90 * DAY),
        named(&theirs, "theirs", 90 * DAY),
        trusting(&friend, &[&theirs], 90 * DAY),
        trusting(&theirs, &[&far], 90 * DAY),
    ];
    add(&relay, &old.iter().collect::<Vec<_>>()).await;
    k.trust(friend.public_key()).await.unwrap();
    doorman.heard();
    check(&k).await;
    assert_eq!(
        more(&doorman.heard()),
        [(TRUST_LIST_KIND, 1, false), (Kind::Metadata, 2, false)]
    );
    assert_eq!(name(&k, &friend).await.as_deref(), Some("friend"));
    assert_eq!(name(&k, &theirs).await.as_deref(), Some("theirs"));
    check(&k).await;
    assert_eq!(doorman.asked(), 8);

    // Trust reaches one step further: the list of someone whose profile is
    // here already counts now. They have no profile, which is an answer too.
    k.set_trust_depth(3).unwrap();
    check(&k).await;
    assert_eq!(
        more(&doorman.heard()),
        [(TRUST_LIST_KIND, 1, false), (Kind::Metadata, 1, false)]
    );
    assert_eq!(k.trusted_through_others().await.unwrap().len(), 2);
    check(&k).await;
    assert_eq!(doorman.asked(), 8);
}

/// While someone is muted, their list doesn't count, and no check asks for
/// changes to it.
#[tokio::test]
async fn a_list_that_counts_again_is_asked_for_in_full() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let [friend, theirs] = [(); 2].map(|()| Keys::generate());
    add(&relay, &[&trusting(&friend, &[], 9 * DAY)]).await;
    k.trust(friend.public_key()).await.unwrap();
    check(&k).await;

    k.mute(Mute::Author(friend.public_key())).await.unwrap();
    check(&k).await;
    add(&relay, &[&trusting(&friend, &[&theirs], 2_000)]).await;
    check(&k).await;
    k.unmute(Mute::Author(friend.public_key())).await.unwrap();
    doorman.heard();
    check(&k).await;
    assert_eq!(
        more(&doorman.heard()),
        [(TRUST_LIST_KIND, 1, false), (Kind::Metadata, 1, false)]
    );
    assert_eq!(k.trusted_through_others().await.unwrap().len(), 1);
}

/// Someone the user doesn't know: their profile comes with the first post,
/// and when they write again, if it changed since.
#[tokio::test]
async fn authors_are_asked_about_when_they_write() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    check(&k).await;
    let [author, fan] = [(); 2].map(|()| Keys::generate());
    let t = aged(thread(&lisp(), "One", "One"), &author, 60);
    let l = aged(like(&t, Some(&lisp()), None), &fan, 50);
    let profiles = [named(&author, "one", 90 * DAY), named(&fan, "fan", DAY)];
    add(&relay, &[&t, &l, &profiles[0], &profiles[1]]).await;
    doorman.heard();
    check(&k).await;
    assert_eq!(more(&doorman.heard()), [(Kind::Metadata, 2, false)]);
    assert_eq!(name(&k, &author).await.as_deref(), Some("one"));
    assert_eq!(name(&k, &fan).await.as_deref(), Some("fan"));

    // A new name, which no check asks for.
    add(&relay, &[&named(&author, "two", 30)]).await;
    check(&k).await;
    assert_eq!(doorman.asked(), 8);
    assert_eq!(name(&k, &author).await.as_deref(), Some("one"));
    add(&relay, &[&aged(thread(&lisp(), "Two", "Two"), &author, 20)]).await;
    check(&k).await;
    let heard = doorman.heard();
    assert_eq!(more(&heard), [(Kind::Metadata, 1, true)]);
    assert!(
        about(from(&heard[8]), MARGIN),
        "since they were asked about"
    );
    assert_eq!(name(&k, &author).await.as_deref(), Some("two"));
}

/// Someone trusted who writes is asked about in the check already.
#[tokio::test]
async fn people_the_check_asks_about_are_not_asked_about_twice() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    let friend = Keys::generate();
    k.trust(friend.public_key()).await.unwrap();
    check(&k).await;
    let t = aged(thread(&lisp(), "One", "One"), &friend, 60);
    add(&relay, &[&t, &named(&friend, "friend", 30)]).await;
    doorman.heard();
    check(&k).await;
    assert_eq!(doorman.asked(), 8);
    assert_eq!(name(&k, &friend).await.as_deref(), Some("friend"));
}

/// A relay that wanted to be left alone is asked later who has written in the
/// meantime, also when the post came from another one.
#[tokio::test]
async fn who_wrote_is_asked_once_the_relay_answers_again() {
    let (busy, busy_url, doorman) = guarded().await;
    let (good, good_url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[busy_url, good_url]).await;
    check(&k).await;
    let author = Keys::generate();
    add(&good, &[&aged(thread(&lisp(), "One", "One"), &author, 60)]).await;
    add(&busy, &[&named(&author, "author", DAY)]).await;
    doorman.refuse(MachineReadablePrefix::RateLimited, |f| f.authors.is_some());
    let report = check(&k).await;
    assert!(report.relays[0].cut_short);
    assert_eq!(k.threads(&lisp()).await.unwrap().len(), 1);
    assert_eq!(name(&k, &author).await, None);

    doorman.relent();
    check(&k).await;
    assert_eq!(name(&k, &author).await.as_deref(), Some("author"));
}

/// A relay that refused to say who someone is, is asked again.
#[tokio::test]
async fn a_refused_profile_is_asked_for_again() {
    fn in_full(f: &Filter) -> bool {
        f.authors.is_some() && f.since.is_none()
    }
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = person(&dir, "reader", &[url]).await;
    check(&k).await;
    let [author, friend, theirs] = [(); 3].map(|()| Keys::generate());
    k.trust(friend.public_key()).await.unwrap();
    let events = [
        aged(thread(&lisp(), "One", "One"), &author, 60),
        named(&author, "author", DAY),
        trusting(&friend, &[&theirs], DAY),
        named(&theirs, "theirs", DAY),
    ];
    add(&relay, &events.iter().collect::<Vec<_>>()).await;
    doorman.refuse(MachineReadablePrefix::Restricted, in_full);
    let report = check(&k).await;
    assert_eq!(report.relays[0].problems.len(), 1);
    assert_eq!(name(&k, &author).await, None);

    doorman.relent();
    check(&k).await;
    assert_eq!(name(&k, &author).await.as_deref(), Some("author"));
    assert_eq!(name(&k, &theirs).await.as_deref(), Some("theirs"));
}
