//! How active each group is, worked out from its posts (spec section
//! 3.3). A group exists only through its posts, so this is all a client
//! can know about it: nobody keeps a count.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use nostr::prelude::*;

use crate::group::GroupName;
use crate::post::{Post, classify};

/// Activity in one group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// Threads started in the group.
    pub threads: usize,
    /// Threads started at or after the `recent` time given to [`activity`].
    pub recent_threads: usize,
    /// Threads and replies.
    pub posts: usize,
    /// Posts written at or after the `recent` time.
    pub recent_posts: usize,
    /// Who posted.
    pub authors: BTreeSet<PublicKey>,
    /// When the newest post was written. `None` when there are no posts.
    pub last_post_at: Option<Timestamp>,
    /// Some post in the group carries index tags (see [`index_group`]).
    /// Kremvax writes them; other clients don't. Never set for a top-level
    /// name, whose one index tag is the hashtag other clients write too.
    pub indexed: bool,
}

impl Activity {
    /// How many people posted.
    pub fn people(&self) -> usize {
        self.authors.len()
    }

    /// Add `other`'s posts to these, as for a group and the groups under
    /// it. Someone who posted in both counts once.
    pub fn add(&mut self, other: &Activity) {
        self.threads += other.threads;
        self.recent_threads += other.recent_threads;
        self.posts += other.posts;
        self.recent_posts += other.recent_posts;
        self.authors.extend(other.authors.iter().copied());
        self.last_post_at = self.last_post_at.max(other.last_post_at);
        self.indexed |= other.indexed;
    }
}

/// The group a post's `t` tags name, if they are exactly the index tags
/// of spec section 4.3: one for the group and one for each ancestor, and
/// no other `t` tags.
///
/// "No other" matters: clients such as Amethyst add a `t` tag for every
/// hashtag in a post's text, so a post in their group `xmr` may carry
/// `xmr` among `XMR`, `monero` and `crypto`. That is not an index.
pub fn index_group(event: &Event) -> Option<GroupName> {
    let values: HashSet<&str> = event
        .tags
        .iter()
        .filter(|t| t.kind() == "t")
        .filter_map(|t| t.content())
        .collect();
    let deepest = *values.iter().max_by_key(|v| v.matches('.').count())?;
    let group = GroupName::parse(deepest)
        .ok()
        .filter(|g| g.as_str() == deepest)?;
    let lineage = group.lineage();
    let exact =
        lineage.len() == values.len() && lineage.iter().all(|g| values.contains(g.as_str()));
    exact.then_some(group)
}

/// Activity per group among `events`, which may be any mix of events:
/// anything that is not a thread or a reply (spec section 5.2) is
/// skipped, and an event given twice counts once.
///
/// A post belongs to its group as in spec section 5.4. A reply whose
/// thread is not among `events` counts under the group its index tags
/// name, an estimate until the thread arrives; without index tags it is
/// not counted.
pub fn activity<'a>(
    events: impl IntoIterator<Item = &'a Event>,
    recent: Timestamp,
) -> BTreeMap<GroupName, Activity> {
    let posts: Vec<(&Event, Post)> = events
        .into_iter()
        .filter_map(|e| classify(e).map(|p| (e, p)))
        .collect();
    let thread_groups: HashMap<EventId, &GroupName> = posts
        .iter()
        .filter_map(|(e, p)| match p {
            Post::Thread { group } => Some((e.id, group)),
            _ => None,
        })
        .collect();

    let mut seen = HashSet::new();
    let mut out: BTreeMap<GroupName, Activity> = BTreeMap::new();
    for (event, post) in &posts {
        if !seen.insert(event.id) {
            continue;
        }
        let group = match post {
            Post::Thread { group } | Post::LooseReply { group, .. } => Some(group.clone()),
            Post::Reply { thread, .. } => thread_groups
                .get(thread)
                .map(|g| (*g).clone())
                .or_else(|| index_group(event)),
        };
        let Some(group) = group else {
            continue;
        };
        let recent = event.created_at >= recent;
        let indexed = !group.is_top_level() && index_group(event).as_ref() == Some(&group);
        let a = out.entry(group).or_default();
        if matches!(post, Post::Thread { .. }) {
            a.threads += 1;
            a.recent_threads += usize::from(recent);
        }
        a.posts += 1;
        a.recent_posts += usize::from(recent);
        a.authors.insert(event.pubkey);
        a.last_post_at = a.last_post_at.max(Some(event.created_at));
        a.indexed |= indexed;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::like::like;
    use crate::post::{reply, thread};

    fn name(s: &str) -> GroupName {
        GroupName::parse(s).unwrap()
    }

    fn at(builder: EventBuilder, keys: &Keys, secs: u64) -> Event {
        builder
            .custom_created_at(Timestamp::from(secs))
            .finalize(keys)
            .unwrap()
    }

    /// A thread as another client writes it: the group as root scope, and
    /// whatever `t` tags it likes.
    fn foreign_thread(group: &str, hashtags: &[&str], keys: &Keys, secs: u64) -> Event {
        let id = format!("#{group}");
        let mut tags = vec![
            Tag::parse(["I", &id]).unwrap(),
            Tag::parse(["K", "#"]).unwrap(),
        ];
        tags.extend(hashtags.iter().map(|h| Tag::parse(["t", h]).unwrap()));
        at(
            EventBuilder::new(Kind::Comment, "hi").tags(tags),
            keys,
            secs,
        )
    }

    fn with_t(values: &[&str]) -> Event {
        let tags = values.iter().map(|v| Tag::parse(["t", v]).unwrap());
        EventBuilder::new(Kind::Comment, "x")
            .tags(tags)
            .finalize(&Keys::generate())
            .unwrap()
    }

    #[test]
    fn index_tags_must_be_exactly_a_lineage() {
        let lisp = Some(name("comp.lang.lisp"));
        assert_eq!(
            index_group(&with_t(&["comp", "comp.lang", "comp.lang.lisp"])),
            lisp
        );
        assert_eq!(
            index_group(&with_t(&["comp.lang.lisp", "comp", "comp.lang"])),
            lisp
        );
        assert_eq!(index_group(&with_t(&["asknostr"])), Some(name("asknostr")));
        for not_an_index in [
            &[][..],
            &["comp", "comp.lang.lisp"],
            &["comp", "comp.lang", "comp.lang.lisp", "rust"],
            &["xmr", "XMR", "monero"],
            &["Comp"],
            &["café"],
        ] {
            assert_eq!(index_group(&with_t(not_an_index)), None, "{not_an_index:?}");
        }
    }

    #[test]
    fn counts_threads_posts_and_people() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let lisp = name("comp.lang.lisp");
        let old = at(thread(&lisp, "Old", "x"), &alice, 100);
        let new = at(thread(&lisp, "New", "x"), &bob, 1_000);
        let r1 = at(reply(&old, &old, "a", None, None).unwrap(), &bob, 900);
        let r2 = at(reply(&new, &new, "b", None, None).unwrap(), &alice, 1_100);
        let rust = at(thread(&name("comp.lang.rust"), "R", "x"), &alice, 50);
        let note = at(EventBuilder::new(Kind::TextNote, "gm"), &alice, 2_000);
        // A like carries index tags too, but isn't a post.
        let java = name("comp.lang.java");
        let likes = [&lisp, &java].map(|g| at(like(&old, Some(g), None), &bob, 2_000));

        // Each event twice, as from two relays.
        let mut events = vec![&old, &new, &r1, &r2, &rust, &note, &old, &r2];
        events.extend(&likes);
        let groups = activity(events, Timestamp::from(900));
        assert_eq!(
            groups.keys().map(|g| g.as_str()).collect::<Vec<_>>(),
            ["comp.lang.lisp", "comp.lang.rust"]
        );
        assert_eq!(
            groups[&lisp],
            Activity {
                threads: 2,
                recent_threads: 1,
                posts: 4,
                recent_posts: 3,
                authors: [alice.public_key(), bob.public_key()].into(),
                last_post_at: Some(Timestamp::from(1_100)),
                indexed: true,
            }
        );
        assert_eq!(groups[&name("comp.lang.rust")].recent_posts, 0);
    }

    #[test]
    fn a_reply_without_its_thread_counts_by_its_index_tags() {
        let keys = Keys::generate();
        let lisp = name("comp.lang.lisp");
        let t = at(thread(&lisp, "T", "x"), &keys, 100);
        let r = at(reply(&t, &t, "y", None, None).unwrap(), &keys, 200);
        let groups = activity([&r], Timestamp::from(0));
        assert_eq!(groups[&lisp].posts, 1);
        assert_eq!(groups[&lisp].threads, 0);

        // A reply to another client's thread, without index tags, can't be
        // placed until its thread arrives.
        let foreign = foreign_thread("asknostr", &[], &keys, 100);
        let strict = at(
            EventBuilder::new(Kind::Comment, "y").tags([
                Tag::parse(["E", &foreign.id.to_hex()]).unwrap(),
                Tag::parse(["K", "1111"]).unwrap(),
            ]),
            &keys,
            200,
        );
        assert!(activity([&strict], Timestamp::from(0)).is_empty());
        let both = activity([&strict, &foreign], Timestamp::from(0));
        assert_eq!(both[&name("asknostr")].posts, 2);
    }

    #[test]
    fn groups_from_other_clients_are_not_indexed() {
        let keys = Keys::generate();
        let asknostr = foreign_thread("asknostr", &[], &keys, 100);
        let xmr = foreign_thread("xmr", &["XMR", "xmr", "Monero", "monero"], &keys, 100);
        let loose = at(
            EventBuilder::new(Kind::Comment, "strict NIP-22 reply").tags([
                Tag::parse(["I", "#xmr"]).unwrap(),
                Tag::parse(["K", "#"]).unwrap(),
                Tag::parse(["e", &xmr.id.to_hex()]).unwrap(),
                Tag::parse(["k", "1111"]).unwrap(),
            ]),
            &keys,
            200,
        );
        let groups = activity([&asknostr, &xmr, &loose], Timestamp::from(0));
        assert!(!groups[&name("asknostr")].indexed);
        assert!(!groups[&name("xmr")].indexed);
        assert_eq!(groups[&name("xmr")].posts, 2);
        assert_eq!(groups[&name("xmr")].threads, 1);

        // A thread whose only hashtag is the group's own name has the same
        // `t` tags as a Kremvax post there, and so does a Kremvax reply. In
        // a group with one word, they say nothing.
        let siamstr = foreign_thread("siamstr", &["siamstr"], &keys, 100);
        let answer = at(
            reply(&asknostr, &asknostr, "z", None, None).unwrap(),
            &keys,
            300,
        );
        assert_eq!(index_group(&siamstr), Some(name("siamstr")));
        assert_eq!(index_group(&answer), Some(name("asknostr")));
        let groups = activity([&siamstr, &asknostr, &answer], Timestamp::from(0));
        assert!(!groups[&name("siamstr")].indexed);
        assert!(!groups[&name("asknostr")].indexed);

        // A name with a dot is Kremvax's once a post there has exactly the
        // group's index tags.
        let some = foreign_thread("comp.lang", &["comp.lang"], &keys, 100);
        let groups = activity([&some], Timestamp::from(0));
        assert!(!groups[&name("comp.lang")].indexed);
        let all = foreign_thread("comp.lang", &["comp", "comp.lang"], &keys, 100);
        let groups = activity([&some, &all], Timestamp::from(0));
        assert!(groups[&name("comp.lang")].indexed);
    }
}
