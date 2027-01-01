//! What a short check keeps of what it brings: what a whole sync would have
//! brought (`docs/design/short-check.md`, section 4).

mod common;

use std::time::Duration;

use common::checking::*;
use common::unwilling::*;
use common::*;
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::{GroupName, Kremvax, Paths, SyncOptions, SyncReport};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

fn lang() -> GroupName {
    GroupName::parse("comp.lang").unwrap()
}

/// A kind 1111 event as another client may write it.
fn comment(tags: &[[&str; 2]]) -> EventBuilder {
    let tags = tags.iter().map(|t| Tag::parse(*t).unwrap());
    EventBuilder::new(Kind::Comment, "Hi.").tags(tags)
}

fn answer(thread: &Event, parent: &Event, body: &str) -> EventBuilder {
    reply(thread, parent, body, None, None).unwrap()
}

/// A request by `keys` to delete `event`, as a client without groups makes
/// it, but with the name of `group`.
fn delete(event: &Event, group: &GroupName, keys: &Keys) -> Event {
    let tags = [
        Tag::parse(["e", &event.id.to_hex()]).unwrap(),
        Tag::hashtag(group.as_str()),
    ];
    let request = EventBuilder::new(Kind::EventDeletion, "").tags(tags);
    aged(request, keys, 5)
}

/// What a relay sent, and what became of it.
fn counts(report: &SyncReport) -> (usize, usize, usize) {
    let relay = &report.relays[0];
    (relay.traffic.total().items, relay.new, relay.duplicates)
}

/// Someone who follows comp.lang, and has checked. They have no profile, which
/// would be among what comes.
async fn reader(dir: &TempDir, relays: &[RelayUrl]) -> Kremvax {
    let k = Kremvax::init(Paths::in_dir(dir.path()), relays)
        .await
        .unwrap();
    k.subscribe(&lang()).unwrap();
    check(&k).await;
    k
}

#[tokio::test]
async fn posts_are_kept_by_the_group_of_their_thread() {
    let (relay, url, doorman) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &[url]).await;
    let keys = Keys::generate();

    // In the group, from Kremvax and from other clients.
    let t = aged(thread(&lang(), "Yes", "Yes"), &keys, 100);
    let r = aged(answer(&t, &t, "Yes"), &keys, 90);
    let bare = aged(comment(&[["I", "#comp.lang"]]), &keys, 80);
    let strict = comment(&[["I", "#comp.lang"], ["e", &t.id.to_hex()]]);
    let strict = aged(strict, &keys, 70);
    // In a group below it, whose posts have its name too.
    let below = aged(thread(&lisp(), "No", "No"), &keys, 60);
    let r_below = aged(answer(&below, &below, "No"), &keys, 50);
    add(&relay, &[&t, &r, &bare, &strict, &below, &r_below]).await;
    // Of a thread there that isn't on the relay.
    let gone = aged(thread(&lisp(), "Gone", "Gone"), &keys, 900);
    let r_gone = aged(answer(&gone, &gone, "No"), &keys, 40);
    add(&relay, &[&r_gone]).await;
    doorman.heard();

    let report = check(&k).await;
    assert_eq!(
        have(&k, &[&t, &r, &bare, &strict]).await,
        [true, true, true, true]
    );
    assert_eq!(
        have(&k, &[&below, &r_below, &gone, &r_gone]).await,
        [false, false, false, false]
    );
    // Seven by the name, and three of those as threads in the group too.
    // What was dropped counts as having come, and as nothing else. Then the
    // author's profile, which there is none of.
    assert_eq!(counts(&report), (5 + 3, 4, 0));
    assert_eq!(
        doorman.asked(),
        9,
        "nothing was asked about what was dropped"
    );
    assert_eq!(report.new_posts, 4);

    // What is here already counts as that, once.
    let report = check(&k).await;
    assert_eq!(counts(&report), (8, 0, 4));
}

/// A reply can name any group it likes. Its thread says where it is.
#[tokio::test]
async fn index_tags_do_not_decide() {
    let (relay, url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &[url]).await;
    let keys = Keys::generate();
    let math = GroupName::parse("sci.math").unwrap();
    let t = aged(thread(&math, "Sums", "Sums"), &keys, 900);
    let id = t.id.to_hex();
    let names = [["E", &id], ["t", "comp"], ["t", "comp.lang"]];
    let liar = aged(comment(&names), &keys, 60);
    // One that names the group among others, so that its tags say nothing.
    let names = [["E", &id], ["t", "comp.lang"], ["t", "sums"]];
    let vague = aged(comment(&names), &keys, 50);
    let mine = aged(thread(&lang(), "Lambda", "Lambda"), &keys, 900);
    let names = [["E", &mine.id.to_hex()], ["t", "comp.lang"], ["t", "x"]];
    let vague_here = aged(comment(&names), &keys, 40);
    add(&relay, &[&t, &liar, &vague, &mine, &vague_here]).await;
    let report = check(&k).await;
    assert_eq!(have(&k, &[&t, &liar, &vague]).await, [false, false, false]);
    assert_eq!(have(&k, &[&mine, &vague_here]).await, [true, true]);
    assert_eq!(report.relays[0].new, 2);
}

/// Replies to the user arrive wherever they are, with the post they answer
/// and its thread. In a group below one the user follows, such a reply
/// answers two questions, and only one of them wants it.
#[tokio::test]
async fn posts_to_the_user_are_kept_in_any_group() {
    let (relay, url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &[url]).await;
    let mine = k.post_thread(&lisp(), "Mine", "Mine").await.unwrap();
    check(&k).await;
    let keys = Keys::generate();
    let yes = aged(answer(&mine, &mine, "Yes"), &keys, 60);
    // Someone else answers that one, in the user's thread.
    let deeper = aged(answer(&mine, &yes, "No"), &Keys::generate(), 50);
    add(&relay, &[&yes, &deeper]).await;
    let report = check(&k).await;
    assert_eq!(report.replies.len(), 2);
    assert_eq!((report.relays[0].new, report.relays[0].duplicates), (2, 0));

    // And in a thread that isn't here, to a post written elsewhere.
    let math = GroupName::parse("sci.math").unwrap();
    let sums = aged(thread(&math, "Sums", "Sums"), &keys, 2 * DAY);
    let nsec = std::fs::read_to_string(k.paths().secret_key_file()).unwrap();
    let me = Keys::parse(nsec.trim()).unwrap();
    let own = aged(answer(&sums, &sums, "Hm"), &me, DAY);
    let other = aged(answer(&sums, &sums, "Other"), &keys, DAY);
    let to_own = aged(answer(&sums, &own, "Indeed"), &keys, 40);
    add(&relay, &[&sums, &own, &other, &to_own]).await;
    let report = check(&k).await;
    assert_eq!(report.replies, [to_own.id]);
    assert_eq!(
        have(&k, &[&sums, &own, &to_own, &other]).await,
        [true, true, true, false],
        "not the rest of a thread in a group the user doesn't follow"
    );
}

#[tokio::test]
async fn likes_are_kept_of_what_is_stored_here() {
    let (relay, url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &[url]).await;
    // In a group the user doesn't follow.
    let mine = k.post_thread(&lisp(), "Mine", "Mine").await.unwrap();
    check(&k).await;
    let [author, fan] = [Keys::generate(), Keys::generate()];
    let t = aged(thread(&lang(), "Yes", "Yes"), &author, 60);
    let below = aged(thread(&lisp(), "No", "No"), &author, 60);
    let by = |post: &Event, group: Option<&GroupName>| aged(like(post, group, None), &fan, 50);
    let good = by(&t, Some(&lang()));
    let unwanted = by(&below, Some(&lisp()));
    // Likes from before this home was made aren't news.
    let plain = aged(like(&mine, None, None), &fan, 0);
    add(&relay, &[&t, &below, &good, &unwanted, &plain]).await;
    let report = check(&k).await;
    assert_eq!(
        have(&k, &[&good, &unwanted, &plain]).await,
        [true, false, true]
    );
    assert_eq!(report.relays[0].new, 3);
    assert_eq!(report.likes.len(), 1, "of the user's post");

    // An emoji is stored, as in a whole sync, though it isn't counted.
    let wow = EventBuilder::new(Kind::Reaction, "😀").tags(good.tags.clone());
    let wow = aged(wow, &fan, 40);
    add(&relay, &[&wow]).await;
    check(&k).await;
    assert_eq!(have(&k, &[&wow]).await, [true]);
    assert_eq!(k.thread(&t.id).await.unwrap().posts[0].likes.count, 1);
}

#[tokio::test]
async fn deletion_requests_are_kept_from_the_author_of_what_is_stored_here() {
    let (relay, url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &[url]).await;
    let [author, fan] = [Keys::generate(), Keys::generate()];
    let t = aged(thread(&lang(), "One", "One"), &author, 60);
    let r = aged(answer(&t, &t, "Two"), &author, 50);
    let l = aged(like(&t, Some(&lang()), None), &fan, 40);
    let below = aged(thread(&lisp(), "No", "No"), &author, 60);
    add(&relay, &[&t, &r, &l, &below]).await;
    check(&k).await;
    let post = &k.thread(&t.id).await.unwrap().posts[0];
    assert_eq!((post.likes.count, post.body.is_some()), (1, true));

    let theirs = delete(&r, &lang(), &author);
    let back = delete(&l, &lang(), &fan);
    let forged = delete(&t, &lang(), &fan);
    let unknown = delete(&below, &lang(), &author);
    add(&relay, &[&theirs, &back, &forged, &unknown]).await;
    let report = check(&k).await;
    assert_eq!(
        have(&k, &[&theirs, &back, &forged, &unknown]).await,
        [true, true, false, false]
    );
    assert_eq!(report.relays[0].new, 2);
    let posts = k.thread(&t.id).await.unwrap().posts;
    assert_eq!((posts[0].likes.count, posts[0].body.is_some()), (0, true));
    assert!(posts[1].body.is_none(), "deleted");
}

/// Something new that comes together: the posts are stored first, whichever
/// relay has them, so the likes and deletion requests find them.
#[tokio::test]
async fn it_does_not_matter_which_relay_has_which() {
    let (one, one_url, _) = guarded().await;
    let (two, two_url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let k = reader(&dir, &[one_url, two_url]).await;
    let [author, fan] = [Keys::generate(), Keys::generate()];
    let t = aged(thread(&lang(), "One", "One"), &author, 60);
    let r = aged(answer(&t, &t, "Two"), &author, 50);
    let l = aged(like(&t, Some(&lang()), None), &fan, 40);
    let back = delete(&l, &lang(), &fan);
    let gone = delete(&r, &lang(), &author);
    // A relay that has the request to delete something doesn't keep it.
    add(&one, &[&r, &back]).await;
    add(&two, &[&t, &l, &gone]).await;
    let report = check(&k).await;
    assert_eq!(
        have(&k, &[&t, &r, &l, &back, &gone]).await,
        [true, true, true, true, true]
    );
    assert_eq!((report.relays[0].new, report.relays[1].new), (2, 3));
}

/// Two months old, with a reply, a like of it, and a reply its author deleted.
/// A relay that has the request to delete something doesn't keep it, so the
/// last two have to be on different ones.
fn old_thread(keys: &Keys) -> [Event; 5] {
    let t = aged(thread(&lang(), "Old", "Old"), keys, 60 * DAY);
    let r = aged(answer(&t, &t, "Early"), keys, 50 * DAY);
    let l = aged(like(&r, None, None), &Keys::generate(), 49 * DAY);
    let gone = aged(answer(&t, &r, "Sorry"), keys, 48 * DAY);
    let request = EventBuilder::new(Kind::EventDeletion, "").tag(Tag::event(gone.id));
    let request = aged(request, keys, 47 * DAY);
    [t, r, l, gone, request]
}

/// Sync without taking threads that old.
async fn sync_recent(k: &Kremvax) {
    let few = SyncOptions {
        threads_at_once: 1,
        first_window: Duration::from_secs(DAY),
        ..opts()
    };
    k.sync_with(&few).await.unwrap();
}

/// A new reply brings a thread that wasn't here, as it is: each relay has a
/// part of it.
#[tokio::test]
async fn an_old_thread_comes_whole() {
    let (one, one_url, doorman) = guarded().await;
    let (two, two_url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let relays = [one_url.clone(), two_url.clone()];
    let k = person_in(&dir, "reader", &relays, &lang()).await;
    let keys = Keys::generate();
    let [t, r, l, gone, request] = old_thread(&keys);
    let recent = aged(thread(&lang(), "New", "New"), &keys, HOUR);
    add(&one, &[&t, &r, &gone, &recent]).await;
    add(&two, &[&t, &l, &request, &recent]).await;
    sync_recent(&k).await;
    check(&k).await;
    assert_eq!(k.threads(&lang()).await.unwrap().len(), 1);

    // Only one of them has the new reply.
    let alive = aged(answer(&t, &r, "Alive"), &Keys::generate(), 5);
    add(&one, &[&alive]).await;
    sync_recent(&k).await;
    assert_eq!(have(&k, &[&alive]).await, [false], "a whole sync misses it");
    check(&k).await;
    assert_eq!(
        have(&k, &[&t, &r, &l, &gone, &request, &alive]).await,
        [true, true, true, true, true, true]
    );
    let posts = k.thread(&t.id).await.unwrap().posts;
    assert_eq!(posts.len(), 4);
    assert_eq!(posts[1].likes.count, 1);
    for url in [&one_url, &two_url] {
        assert!(asked_about(&k, url, &t.id));
        assert!(asked_about(&k, url, &recent.id));
    }
    doorman.heard();
    check(&k).await;
    assert_eq!(doorman.asked(), 8, "once");
}

/// Many of them are asked for by their ids, in one question or as many as it
/// takes.
#[tokio::test]
async fn many_old_threads_come_at_once() {
    for (cap, questions) in [(0, 1), (100, 2)] {
        let (relay, url, doorman) = guarded().await;
        let dir = tempfile::tempdir().unwrap();
        let k = reader(&dir, &[url]).await;
        let keys = Keys::generate();
        for n in 0..40 {
            let t = aged(thread(&lang(), &format!("T{n}"), "x"), &keys, 60 * DAY + n);
            add(&relay, &[&t, &aged(answer(&t, &t, "Alive"), &keys, n)]).await;
        }
        doorman.cap(cap);
        doorman.heard();
        let report = check(&k).await;
        assert!(report.relays[0].problems.is_empty());
        let heard = doorman.heard();
        let by_id = heard.iter().filter(|f| f.ids.is_some());
        assert_eq!(by_id.count(), questions);
        assert_eq!(k.threads(&lang()).await.unwrap().len(), 40);
    }
}

/// If a relay doesn't tell all of an old thread, the next whole sync asks it
/// from the thread's own date, so nothing in it is lost.
#[tokio::test]
async fn an_old_thread_half_told_is_left_to_the_whole_sync() {
    fn by_id(f: &Filter, kind: Kind) -> bool {
        f.kinds.as_ref().is_some_and(|k| k.contains(&kind))
            && f.generic_tags.contains_key(&SingleLetterTag::LOWERCASE_E)
    }
    let refusals: [Refuses; 3] = [
        for_replies,
        |f| by_id(f, Kind::Reaction),
        |f| by_id(f, Kind::EventDeletion),
    ];
    let whys = [
        MachineReadablePrefix::Restricted,
        MachineReadablePrefix::RateLimited,
    ];
    let cases = refusals
        .into_iter()
        .flat_map(|refusal| whys.clone().map(|why| half_told(refusal, why)));
    futures::future::join_all(cases).await;
}

async fn half_told(refusal: Refuses, why: MachineReadablePrefix) {
    let (relay, url, doorman) = guarded().await;
    let (other, other_url, _) = guarded().await;
    let dir = tempfile::tempdir().unwrap();
    let relays = [url.clone(), other_url.clone()];
    let k = person_in(&dir, "reader", &relays, &lang()).await;
    let keys = Keys::generate();
    let [t, r, l, gone, request] = old_thread(&keys);
    let recent = aged(thread(&lang(), "New", "New"), &keys, HOUR);
    let chat = aged(answer(&recent, &recent, "Chat"), &keys, 60);
    let fan = aged(like(&recent, None, None), &Keys::generate(), 60);
    add(&relay, &[&t, &r, &l, &request]).await;
    add(&other, &[&t, &gone, &recent]).await;
    add(&relay, &[&recent, &chat, &fan]).await;
    sync_recent(&k).await;
    check(&k).await;
    let alive = aged(answer(&t, &r, "Alive"), &Keys::generate(), 5);
    add(&relay, &[&alive]).await;

    doorman.refuse(why, refusal);
    check(&k).await;
    assert_eq!(have(&k, &[&t, &alive]).await, [true, true]);
    assert!(!asked_about(&k, &url, &t.id));
    assert!(asked_about(&k, &other_url, &t.id), "it told everything");
    doorman.relent();
    sync_recent(&k).await;
    assert_eq!(
        have(&k, &[&r, &l, &gone, &request]).await,
        [true, true, true, true]
    );
    assert!(asked_about(&k, &url, &t.id));
}
