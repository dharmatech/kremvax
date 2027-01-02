//! Exporting the posts stored here to a file or a folder. An export reads
//! only the local store, so most of these tests put the posts there
//! themselves, on days of their own. Two carry an archive to a relay, and
//! sync someone else from that.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Duration;

use common::*;
use kremvax_client::archive::{self, FolderReport};
use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::store::Store;
use kremvax_client::{
    Error, Export, ExportQuery, GroupName, Kremvax, LeftOut, Mute, PostQuery, ProfileUpdate,
    ReadingMode, identity, trust,
};
use nostr_sdk::prelude::*;
use tempfile::TempDir;

/// The first second of these months, in UTC.
const NOVEMBER: u64 = 1_793_491_200;
const DECEMBER: u64 = 1_796_083_200;
const JANUARY: u64 = 1_798_761_600;

fn group(name: &str) -> GroupName {
    GroupName::parse(name).unwrap()
}

/// Alice, who follows comp.lang.lisp, and her key, to write as she would in
/// another client. Nothing she writes here herself is ever sent.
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

fn sign(builder: EventBuilder, keys: &Keys, at: u64) -> Event {
    let builder = builder.custom_created_at(Timestamp::from(at));
    builder.finalize(keys).unwrap()
}

fn starts(group: &GroupName, body: &str, keys: &Keys, at: u64) -> Event {
    sign(thread(group, body, body), keys, at)
}

fn answer(root: &Event, parent: &Event, body: &str, keys: &Keys, at: u64) -> Event {
    sign(reply(root, parent, body, None, None).unwrap(), keys, at)
}

fn likes(post: &Event, keys: &Keys, at: u64) -> Event {
    sign(like(post, None, None), keys, at)
}

fn deletes(events: &[&Event], keys: &Keys, at: u64) -> Event {
    let tags = events.iter().map(|e| Tag::event(e.id));
    let request = EventBuilder::new(Kind::EventDeletion, "").tags(tags);
    sign(request, keys, at)
}

fn called(name: &str, keys: &Keys, at: u64) -> Event {
    let profile = Metadata::new().name(name).as_json();
    sign(EventBuilder::new(Kind::Metadata, profile), keys, at)
}

fn trusts(people: &[&Keys], keys: &Keys, at: u64) -> Event {
    let people: Vec<PublicKey> = people.iter().map(|k| k.public_key()).collect();
    sign(trust::trust_list(&people), keys, at)
}

/// Everything but what was asked to be left out.
fn usual() -> ExportQuery {
    ExportQuery::default()
}

fn all() -> ExportQuery {
    ExportQuery {
        all: true,
        ..usual()
    }
}

fn under(prefix: &str) -> ExportQuery {
    ExportQuery {
        prefix: Some(group(prefix)),
        ..usual()
    }
}

/// Export, and check what holds for every archive: that its counts are
/// right, that it has nothing twice, and the oldest first.
async fn export(k: &Kremvax, query: ExportQuery) -> Export {
    let found = k.export(&query).await.unwrap();
    let events: Vec<&Event> = found.archive.events().collect();
    let count = |kind: Kind| events.iter().filter(|e| e.kind == kind).count();
    assert_eq!(found.posts, count(Kind::Comment));
    assert_eq!(found.likes, count(Kind::Reaction));
    assert_eq!(found.deletion_requests, count(Kind::EventDeletion));
    assert_eq!(found.profiles, count(Kind::Metadata));
    assert_eq!(found.trust_lists, count(Kind::FollowSet));
    let order: Vec<_> = events.iter().map(|e| (e.created_at, e.id)).collect();
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    let authors = events.iter().filter(|e| e.kind == Kind::Comment);
    let authors: BTreeSet<PublicKey> = authors.map(|e| e.pubkey).collect();
    assert_eq!(found.people, authors.len());
    found
}

fn ids<'a>(events: impl IntoIterator<Item = &'a Event>) -> BTreeSet<EventId> {
    events.into_iter().map(|e| e.id).collect()
}

/// What is in an archive.
fn inside(found: &Export) -> BTreeSet<EventId> {
    ids(found.archive.events())
}

/// The files in and under `dir`, without what starts with a dot, and what
/// each says.
fn files(dir: &Path) -> BTreeMap<String, String> {
    fn look(dir: &Path, name: &str, out: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let file = entry.file_name().into_string().unwrap();
            if file.starts_with('.') {
                continue;
            }
            let name = format!("{name}{file}");
            if entry.file_type().unwrap().is_dir() {
                look(&entry.path(), &format!("{name}/"), out);
            } else {
                out.insert(name, fs::read_to_string(entry.path()).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    look(dir, "", &mut out);
    out
}

fn names(dir: &Path) -> Vec<String> {
    files(dir).into_keys().collect()
}

fn lines(text: &str) -> BTreeSet<&str> {
    text.lines().collect()
}

/// A discussion over three months and three groups, of which Alice follows
/// one, with all that can be in an archive.
struct Talk {
    bob: Keys,
    carol: Keys,
    macros: Event,
    why: Event,
    cantata: Event,
    events: Vec<Event>,
}

fn talk(me: &Keys) -> Talk {
    let [bob, carol] = [(); 2].map(|_| Keys::generate());
    let (rust, music) = (group("comp.lang.rust"), group("rec.music"));
    let macros = starts(&lisp(), "Macros?\n\n\"Why\" \\ 🙋 — ünï\t>", &bob, NOVEMBER);
    let why = answer(&macros, &macros, "Why not?", &carol, DECEMBER - 1);
    let mine = answer(&macros, &why, "Both.", me, DECEMBER);
    let traits = starts(&rust, "Traits?", &carol, DECEMBER + DAY);
    let cantata = starts(&music, "Which cantata?", &carol, DECEMBER + DAY);
    let gone = answer(&macros, &macros, "Oops.", &bob, DECEMBER + 2 * DAY);
    let events = vec![
        called("bob", &bob, NOVEMBER - DAY),
        called("carol", &carol, NOVEMBER - DAY),
        trusts(&[&bob], &carol, DECEMBER),
        likes(&macros, &carol, DECEMBER + 3 * DAY),
        likes(&cantata, &bob, DECEMBER + 3 * DAY),
        deletes(&[&gone], &bob, JANUARY),
        macros.clone(),
        why.clone(),
        mine,
        traits,
        cantata.clone(),
        gone,
    ];
    Talk {
        bob,
        carol,
        macros,
        why,
        cantata,
        events,
    }
}

#[tokio::test]
async fn an_archive_has_every_event_as_it_was_signed() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let talk = talk(&me);
    arrive(&k, &talk.events.iter().collect::<Vec<_>>()).await;
    let found = export(&k, usual()).await;
    assert_eq!(
        (
            found.posts,
            found.people,
            found.likes,
            found.deletion_requests
        ),
        (5, 3, 2, 1)
    );
    assert_eq!((found.profiles, found.trust_lists), (2, 1));
    let groups = ["comp.lang.lisp", "comp.lang.rust", "rec.music"].map(group);
    assert_eq!(found.groups, groups);
    let left_out = LeftOut {
        deleted: 1,
        ..LeftOut::default()
    };
    assert_eq!(found.left_out, left_out);

    // Read back, each is what its author signed.
    let file = dir.path().join("kremvax.jsonl");
    let size = found.archive.save_file(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(size, text.len() as u64);
    assert_eq!(text.lines().count(), found.archive.len());
    let back = archive::read(&file).unwrap();
    assert_eq!((back.bad_lines, back.files), (0, 1));
    assert!(back.events.iter().eq(found.archive.events()));
    for event in &back.events {
        event.verify().unwrap();
        let signed = talk.events.iter().find(|e| e.id == event.id).unwrap();
        assert_eq!(event, signed);
        assert_eq!(event.as_json(), signed.as_json());
    }

    // The folder has the same lines, in a file for each group and month.
    let folder = dir.path().join("archive");
    let report = found.archive.save_folder(&folder).unwrap();
    let there = files(&folder);
    let expected = [
        "comp/lang/lisp/2026-11.jsonl",
        "comp/lang/lisp/2026-12.jsonl",
        "comp/lang/lisp/2027-01.jsonl",
        "comp/lang/rust/2026-12.jsonl",
        "people.jsonl",
        "rec/music/2026-12.jsonl",
    ];
    assert!(there.keys().eq(expected.iter()), "{:?}", there.keys());
    assert_eq!((report.files, report.written, report.removed), (6, 6, 0));
    assert_eq!(report.bytes, size);
    let joined: String = there.values().map(String::as_str).collect();
    assert_eq!(joined.len(), text.len());
    assert_eq!(lines(&joined), lines(&text));
    let back = archive::read(&folder).unwrap();
    assert_eq!((back.bad_lines, back.files), (0, 6));
    assert_eq!(ids(&back.events), inside(&found));
    // Oldest first in each. The like is by its own date, in its post's group.
    let november = &there["comp/lang/lisp/2026-11.jsonl"];
    assert_eq!(november.lines().count(), 2);
    assert!(november.starts_with(&format!("{{\"id\":\"{}\"", talk.macros.id)));
    assert_eq!(there["comp/lang/lisp/2026-12.jsonl"].lines().count(), 2);
    assert_eq!(there["rec/music/2026-12.jsonl"].lines().count(), 2);

    // Nobody's post was marked read, and nothing waits to be sent for it.
    let list = k.posts(&PostQuery::default()).await.unwrap();
    assert_eq!(list.unread, 2);
    assert_eq!(k.outbox().unwrap().len(), 1, "Alice's profile");
}

#[tokio::test]
async fn the_same_store_gives_the_same_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    // Many posts of the same second, which arrive in two orders.
    let writers: Vec<Keys> = (0..12).map(|_| Keys::generate()).collect();
    let root = starts(&lisp(), "Macros?", &me, DECEMBER);
    let mut events: Vec<Event> = writers
        .iter()
        .map(|keys| answer(&root, &root, "Hello.", keys, DECEMBER))
        .collect();
    events.extend(writers.iter().map(|keys| likes(&root, keys, DECEMBER)));
    events.extend(writers.iter().map(|keys| called("x", keys, DECEMBER)));
    events.push(root);
    arrive(&k, &events.iter().collect::<Vec<_>>()).await;
    let nowhere = RelayUrl::parse("ws://127.0.0.1:9").unwrap();
    let other = person(&dir, "other", &[nowhere]).await;
    arrive(&other, &events.iter().rev().collect::<Vec<_>>()).await;

    let mut texts = BTreeSet::new();
    for (n, k) in [&k, &k, &other].into_iter().enumerate() {
        let found = export(k, usual()).await;
        assert_eq!(found.archive.len(), 37);
        let file = dir.path().join(format!("{n}.jsonl"));
        found.archive.save_file(&file).unwrap();
        texts.insert(fs::read(&file).unwrap());
        let mut out = Vec::new();
        found.archive.write_to(&mut out).unwrap();
        texts.insert(out);
        // And a folder that has them already isn't touched.
        let report = found.archive.save_folder(&dir.path().join("folder"));
        let report = report.unwrap();
        assert_eq!(report.written, if n == 0 { 2 } else { 0 });
        assert_eq!((report.files, report.removed), (2, 0));
    }
    assert_eq!(texts.len(), 1);
}

/// Load what is at `path` into a relay, and sync someone new from it.
async fn newcomer_from(path: &Path, dir: &TempDir, name: &str) -> (Kremvax, MockRelay) {
    let relay = MockRelay::run().await.unwrap();
    for event in archive::read(path).unwrap().events {
        assert!(relay.add_event(event).await.unwrap().is_success());
    }
    let k = person(dir, name, &[relay.url().await]).await;
    for name in ["comp.lang.rust", "rec.music"] {
        k.subscribe(&group(name)).unwrap();
    }
    sync(&k).await;
    (k, relay)
}

#[tokio::test]
async fn a_relay_filled_from_an_archive_gives_newcomers_the_same_posts() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let talk = talk(&me);
    arrive(&k, &talk.events.iter().collect::<Vec<_>>()).await;
    let found = export(&k, usual()).await;
    let (file, folder) = (dir.path().join("k.jsonl"), dir.path().join("folder"));
    found.archive.save_file(&file).unwrap();
    found.archive.save_folder(&folder).unwrap();

    for (name, path) in [("dave", &file), ("erin", &folder)] {
        let (newcomer, _relay) = newcomer_from(path, &dir, name).await;
        for group in &found.groups {
            let in_group = PostQuery {
                prefix: Some(group.clone()),
                ..PostQuery::default()
            };
            let posts = |list: kremvax_client::PostList| -> Vec<(EventId, String)> {
                let posts = list.posts.into_iter();
                posts.map(|p| (p.id, p.body)).collect()
            };
            let here = posts(k.posts(&in_group).await.unwrap());
            assert!(!here.is_empty());
            assert_eq!(here, posts(newcomer.posts(&in_group).await.unwrap()));
        }
        // With the names and the likes, and exported again, the same events.
        let view = newcomer.thread(&talk.macros.id).await.unwrap();
        assert_eq!(view.posts.len(), 3);
        assert_eq!(view.posts[0].author.name, "bob");
        assert_eq!(view.posts[0].likes.people[0].name, "carol");
        let again = export(&newcomer, usual()).await;
        assert_eq!(again.posts, found.posts);
        // The deleted post never got here, so neither did the request.
        assert!(inside(&again).is_subset(&inside(&found)));
    }
}

#[tokio::test]
async fn what_the_user_does_not_see_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let [bob, carol, dave, eve] = [(); 4].map(|_| Keys::generate());
    let t = starts(&lisp(), "Macros?", &me, NOVEMBER);
    let b1 = answer(&t, &t, "Functions.", &bob, NOVEMBER + 1);
    let mine = answer(&t, &b1, "Why?", &me, NOVEMBER + 2);
    let c1 = answer(&t, &t, "BUY NOW", &carol, NOVEMBER + 3);
    let d1 = answer(&t, &t, "Hm.", &dave, NOVEMBER + 4);
    let u = starts(&lisp(), "Lambda?", &eve, NOVEMBER + 5);
    let b2 = answer(&u, &u, "Yes.", &bob, NOVEMBER + 6);
    let liked = [
        likes(&t, &bob, NOVEMBER + 7),
        likes(&t, &carol, NOVEMBER + 8),
        likes(&t, &dave, NOVEMBER + 9),
        likes(&c1, &bob, NOVEMBER + 10),
    ];
    let names = [("bob", &bob), ("carol", &carol), ("dave", &dave)];
    let names = names.map(|(name, keys)| called(name, keys, NOVEMBER));
    let lists = trusts(&[&dave], &carol, NOVEMBER);
    let mut events = vec![&t, &b1, &mine, &c1, &d1, &u, &b2, &lists];
    events.extend(&liked);
    events.extend(&names);
    arrive(&k, &events).await;
    let everything = export(&k, usual()).await;
    assert_eq!(inside(&everything), ids(events.iter().copied()));
    assert_eq!(everything.left_out, LeftOut::default());

    // Carol is muted, and so is Eve's thread, in which Bob wrote.
    k.mute(Mute::Author(carol.public_key())).await.unwrap();
    k.mute(Mute::Thread(u.id)).await.unwrap();
    let found = export(&k, usual()).await;
    let [bob_is, _, dave_is] = &names;
    let seen = [&t, &b1, &mine, &d1, &liked[0], &liked[2], bob_is, dave_is];
    assert_eq!(inside(&found), ids(seen));
    let muted = |muted| LeftOut {
        muted,
        ..LeftOut::default()
    };
    assert_eq!(found.left_out, muted(3));
    // Nothing in the file is by Carol, or says that she is muted.
    let mut text = Vec::new();
    found.archive.write_to(&mut text).unwrap();
    let text = String::from_utf8(text).unwrap();
    assert!(!text.contains(&carol.public_key().to_hex()));
    assert!(text.contains(&bob.public_key().to_hex()));
    assert_eq!(inside(&export(&k, all()).await), inside(&everything));

    // Alice answered Bob in her thread, so the mode shows him there. Dave is
    // a stranger, and so is his like.
    k.unmute(Mute::Thread(u.id)).await.unwrap();
    for mode in [ReadingMode::Collapse, ReadingMode::Trusted] {
        k.set_reading_mode(mode).unwrap();
        let found = export(&k, usual()).await;
        assert_eq!(found.mode, mode);
        assert_eq!(inside(&found), ids([&t, &b1, &mine, &liked[0], bob_is]));
        let left_out = LeftOut {
            hidden: 3,
            ..muted(1)
        };
        assert_eq!(found.left_out, left_out);
        let found = export(&k, all()).await;
        assert_eq!(inside(&found), inside(&everything));
        assert_eq!(found.left_out, LeftOut::default());
    }

    // Once Alice trusts Bob, his answer in the stranger's thread is in, and
    // with it the post that it answers, or nobody could read it.
    k.trust(bob.public_key()).await.unwrap();
    k.distrust(eve.public_key()).await.unwrap();
    let found = export(&k, usual()).await;
    let seen = [&t, &b1, &mine, &liked[0], bob_is, &u, &b2];
    assert_eq!(inside(&found), ids(seen));
    assert_eq!((found.left_out.hidden, found.left_out.muted), (1, 1));
}

#[tokio::test]
async fn what_is_not_public_never_goes_in() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let bob = Keys::generate();
    let t = starts(&lisp(), "Macros?", &bob, NOVEMBER);
    let marked = |tag: Tag, body: &str| {
        let post = reply(&t, &t, body, None, None).unwrap().tag(tag);
        sign(post, &bob, NOVEMBER + 1)
    };
    let protected = marked(Tag::protected(), "For this relay only.");
    let long_ago = Timestamp::from(NOVEMBER + 2);
    let expired = marked(Tag::expiration(long_ago), "Lunch?");
    let in_a_year = Timestamp::now() + Duration::from_secs(365 * DAY);
    let expires = marked(Tag::expiration(in_a_year), "Later.");
    // The same for a like, a request and a profile.
    let carol = Keys::generate();
    let quiet = sign(
        like(&t, None, None).tag(Tag::protected()),
        &carol,
        NOVEMBER + 3,
    );
    let gone = answer(&t, &t, "Oops.", &carol, NOVEMBER + 4);
    let request = EventBuilder::new(Kind::EventDeletion, "")
        .tags([Tag::event(gone.id), Tag::expiration(long_ago)]);
    let request = sign(request, &carol, NOVEMBER + 5);
    let profile = EventBuilder::new(Kind::Metadata, Metadata::new().name("bob").as_json());
    let profile = sign(profile.tag(Tag::protected()), &bob, NOVEMBER);
    let others = [&t, &protected, &expired, &expires, &quiet, &gone];
    arrive(&k, &others).await;
    arrive(&k, &[&request, &profile]).await;

    // What Alice writes waits for a relay: her profile and a post already,
    // and now a like, a trust list and a request to delete.
    let sent = answer(&t, &t, "Both.", &me, NOVEMBER + 6);
    let sent_too = answer(&t, &t, "Neither.", &me, NOVEMBER + 7);
    arrive(&k, &[&sent, &sent_too]).await;
    let unsent = k.post_reply(&t.id, None, "Not yet.").await.unwrap();
    k.like(&t.id).await.unwrap();
    k.trust(bob.public_key()).await.unwrap();
    k.delete(&sent_too.id).await.unwrap();
    for query in [usual(), all()] {
        let found = export(&k, query).await;
        assert_eq!(inside(&found), ids([&t, &expires, &sent]));
        assert_eq!(
            found.left_out,
            LeftOut {
                deleted: 2,
                unsent: 1,
                protected: 1,
                expired: 1,
                ..LeftOut::default()
            }
        );
    }

    // Once a relay has them, they are public.
    let relay = MockRelay::run().await.unwrap();
    let nowhere = k.relays().remove(0);
    k.add_relay(&relay.url().await).unwrap();
    k.remove_relay(&nowhere).unwrap();
    sync(&k).await;
    assert!(k.outbox().unwrap().is_empty());
    let found = export(&k, usual()).await;
    assert!(inside(&found).contains(&unsent.id));
    assert_eq!(found.posts, 4);
    assert_eq!((found.likes, found.deletion_requests), (1, 1));
    assert_eq!((found.profiles, found.trust_lists), (1, 1));
    assert_eq!(found.left_out.unsent, 0);

    // Her key and her settings are hers.
    let mut text = Vec::new();
    found.archive.write_to(&mut text).unwrap();
    let text = String::from_utf8(text).unwrap();
    assert!(!text.contains(&me.secret_key().to_secret_hex()));
    assert!(!text.contains("nsec1"));
}

#[tokio::test]
async fn likes_go_in_as_show_counts_them() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let [bob, carol, dave] = [(); 3].map(|_| Keys::generate());
    let t = starts(&lisp(), "Macros?", &bob, NOVEMBER);
    let gone = answer(&t, &t, "Oops.", &bob, NOVEMBER + 1);
    // Strict NIP-22 style: it names its parent and the group.
    let loose = [["I", "#comp.lang.lisp"], ["e", &t.id.to_hex()]];
    let loose = loose.map(|t| Tag::parse(t).unwrap());
    let loose = EventBuilder::new(Kind::Comment, "Hi.").tags(loose);
    let loose = sign(loose, &dave, NOVEMBER + 2);
    let react = |with: &str, to: &Event, keys: &Keys, at: u64| {
        let to = Tag::event(to.id);
        sign(EventBuilder::new(Kind::Reaction, with).tag(to), keys, at)
    };
    let first = likes(&t, &carol, NOVEMBER + 3);
    let twice = react("", &t, &carol, NOVEMBER + 4);
    let taken_back = likes(&t, &dave, NOVEMBER + 5);
    let sorry = deletes(&[&taken_back], &dave, NOVEMBER + 6);
    let again = likes(&t, &dave, NOVEMBER + 7);
    let in_loose = react("+", &loose, &me, NOVEMBER + 8);
    let not_likes = [
        react("🤙", &t, &me, NOVEMBER + 9),
        react("-", &t, &me, NOVEMBER + 9),
        likes(&t, &bob, NOVEMBER + 9),
        likes(&gone, &carol, NOVEMBER + 9),
        // Of something that isn't stored.
        likes(&starts(&lisp(), "?", &bob, 1), &carol, NOVEMBER + 9),
    ];
    let request = deletes(&[&gone], &bob, NOVEMBER + 10);
    // Only who wrote something can delete it.
    let meddling = deletes(&[&t, &first, &loose], &me, NOVEMBER + 11);
    let mut events = vec![&t, &gone, &loose, &first, &twice, &taken_back, &sorry];
    events.extend([&again, &in_loose, &request, &meddling]);
    events.extend(&not_likes);
    arrive(&k, &events).await;

    for query in [usual(), all()] {
        let found = export(&k, query).await;
        let expected = [&t, &loose, &first, &again, &in_loose, &sorry, &request];
        assert_eq!(inside(&found), ids(expected));
    }
    let shown = k.thread(&t.id).await.unwrap();
    let counted: usize = shown.posts.iter().map(|p| p.likes.count).sum();
    assert_eq!(counted, 3);

    // A request for what wouldn't be here anyway stays out.
    k.mute(Mute::Author(dave.public_key())).await.unwrap();
    let found = export(&k, usual()).await;
    assert_eq!(inside(&found), ids([&t, &first, &request]));
}

#[tokio::test]
async fn names_go_with_those_who_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let (k, _) = alice(&dir).await;
    let [bob, carol, dave, eve] = [(); 4].map(|_| Keys::generate());
    let Ok(npub) = carol.public_key().to_bech32();
    let t = starts(&lisp(), &format!("Ask nostr:{npub}."), &bob, NOVEMBER);
    let liked = likes(&t, &dave, NOVEMBER + 1);
    let people = [&bob, &carol, &dave, &eve];
    let profiles = people.map(|keys| called("x", keys, NOVEMBER));
    let lists = people.map(|keys| trusts(&[&eve], keys, NOVEMBER));
    // A list of Bob's that is no trust list, from another client.
    let other = EventBuilder::new(Kind::FollowSet, "").tag(Tag::identifier("friends"));
    let other = sign(other, &bob, NOVEMBER);
    let mut events = vec![&t, &liked, &other];
    events.extend(&profiles);
    events.extend(&lists);
    arrive(&k, &events).await;

    let found = export(&k, usual()).await;
    let [bobs, carols, daves, _] = &profiles;
    let expected = [&t, &liked, bobs, carols, daves, &lists[0]];
    assert_eq!(inside(&found), ids(expected));

    // A newer one takes the place of the old one.
    let renamed = called("rob", &bob, DECEMBER);
    arrive(&k, &[&renamed]).await;
    let expected = [&t, &liked, &renamed, carols, daves, &lists[0]];
    assert_eq!(inside(&export(&k, usual()).await), ids(expected));
}

#[tokio::test]
async fn every_group_stored_here_or_one_branch() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let talk = talk(&me);
    arrive(&k, &talk.events.iter().collect::<Vec<_>>()).await;
    // In the other clients Dave uses, `comp` is a hashtag.
    let dave = Keys::generate();
    let hashtag = starts(&group("comp"), "New laptop!", &dave, DECEMBER);
    // The threads he answers in aren't stored.
    let (rust, music) = (group("comp.lang.rust"), group("rec.music"));
    let lost = starts(&rust, "Lost", &dave, DECEMBER);
    let lost = answer(&lost, &lost, "Found.", &dave, DECEMBER);
    let elsewhere = starts(&music, "Lost", &dave, DECEMBER);
    let elsewhere = answer(&elsewhere, &elsewhere, "Found.", &dave, DECEMBER);
    let took_back = deletes(&[&elsewhere], &dave, DECEMBER);
    arrive(&k, &[&hashtag, &lost, &elsewhere, &took_back]).await;

    let found = export(&k, usual()).await;
    assert_eq!((found.posts, found.left_out.without_thread), (5, 1));
    let found = export(&k, under("comp")).await;
    assert_eq!(found.groups, [lisp(), rust.clone()]);
    assert_eq!(
        (found.posts, found.likes, found.deletion_requests),
        (4, 1, 1)
    );
    assert_eq!(
        (found.left_out.deleted, found.left_out.without_thread),
        (1, 1)
    );

    // Alice doesn't follow this one. Bob likes a post there, and Carol wrote it.
    let found = export(&k, under("rec.music")).await;
    let events: Vec<&Event> = found.archive.events().collect();
    assert_eq!((found.posts, found.people, found.likes), (1, 1, 1));
    assert!(ids(events.iter().copied()).contains(&talk.cantata.id));
    let named = events.iter().filter(|e| e.kind == Kind::Metadata);
    let named: BTreeSet<PublicKey> = named.map(|e| e.pubkey).collect();
    let both = [&talk.bob, &talk.carol].map(Keys::public_key);
    assert_eq!(named, both.into_iter().collect());
    assert_eq!(found.left_out, LeftOut::default());
    assert!(export(&k, under("sci")).await.archive.is_empty());

    // A hashtag is a group for those who follow it.
    k.subscribe(&group("comp")).unwrap();
    let found = export(&k, usual()).await;
    assert!(inside(&found).contains(&hashtag.id));
}

#[tokio::test]
async fn a_folder_is_brought_up_to_date() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let talk = talk(&me);
    arrive(&k, &talk.events.iter().collect::<Vec<_>>()).await;
    let folder = dir.path().join("out").join("archive");
    let save = async |query: ExportQuery| -> FolderReport {
        let found = export(&k, query).await;
        let report = found.archive.save_folder(&folder).unwrap();
        // Whatever was there, it is as if it had been made anew.
        let anew = tempfile::tempdir().unwrap();
        let whole = found.archive.save_folder(anew.path()).unwrap();
        assert_eq!(files(&folder), files(anew.path()));
        assert_eq!((report.files, report.bytes), (whole.files, whole.bytes));
        report
    };
    let changed = |report: FolderReport| (report.files, report.written, report.removed);
    assert_eq!(changed(save(usual()).await), (6, 6, 0));
    assert_eq!(changed(save(usual()).await), (6, 0, 0));

    // What may be beside an archive stays.
    fs::create_dir(folder.join(".git")).unwrap();
    let kept = [
        ".git/config",
        "README.md",
        "LICENSE",
        "comp/README",
        "rec/.keep",
    ];
    for name in kept {
        fs::write(folder.join(name), name).unwrap();
    }
    // And what a stopped export was writing goes.
    let leftover = folder.join("rec/music/.2026-12.jsonl.4711.writing");
    fs::write(&leftover, "{\"id\":").unwrap();
    let old: BTreeMap<String, String> = files(&folder);

    // A new post changes one file, and its author's name one more.
    let dave = Keys::generate();
    let hm = answer(&talk.macros, &talk.why, "Hm.", &dave, JANUARY + DAY);
    arrive(&k, &[&hm, &called("dave", &dave, JANUARY)]).await;
    let found = export(&k, usual()).await;
    let report = found.archive.save_folder(&folder).unwrap();
    assert_eq!(changed(report), (6, 2, 0));
    let new = files(&folder);
    let differ: Vec<&String> = new.keys().filter(|f| new[*f] != old[*f]).collect();
    assert_eq!(differ, ["comp/lang/lisp/2027-01.jsonl", "people.jsonl"]);
    assert!(!leftover.exists());

    // Carol deletes the one post of rec.music, which Bob liked, and Bob the
    // first post of his thread. The requests come in January.
    let gone = deletes(&[&talk.cantata], &talk.carol, JANUARY + DAY);
    let gone_too = deletes(&[&talk.macros], &talk.bob, JANUARY + DAY);
    arrive(&k, &[&gone, &gone_too]).await;
    let found = export(&k, usual()).await;
    let report = found.archive.save_folder(&folder).unwrap();
    // The likes of both go too, so nothing is left of rec.music's December.
    assert_eq!((report.files, report.removed), (6, 1));
    let now = files(&folder);
    assert!(!now.contains_key("rec/music/2026-12.jsonl"));
    assert!(now["rec/music/2027-01.jsonl"].contains(&gone.id.to_hex()));
    let joined: String = now.values().map(String::as_str).collect();
    for post in [&talk.cantata, &talk.macros] {
        let line = format!("\"id\":\"{}\"", post.id);
        assert!(!joined.contains(&line), "{line}");
    }
    for name in kept {
        assert_eq!(fs::read_to_string(folder.join(name)).unwrap(), name);
    }

    // With everyone in rec.music muted, its folder goes, but for what
    // somebody put there.
    k.mute(Mute::Author(talk.carol.public_key())).await.unwrap();
    let found = export(&k, usual()).await;
    found.archive.save_folder(&folder).unwrap();
    assert!(!folder.join("rec/music").exists());
    assert!(folder.join("rec/.keep").exists());
}

#[tokio::test]
async fn a_folder_with_something_else_in_it_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let talk = talk(&me);
    arrive(&k, &talk.events.iter().collect::<Vec<_>>()).await;
    let found = export(&k, usual()).await;
    let post = talk.macros.as_json();
    let note = sign(EventBuilder::new(Kind::TextNote, "Hi"), &me, DECEMBER);
    let note = note.as_json();
    let theirs = [
        ("notes.txt", "Milk"),
        ("comp/lang/lisp/macros.lisp", "(defmacro)"),
        ("Photos/2026-12.jsonl", ""),
        ("2026-12.jsonl", ""),
        ("comp/people.jsonl", ""),
        ("comp.lang/2026-12.jsonl", ""),
        // Names that an export gives, and not what it writes.
        ("logs/2026-12.jsonl", "{\"level\":\"info\"}\n"),
        ("comp/lang/lisp/2026-11.jsonl", "<<<<<<< HEAD\n"),
        ("people.jsonl", post.as_str()),
        ("comp/lang/lisp/2026-10.jsonl", post.as_str()),
        ("nostr/notes/2026-12.jsonl", note.as_str()),
    ];
    for (name, text) in theirs {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        let before = files(folder.path());
        match found.archive.save_folder(folder.path()) {
            Err(Error::NotAnArchive {
                path,
                found: Some(found),
            }) => {
                assert_eq!(path, folder.path());
                // A folder is named for itself, if its name is enough.
                assert!(Path::new(name).starts_with(&found), "{name}: {found:?}");
            }
            other => panic!("{name}: {other:?}"),
        }
        assert_eq!(files(folder.path()), before, "{name}");
    }

    // An archive of somebody else's is an archive.
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("comp/lang/lisp/2026-11.jsonl");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("{post}\n")).unwrap();
    found.archive.save_folder(folder.path()).unwrap();
    assert_eq!(names(folder.path()).len(), 6);

    // Nor is anything written through a link, which may lead anywhere.
    #[cfg(unix)]
    {
        let folder = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), folder.path().join("comp")).unwrap();
        let refused = found.archive.save_folder(folder.path());
        assert!(matches!(refused, Err(Error::NotAnArchive { .. })));
        assert!(files(outside.path()).is_empty());
    }

    // A file where the folder should be.
    let file = dir.path().join("file");
    fs::write(&file, "Milk").unwrap();
    let refused = found.archive.save_folder(&file);
    assert!(matches!(refused, Err(Error::File(..))), "{refused:?}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "Milk");
}

#[tokio::test]
async fn a_file_replaces_only_an_archive() {
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    let talk = talk(&me);
    arrive(&k, &talk.events.iter().collect::<Vec<_>>()).await;
    let found = export(&k, usual()).await;
    let path = |name: &str| dir.path().join(name);

    for text in ["Milk", "{\"level\":\"info\"}\n", "\n", "\u{0}\u{1}"] {
        fs::write(path("notes"), text).unwrap();
        let refused = found.archive.save_file(&path("notes"));
        assert!(matches!(
            refused,
            Err(Error::NotAnArchive { found: None, .. })
        ));
        assert_eq!(fs::read_to_string(path("notes")).unwrap(), text);
    }
    fs::create_dir(path("folder")).unwrap();
    let refused = found.archive.save_file(&path("folder"));
    assert!(matches!(
        refused,
        Err(Error::NotAnArchive { found: None, .. })
    ));
    let refused = found.archive.save_file(&path("missing/k.jsonl"));
    assert!(matches!(refused, Err(Error::File(..))), "{refused:?}");

    // An empty one, as `mktemp` makes, and an older archive.
    fs::write(path("k.jsonl"), "").unwrap();
    let size = found.archive.save_file(&path("k.jsonl")).unwrap();
    let less = export(&k, under("rec")).await;
    assert!(less.archive.save_file(&path("k.jsonl")).unwrap() < size);
    // Through a link, the file it points to is replaced, and not the link.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(path("k.jsonl"), path("link")).unwrap();
        found.archive.save_file(&path("link")).unwrap();
        assert!(fs::symlink_metadata(path("link")).unwrap().is_symlink());
        assert_eq!(fs::metadata(path("k.jsonl")).unwrap().len(), size);
    }
    // Nothing else is left behind.
    let beside = fs::read_dir(dir.path()).unwrap();
    let beside = beside.map(|e| e.unwrap().file_name().into_string().unwrap());
    assert!(beside.into_iter().all(|name| !name.starts_with('.')));
}

#[tokio::test]
async fn reading_skips_lines_that_are_no_events() {
    let dir = tempfile::tempdir().unwrap();
    let bob = Keys::generate();
    let good = starts(&lisp(), "Macros?", &bob, NOVEMBER);
    let forged = good.as_json().replace("Macros?", "Macros!");
    let text = format!(
        "{}\r\n\n{forged}\nnot JSON\n{{}}\n  {}",
        good.as_json(),
        likes(&good, &bob, NOVEMBER).as_json()
    );
    let mut bytes = text.into_bytes();
    bytes.extend(b"\n\xff\xfe\n");
    let file = dir.path().join("any name");
    fs::write(&file, &bytes).unwrap();
    let found = archive::read(&file).unwrap();
    assert_eq!((found.events.len(), found.bad_lines), (2, 4));
    assert_eq!(found.events[0], good);

    // In a folder, only the files that say what they are.
    let folder = dir.path().join("folder");
    fs::create_dir_all(folder.join("a/b")).unwrap();
    fs::create_dir_all(folder.join(".git")).unwrap();
    assert_eq!(archive::read(&folder).unwrap().files, 0);
    for name in ["a/b/x.jsonl", "y.jsonl", ".git/z.jsonl", "README.md"] {
        fs::write(folder.join(name), good.as_json()).unwrap();
    }
    let found = archive::read(&folder).unwrap();
    assert_eq!(
        (found.files, found.events.len(), found.bad_lines),
        (2, 2, 0)
    );
    assert!(archive::read(&dir.path().join("missing")).is_err());
}

#[tokio::test]
async fn nobody_has_to_have_a_profile() {
    // Alice's own is new, and waits to be sent.
    let dir = tempfile::tempdir().unwrap();
    let (k, me) = alice(&dir).await;
    k.set_profile(&ProfileUpdate {
        about: Some("Lisp".into()),
        ..ProfileUpdate::default()
    })
    .await
    .unwrap();
    arrive(&k, &[&starts(&lisp(), "Macros?", &me, NOVEMBER)]).await;
    let found = export(&k, usual()).await;
    assert_eq!((found.archive.len(), found.profiles), (1, 0));
    let folder = dir.path().join("archive");
    found.archive.save_folder(&folder).unwrap();
    assert_eq!(names(&folder), ["comp/lang/lisp/2026-11.jsonl"]);
}
