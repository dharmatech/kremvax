//! Posts from many threads in one list, newest first, and what narrows it.
//! The list reads only the local store, so these tests put the posts there
//! themselves, each with a time of its own, and need no relay.

mod common;

use common::*;
use kremvax_client::kremvax_core::{reply, thread};
use kremvax_client::store::Store;
use kremvax_client::{
    GroupName, Kremvax, ListedPost, Mute, PostList, PostQuery, ReadingMode, identity, text,
};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

const MINUTE: u64 = 60;

fn group(name: &str) -> GroupName {
    GroupName::parse(name).unwrap()
}

/// Alice, who follows comp.lang.lisp, and her key, to write as she would in
/// another client.
async fn alice(dir: &TempDir) -> (Kremvax, Keys) {
    let nowhere = RelayUrl::parse("ws://127.0.0.1:9").unwrap();
    let k = person(dir, "alice", &[nowhere]).await;
    let keys = identity::load(&k.paths().secret_key_file()).unwrap();
    (k, keys)
}

/// As if a sync had brought `events`.
async fn arrive(k: &Kremvax, events: &[&Event]) {
    let store = Store::open(&k.paths().events_db()).await.unwrap();
    for event in events {
        assert!(store.save(event).await.unwrap());
    }
}

fn starts(group: &GroupName, subject: &str, body: &str, keys: &Keys, ago: u64) -> Event {
    aged(thread(group, subject, body), keys, ago)
}

fn answer(root: &Event, parent: &Event, body: &str, keys: &Keys, ago: u64) -> Event {
    aged(reply(root, parent, body, None, None).unwrap(), keys, ago)
}

async fn list(k: &Kremvax, query: PostQuery) -> PostList {
    k.posts(&query).await.unwrap()
}

fn ids(list: &PostList) -> Vec<EventId> {
    list.posts.iter().map(|p| p.id).collect()
}

/// How many were left out: muted, hidden by the reading mode, deleted.
fn left_out(list: &PostList) -> (usize, usize, usize) {
    (list.muted, list.unknown, list.deleted)
}

fn everything() -> PostQuery {
    PostQuery::default()
}

fn under(prefix: &str) -> PostQuery {
    PostQuery {
        prefix: Some(group(prefix)),
        ..everything()
    }
}

fn by(keys: &Keys) -> PostQuery {
    PostQuery {
        by: Some(keys.public_key()),
        ..everything()
    }
}

#[tokio::test]
async fn the_latest_posts_in_the_groups_you_follow_come_first() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let [bob, carol] = [(); 2].map(|_| Keys::generate());
    let music = group("rec.music");
    let t = starts(&lisp(), "Macros", "Macros or functions?", &bob, 5 * HOUR);
    let u = starts(&lisp(), "Lambda", "Why?", &carol, 4 * HOUR);
    let bach = starts(&music, "Bach", "Which cantata?", &carol, 3 * HOUR);
    // Written in another client, so nothing marked it read.
    let mine = answer(&t, &t, "Both.", &me, 2 * HOUR);
    // Two in the same second: the lower id first.
    let now = Timestamp::now();
    let same = |body: &str| {
        let post = reply(&t, &t, body, None, None).unwrap();
        post.custom_created_at(now).finalize(&bob).unwrap()
    };
    let mut twins = [same("One."), same("Two.")];
    twins.sort_by_key(|e| e.id);
    arrive(&k, &[&twins[1], &u, &mine, &bach, &twins[0], &t]).await;

    let all = list(&k, everything()).await;
    assert_eq!(ids(&all), [twins[0].id, twins[1].id, mine.id, u.id, t.id]);
    assert_eq!((all.total, all.unread), (5, 4), "one is Alice's own");
    assert_eq!(left_out(&all), (0, 0, 0));
    let own = &all.posts[2];
    assert_eq!(own.author.name, "alice");
    assert!(!own.unread && !own.for_you());
    assert_eq!((own.thread, own.parent), (t.id, t.id));
    assert_eq!(
        (own.group.clone(), own.subject.as_str()),
        (lisp(), "Macros")
    );

    let latest = PostQuery {
        count: Some(2),
        ..everything()
    };
    let latest = list(&k, latest).await;
    assert_eq!(ids(&latest), [twins[0].id, twins[1].id]);
    assert_eq!((latest.total, latest.unread), (5, 4), "listed or not");

    // Other people's alone: Alice's own take no place among the latest.
    let others = PostQuery {
        others: true,
        ..everything()
    };
    let found = list(&k, others.clone()).await;
    assert_eq!(ids(&found), [twins[0].id, twins[1].id, u.id, t.id]);
    assert_eq!(found.total, 4);
    let three = PostQuery {
        count: Some(3),
        ..others
    };
    let found = list(&k, three).await;
    assert_eq!(ids(&found), [twins[0].id, twins[1].id, u.id]);
    k.mark_read(&[twins[0].id, t.id]).unwrap();
    let one = PostQuery {
        count: Some(1),
        ..everything()
    };
    let found = list(&k, one).await;
    assert_eq!((found.total, found.unread), (5, 2), "none of them listed");

    // Following another group brings its posts in, in their place.
    k.subscribe(&music).unwrap();
    let all = list(&k, everything()).await;
    assert_eq!(
        ids(&all)[2..],
        [mine.id, bach.id, u.id, t.id],
        "between the others"
    );
}

/// A list on a screen is read again after each sync. What came in above
/// takes no place from what it had.
#[tokio::test]
async fn a_list_read_again_goes_down_to_where_it_did() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let bob = Keys::generate();
    let post = |body: &str, ago: u64| starts(&lisp(), body, body, &bob, ago);
    let old: Vec<Event> = (1..=4).map(|n| post("Old", n * DAY)).collect();
    arrive(&k, &old.iter().collect::<Vec<_>>()).await;
    let latest = |down_to: Option<EventId>| PostQuery {
        others: true,
        count: Some(2),
        down_to,
        ..everything()
    };
    let before = list(&k, latest(None)).await;
    assert_eq!(ids(&before), [old[0].id, old[1].id]);

    // More than the list is long.
    let new: Vec<Event> = (1..=3).map(|n| post("New", n * HOUR)).collect();
    let mine = starts(&lisp(), "Mine", "Mine", &me, MINUTE);
    arrive(&k, &[&new[0], &new[1], &new[2], &mine]).await;
    let last = before.posts.last().map(|p| p.id);
    let again = list(&k, latest(last)).await;
    let all: Vec<EventId> = new.iter().chain(&old).map(|e| e.id).collect();
    assert_eq!(ids(&again), all[..5]);
    assert_eq!((again.total, again.unread), (7, 7));

    // It makes no list shorter, and a post that isn't listed does nothing.
    assert_eq!(ids(&list(&k, latest(Some(all[0]))).await), all[..2]);
    assert_eq!(ids(&list(&k, latest(Some(mine.id))).await), all[..2]);
    k.mute(Mute::Thread(old[1].id)).await.unwrap();
    assert_eq!(ids(&list(&k, latest(last)).await), all[..2]);
}

#[tokio::test]
async fn a_prefix_covers_a_branch_followed_or_not() {
    let dir = tempfile::tempdir().unwrap();
    let (k, _) = alice(&dir).await;
    let bob = Keys::generate();
    let post = |name: &str, ago: u64| starts(&group(name), name, "x", &bob, ago);
    let in_lisp = post("comp.lang.lisp", HOUR);
    let in_rust = post("comp.lang.rust", 2 * HOUR);
    let in_lang = post("comp.lang", 3 * HOUR);
    let in_language = post("comp.language", 4 * HOUR);
    // In other Nostr clients, `comp` is a hashtag.
    let in_comp = post("comp", 5 * HOUR);
    arrive(&k, &[&in_lisp, &in_rust, &in_lang, &in_language, &in_comp]).await;

    assert_eq!(ids(&list(&k, everything()).await), [in_lisp.id]);
    let found = list(&k, under("comp.lang")).await;
    assert_eq!(ids(&found), [in_lisp.id, in_rust.id, in_lang.id]);
    let found = list(&k, under("comp.lang.rust")).await;
    assert_eq!(ids(&found), [in_rust.id]);
    assert!(ids(&list(&k, under("rec")).await).is_empty());

    // As in Browse, a top-level name is a heading, unless Alice follows it.
    let dotted = [in_lisp.id, in_rust.id, in_lang.id, in_language.id];
    assert_eq!(ids(&list(&k, under("comp")).await), dotted);
    assert_eq!(ids(&list(&k, by(&bob)).await), dotted);
    k.subscribe(&group("comp")).unwrap();
    let found = ids(&list(&k, under("comp")).await);
    assert_eq!(found, [&dotted[..], &[in_comp.id]].concat());
}

#[tokio::test]
async fn filters_narrow_the_list_together() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let [bob, carol] = [(); 2].map(|_| Keys::generate());
    let rust = group("comp.lang.rust");
    let t = starts(&lisp(), "Macros", "?", &bob, 10 * DAY);
    let r1 = answer(&t, &t, "Functions.", &carol, 3 * DAY);
    let r2 = answer(&t, &r1, "Why?", &bob, 2 * DAY);
    let mine = answer(&t, &r2, "Both.", &me, DAY);
    let u = starts(&rust, "Traits", "?", &bob, HOUR);
    arrive(&k, &[&t, &r1, &r2, &mine, &u]).await;

    // One person's posts come from every group, followed or not.
    assert_eq!(ids(&list(&k, by(&bob)).await), [u.id, r2.id, t.id]);
    assert_eq!(ids(&list(&k, by(&carol)).await), [r1.id]);
    assert_eq!(ids(&list(&k, by(&me)).await), [mine.id]);
    let of_bob = |query: PostQuery| PostQuery {
        by: Some(bob.public_key()),
        ..query
    };
    let found = list(&k, of_bob(under("comp.lang"))).await;
    assert_eq!(ids(&found), [u.id, r2.id, t.id]);

    let unread = |query: PostQuery| PostQuery {
        unread: true,
        ..query
    };
    k.mark_read(&[r2.id]).unwrap();
    let new = list(&k, unread(everything())).await;
    assert_eq!(ids(&new), [r1.id, t.id], "and not Alice's own");
    assert_eq!((new.total, new.unread), (2, 2));
    assert!(ids(&list(&k, unread(by(&me))).await).is_empty());
    let new = list(&k, unread(of_bob(under("comp.lang")))).await;
    assert_eq!(ids(&new), [u.id, t.id]);
    // Listing marks nothing read.
    assert_eq!(ids(&list(&k, unread(everything())).await), [r1.id, t.id]);

    let last = |days: u64, query: PostQuery| PostQuery {
        days: Some(days),
        ..query
    };
    let found = list(&k, last(5, everything())).await;
    assert_eq!(ids(&found), [mine.id, r2.id, r1.id]);
    assert_eq!(found.total, 3);
    let found = list(&k, last(5, of_bob(under("comp")))).await;
    assert_eq!(ids(&found), [u.id, r2.id]);
    let one = PostQuery {
        count: Some(1),
        ..last(5, unread(under("comp")))
    };
    let found = list(&k, one).await;
    assert_eq!((ids(&found), found.total), (vec![u.id], 2));
    // Of others in a branch, in the last days.
    let others = PostQuery {
        others: true,
        ..last(5, under("comp"))
    };
    assert_eq!(ids(&list(&k, others).await), [u.id, r2.id, r1.id]);
    // More days than there have been.
    assert_eq!(list(&k, last(u64::MAX, everything())).await.total, 4);
}

#[tokio::test]
async fn muted_hidden_and_deleted_posts_are_left_out_and_counted() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let [bob, carol, dave, eve] = [(); 4].map(|_| Keys::generate());
    let t = starts(&lisp(), "Macros", "?", &me, 9 * HOUR);
    let r1 = answer(&t, &t, "Functions.", &bob, 8 * HOUR);
    // Alice answers Bob, so he is known in this thread.
    let mine = answer(&t, &r1, "Why?", &me, 7 * HOUR);
    let d1 = answer(&t, &t, "Neither.", &dave, 6 * HOUR);
    let u = starts(&lisp(), "Lambda", "?", &carol, 5 * HOUR);
    let e1 = answer(&u, &u, "Hm.", &eve, 4 * HOUR);
    let gone = answer(&u, &u, "Never mind.", &eve, 3 * HOUR);
    let request = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::event(gone.id))
        .tag(Tag::parse(["k", "1111"]).unwrap());
    let request = aged(request, &eve, 2 * HOUR);
    // Only who wrote a post can delete it.
    let meddling = EventBuilder::new(Kind::EventDeletion, "").tag(Tag::event(d1.id));
    let meddling = aged(meddling, &eve, 2 * HOUR);
    arrive(
        &k,
        &[&t, &r1, &mine, &d1, &u, &e1, &gone, &request, &meddling],
    )
    .await;

    let all = list(&k, everything()).await;
    assert_eq!(ids(&all), [e1.id, u.id, d1.id, mine.id, r1.id, t.id]);
    assert_eq!(left_out(&all), (0, 0, 1));
    // What is left out is counted where the filters let it through.
    assert_eq!(left_out(&list(&k, by(&eve)).await), (0, 0, 1));
    assert_eq!(left_out(&list(&k, by(&bob)).await), (0, 0, 0));
    assert_eq!(left_out(&list(&k, under("rec")).await), (0, 0, 0));

    // Mute a person, and a thread.
    assert!(!k.mutes_author(&dave.public_key()).unwrap());
    k.mute(Mute::Author(dave.public_key())).await.unwrap();
    assert!(k.mutes_author(&dave.public_key()).unwrap());
    k.mute(Mute::Thread(u.id)).await.unwrap();
    let found = list(&k, everything()).await;
    assert_eq!(ids(&found), [mine.id, r1.id, t.id]);
    assert_eq!((found.total, left_out(&found)), (3, (3, 0, 1)));
    let with_muted = |query: PostQuery| PostQuery {
        muted: true,
        ..query
    };
    let found = list(&k, with_muted(everything())).await;
    assert_eq!(ids(&found), ids(&all));
    assert_eq!(left_out(&found), (0, 0, 1));
    let muted: Vec<bool> = found.posts.iter().map(|p| p.muted).collect();
    assert_eq!(muted, [true, true, true, false, false, false]);
    assert_eq!(found.unread, 1, "Bob's: muted posts are no news");
    // Asking for someone by name doesn't undo a mute.
    let found = list(&k, by(&dave)).await;
    assert_eq!((found.total, left_out(&found)), (0, (1, 0, 0)));
    let found = list(&k, with_muted(by(&dave))).await;
    assert_eq!(ids(&found), [d1.id]);
    // The muted ones not read yet are among the new ones, if asked for.
    let new = PostQuery {
        unread: true,
        ..everything()
    };
    assert_eq!(left_out(&list(&k, new.clone()).await), (3, 0, 1));
    let found = list(&k, with_muted(new)).await;
    assert_eq!(ids(&found), [e1.id, u.id, d1.id, r1.id]);
    k.unmute(Mute::Author(dave.public_key())).await.unwrap();
    k.unmute(Mute::Thread(u.id)).await.unwrap();

    // The reading mode hides those Alice doesn't know, whoever started the
    // thread: not Bob, whom she answered in it.
    for mode in [ReadingMode::Collapse, ReadingMode::Trusted] {
        k.set_reading_mode(mode).unwrap();
        let found = list(&k, everything()).await;
        assert_eq!(found.mode, mode);
        assert_eq!(ids(&found), [mine.id, r1.id, t.id]);
        assert_eq!((found.total, left_out(&found)), (3, (0, 3, 1)));
        // --all is about mutes, not about the reading mode.
        assert_eq!(list(&k, with_muted(everything())).await.unknown, 3);
        // Whom Alice asks for by name, she sees.
        let found = list(&k, by(&dave)).await;
        assert_eq!((ids(&found), left_out(&found)), (vec![d1.id], (0, 0, 0)));
        let found = list(&k, by(&carol)).await;
        assert_eq!(ids(&found), [u.id], "a first post too");
    }
}

#[tokio::test]
async fn posts_for_you_say_why_as_replies_to_you_do() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let [bob, carol] = [(); 2].map(|_| Keys::generate());
    let link = text::mention_url(&me.public_key());
    let t = starts(&lisp(), "Macros", "?", &me, 50 * MINUTE);
    let r1 = answer(&t, &t, "Functions.", &bob, 45 * MINUTE);
    let r2 = answer(&t, &r1, "Why?", &carol, 40 * MINUTE);
    let u = starts(&lisp(), "Lambda", "?", &carol, 35 * MINUTE);
    let mine = answer(&u, &u, "See above.", &me, 30 * MINUTE);
    let r3 = answer(&u, &mine, "Thanks!", &carol, 25 * MINUTE);
    let r4 = answer(&u, &u, &format!("Ask {link}."), &bob, 20 * MINUTE);
    let quoted = format!("bob wrote:\n> Ask {link}.\n\nNo.");
    let r5 = answer(&u, &r4, &quoted, &carol, 15 * MINUTE);
    let note = answer(&u, &u, &format!("{link} was here."), &me, 10 * MINUTE);
    arrive(&k, &[&t, &r1, &r2, &u, &mine, &r3, &r4, &r5, &note]).await;

    let why = |p: &ListedPost| (p.to_your_post, p.in_your_thread, p.mentions_you);
    let all = list(&k, everything()).await;
    let said: Vec<_> = all.posts.iter().map(|p| (p.id, why(p))).collect();
    assert_eq!(
        said,
        [
            (note.id, (false, false, false)),
            (r5.id, (false, false, false)),
            (r4.id, (false, false, true)),
            (r3.id, (true, false, false)),
            (mine.id, (false, false, false)),
            (u.id, (false, false, false)),
            (r2.id, (false, true, false)),
            (r1.id, (true, true, false)),
            (t.id, (false, false, false)),
        ]
    );

    // The same posts as `replies_to_you` lists, and the same said of them.
    let for_you: Vec<&ListedPost> = all.posts.iter().filter(|p| p.for_you()).collect();
    let replies = k.replies_to_you().await.unwrap().replies;
    assert_eq!(for_you.len(), replies.len());
    for (p, r) in for_you.into_iter().zip(&replies) {
        assert_eq!((p.id, p.thread, p.parent), (r.id, r.thread, r.parent));
        assert_eq!((&p.group, &p.subject), (&r.group, &r.subject));
        assert_eq!((&p.author, p.created_at), (&r.author, r.created_at));
        assert_eq!(why(p), (r.to_your_post, r.in_your_thread, r.mentions_you));
        assert_eq!(p.unread, r.unread);
    }
}

#[tokio::test]
async fn a_post_gives_its_text_and_how_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let bob = Keys::generate();
    let t = starts(&lisp(), "Macros", "Macros or functions?", &bob, 4 * HOUR);
    let link = text::mention_url(&me.public_key());
    let body = format!("bob wrote:\n> Macros or functions?\n\nAsk {link},\n*not* me.");
    let r1 = answer(&t, &t, &body, &bob, 3 * HOUR);
    let turn = reply(&t, &r1, "Closures.", Some("Lambda (was: Macros)"), None);
    let r2 = aged(turn.unwrap(), &bob, 2 * HOUR);
    arrive(&k, &[&t, &r1, &r2]).await;

    let found = list(&k, everything()).await;
    let [turn, answer, first] = &found.posts[..] else {
        panic!("{found:?}");
    };
    assert_eq!(first.excerpt, "Macros or functions?");
    assert_eq!((first.thread, first.parent), (t.id, t.id));
    assert_eq!(answer.excerpt, "Ask @alice, not me.");
    assert_eq!(answer.body, body);
    assert_eq!(answer.mentions.len(), 1);
    assert_eq!(answer.mentions[0].person.pubkey, me.public_key());
    assert_eq!(&body[answer.mentions[0].range.clone()], link);
    assert_eq!(answer.subject, "Macros");
    assert_eq!(turn.subject, "Lambda (was: Macros)");

    // Other clients write threads without a subject: it is how the text
    // starts, until the author deletes that.
    let u = starts(&lisp(), "", "Which Lisp?\nI have two.", &bob, 50 * MINUTE);
    let a1 = self::answer(&u, &u, "Scheme.", &me, 40 * MINUTE);
    arrive(&k, &[&u, &a1]).await;
    let found = list(&k, everything()).await;
    let subjects = |l: &PostList| -> Vec<String> {
        let of = l.posts.iter().take(2);
        of.map(|p| p.subject.clone()).collect()
    };
    assert_eq!(subjects(&found), ["Which Lisp?", "Which Lisp?"]);
    // Their texts say the subject already.
    let twice = |p: &&ListedPost| p.starts_with_subject();
    let twice: Vec<EventId> = found.posts.iter().filter(twice).map(|p| p.id).collect();
    assert_eq!(twice, [u.id, t.id]);
    let request = EventBuilder::new(Kind::EventDeletion, "").tag(Tag::event(u.id));
    arrive(&k, &[&aged(request, &bob, 30 * MINUTE)]).await;
    let found = list(&k, everything()).await;
    assert_eq!(ids(&found), [a1.id, r2.id, r1.id, t.id]);
    assert_eq!(found.deleted, 1);
    assert_eq!(subjects(&found), ["(deleted)", "Lambda (was: Macros)"]);
}
