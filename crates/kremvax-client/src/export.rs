//! Choosing what goes into an archive of the posts stored here
//! ([`crate::archive`], `docs/design/post-archive.md`).
//!
//! This reads the local store, asks no relay anything and marks nothing
//! read. The posts are those of every group stored here, as
//! [`Kremvax::posts`] finds them, less what the user muted and what their
//! reading mode hides. With them go what belongs to them: the profiles and
//! trust lists of their authors, the likes `show` would count, and the
//! requests to delete what would be here otherwise, so that a copy elsewhere
//! is deleted too.
//!
//! An archive is for everybody, so three kinds of event never go in, whatever
//! the user asks for: those no relay has accepted yet, which aren't public;
//! those only their author may pass on (NIP-70); and expired ones (NIP-40).

use std::collections::{BTreeSet, HashMap, HashSet};

use kremvax_core::{GroupName, Post, classify, index_group, liked};
use nostr_sdk::prelude::*;

use crate::archive::{Archive, Placed};
use crate::error::Result;
use crate::explore::keeps;
use crate::posts::{ThreadPost, thread_posts};
use crate::reading::{Reading, ReadingMode};
use crate::replies::root_of;
use crate::trust::{TRUST_LIST_ID, TRUST_LIST_KIND};
use crate::{Kremvax, build_trees, text};

/// What to export. The default is every group stored here, followed or not.
#[derive(Debug, Clone, Default)]
pub struct ExportQuery {
    /// Only this group and the groups under it.
    pub prefix: Option<GroupName>,
    /// Also posts and likes by people the user muted, posts in threads they
    /// muted, and what their reading mode hides.
    pub all: bool,
}

/// An archive, and what is in it.
#[derive(Debug, Clone)]
pub struct Export {
    pub archive: Archive,
    pub posts: usize,
    /// How many people wrote those.
    pub people: usize,
    /// The groups they are in, by name.
    pub groups: Vec<GroupName>,
    pub likes: usize,
    pub deletion_requests: usize,
    pub profiles: usize,
    pub trust_lists: usize,
    pub left_out: LeftOut,
    /// The reading mode, which decides what is hidden.
    pub mode: ReadingMode,
}

/// The posts that are stored here and not in the archive, each counted once,
/// by why. The first two are what [`ExportQuery::all`] would add.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// By people the user muted, or in threads they muted.
    pub muted: usize,
    /// By people the user doesn't know, and the reading mode hides them.
    pub hidden: usize,
    /// Deleted by their authors.
    pub deleted: usize,
    /// Waiting for a relay to accept them.
    pub unsent: usize,
    /// For their author alone to pass on.
    pub protected: usize,
    pub expired: usize,
    /// Replies whose thread isn't stored, so that nobody could show them.
    pub without_thread: usize,
}

/// Why an event can't go in, whatever the user asks for.
enum Never {
    Unsent,
    Protected,
    Expired,
}

impl Never {
    fn of(event: &Event, unsent: &HashSet<EventId>) -> Option<Self> {
        if unsent.contains(&event.id) {
            Some(Self::Unsent)
        } else if event.is_protected() {
            Some(Self::Protected)
        } else if event.is_expired() {
            Some(Self::Expired)
        } else {
            None
        }
    }
}

impl Kremvax {
    /// The posts stored here that `query` asks for, and what belongs to
    /// them, for an archive that anyone may have.
    pub async fn export(&self, query: &ExportQuery) -> Result<Export> {
        let followed: HashSet<GroupName> = self.subscriptions()?.into_iter().collect();
        let comments = self.store.comments().await?;
        let reactions = self.store.reactions().await?;
        let profiles = self.store.query(Filter::new().kind(Kind::Metadata)).await?;
        let trust_lists = Filter::new()
            .kind(TRUST_LIST_KIND)
            .identifier(TRUST_LIST_ID);
        let trust_lists = self.store.query(trust_lists).await?;
        // After the posts and the likes, so that none goes in whose deletion
        // comes in just now.
        let requests = self
            .store
            .query(Filter::new().kind(Kind::EventDeletion))
            .await?;
        let taken_back: HashSet<(PublicKey, EventId)> = requests
            .iter()
            .flat_map(|r| r.tags.event_ids().map(|id| (r.pubkey, id)))
            .collect();
        // Last of all. What the user wrote is stored first and queued at once,
        // and leaves the outbox only when a relay has it, so whatever was
        // read above and isn't public is in here.
        let unsent = self.state.outbox_ids()?;
        let public = |event: &Event| Never::of(event, &unsent).is_none();

        let by_id: HashMap<EventId, &Event> = comments.iter().map(|e| (e.id, e)).collect();
        let covers = |group: &GroupName| {
            query.prefix.as_ref().is_none_or(|p| group.is_within(p)) && keeps(group, &followed)
        };
        let trees = build_trees(&comments, |_, group| covers(group));
        let (web, mutes) = self.standings().await?;
        let reading = Reading::new(self.reading_mode(), self.public_key(), &web, &mutes);
        let posts = thread_posts(&trees, &by_id, &taken_back, &reading, &mutes);

        let mut out = Chosen::default();
        let mut left_out = LeftOut::default();
        // Threads with an answer that goes in. Without the first post nobody
        // could show those, so it goes in too though the reading mode hides
        // whoever wrote it, as the thread's own screen shows it.
        let answered: HashSet<EventId> = posts
            .iter()
            .filter(|p| p.post.id != p.root.id && !p.deleted && !p.muted && !p.hidden)
            .filter(|p| public(p.post))
            .map(|p| p.root.id)
            .collect();
        let hidden =
            |p: &ThreadPost| p.hidden && !(p.post.id == p.root.id && answered.contains(&p.root.id));
        // The posts that are in, and the deleted ones that would be.
        let mut asked_for: HashMap<EventId, &ThreadPost> = HashMap::new();
        let mut authors: HashSet<PublicKey> = HashSet::new();
        let mut groups: BTreeSet<&GroupName> = BTreeSet::new();
        for p in &posts {
            let wanted = query.all || !(p.muted || hidden(p));
            // Those that nothing brings back first, so that the other counts
            // say what asking for all would add.
            if p.deleted {
                left_out.deleted += 1;
                if wanted {
                    asked_for.insert(p.post.id, p);
                }
                continue;
            }
            match Never::of(p.post, &unsent) {
                Some(Never::Unsent) => left_out.unsent += 1,
                Some(Never::Protected) => left_out.protected += 1,
                Some(Never::Expired) => left_out.expired += 1,
                None if wanted => {
                    asked_for.insert(p.post.id, p);
                    authors.insert(p.post.pubkey);
                    groups.insert(p.group);
                    out.posts.push((p.post.clone(), Some(p.group.clone())));
                }
                None if p.muted => left_out.muted += 1,
                None => left_out.hidden += 1,
            }
        }
        left_out.without_thread = comments
            .iter()
            .filter(|e| !taken_back.contains(&(e.pubkey, e.id)))
            .filter(|e| root_of(e, &by_id).is_none())
            .filter(|e| match classify(e) {
                Some(Post::LooseReply { group, .. }) => covers(&group),
                Some(Post::Reply { .. }) => match index_group(e) {
                    Some(group) => covers(&group),
                    None => query.prefix.is_none(),
                },
                _ => false,
            })
            .count();

        // Likes, as `likers` counts them: one for each person and post, the
        // first they made and haven't taken back.
        let known = known_people(&reading, &posts, &asked_for);
        let mut likes: Vec<(&Event, &ThreadPost)> = reactions
            .iter()
            .filter_map(|like| Some((like, *asked_for.get(&liked(like)?)?)))
            .filter(|(like, p)| {
                let by = &like.pubkey;
                let counts = !mutes.author(by) && !reading.hides(by, &known[&p.root.id]);
                *by != p.post.pubkey && (query.all || counts)
            })
            .collect();
        likes.sort_by_key(|(like, _)| (like.created_at, like.id));
        // What was deleted, with who may have asked for that, and the group.
        let mut gone: HashMap<(EventId, PublicKey), &GroupName> = asked_for
            .values()
            .filter(|p| p.deleted)
            .map(|p| ((p.post.id, p.post.pubkey), p.group))
            .collect();
        let mut counted: HashSet<(EventId, PublicKey)> = HashSet::new();
        for (like, p) in likes {
            if taken_back.contains(&(like.pubkey, like.id)) {
                gone.insert((like.id, like.pubkey), p.group);
            } else if !p.deleted && public(like) && counted.insert((p.post.id, like.pubkey)) {
                out.likes.push((like.clone(), Some(p.group.clone())));
            }
        }
        for request in requests.iter().filter(|r| public(r)) {
            // One that names posts in several groups goes with the first.
            let mut named = request.tags.event_ids();
            if let Some(group) = named.find_map(|id| gone.get(&(id, request.pubkey))) {
                out.requests.push((request.clone(), Some((*group).clone())));
            }
        }

        // Everyone whose name a reader needs: who wrote, who is mentioned,
        // and who likes something.
        let mut named = authors.clone();
        for (post, _) in &out.posts {
            named.extend(text::mentions(&post.content).into_iter().map(|(_, pk)| pk));
        }
        named.extend(out.likes.iter().map(|(like, _)| like.pubkey));
        let newest = |events: Vec<Event>, of: &HashSet<PublicKey>| -> Vec<Placed> {
            newest_of_each(events.into_iter().filter(|e| of.contains(&e.pubkey)))
                .into_iter()
                .filter(|e| public(e))
                .map(|e| (e, None))
                .collect()
        };
        out.profiles = newest(profiles, &named);
        out.trust_lists = newest(trust_lists, &authors);

        Ok(Export {
            posts: out.posts.len(),
            people: authors.len(),
            groups: groups.into_iter().cloned().collect(),
            likes: out.likes.len(),
            deletion_requests: out.requests.len(),
            profiles: out.profiles.len(),
            trust_lists: out.trust_lists.len(),
            left_out,
            mode: reading.mode,
            archive: Archive::new(out.events()),
        })
    }
}

/// The events chosen so far, each with its place.
#[derive(Default)]
struct Chosen {
    posts: Vec<Placed>,
    likes: Vec<Placed>,
    requests: Vec<Placed>,
    profiles: Vec<Placed>,
    trust_lists: Vec<Placed>,
}

impl Chosen {
    fn events(self) -> Vec<Placed> {
        [
            self.posts,
            self.likes,
            self.requests,
            self.profiles,
            self.trust_lists,
        ]
        .concat()
    }
}

/// Who is known in each thread that has one of `asked_for`, by its first
/// post: whose likes count depends on it.
fn known_people(
    reading: &Reading,
    posts: &[ThreadPost],
    asked_for: &HashMap<EventId, &ThreadPost>,
) -> HashMap<EventId, HashSet<PublicKey>> {
    let mut threads: HashMap<EventId, Vec<&Event>> =
        asked_for.values().map(|p| (p.root.id, vec![])).collect();
    for p in posts {
        if let Some(thread) = threads.get_mut(&p.root.id) {
            thread.push(p.post);
        }
    }
    threads
        .into_iter()
        .map(|(root, posts)| (root, reading.known(&posts)))
        .collect()
}

/// The newest event of each author. Of two with the same date, the one with
/// the lower id, as NIP-01 says for what is replaced.
fn newest_of_each(events: impl Iterator<Item = Event>) -> Vec<Event> {
    let age = |e: &Event| (std::cmp::Reverse(e.created_at), e.id);
    let mut newest: HashMap<PublicKey, Event> = HashMap::new();
    for event in events {
        match newest.get(&event.pubkey) {
            Some(other) if age(other) <= age(&event) => {}
            _ => {
                newest.insert(event.pubkey, event);
            }
        }
    }
    newest.into_values().collect()
}
