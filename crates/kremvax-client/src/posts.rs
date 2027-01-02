//! Posts in one list, newest first, from however many threads they are in:
//! all of them, or those of one person, in one group or branch of groups,
//! not yet read, or from the last few days.
//!
//! This reads the local store and asks no relay anything. A post is listed
//! as its thread shows it: whether the reading mode hides it depends on who
//! replied to whom there, so posts are judged thread by thread. A reply
//! whose thread isn't stored can't be judged, or shown, and is left out.

use std::collections::{HashMap, HashSet};

use kremvax_core::{GroupName, ThreadTree, display_subject, subject_tag};
use nostr_sdk::prelude::*;

use crate::error::Result;
use crate::explore::{DAY, keeps};
use crate::mute::Mutes;
use crate::reading::{Reading, parent_of};
use crate::replies::Why;
use crate::sync::back;
use crate::text::{self, Linked};
use crate::view::{EXCERPT, ListedPost, Mention, PostList, short_npub};
use crate::{Kremvax, build_trees};

/// Which posts to list: those that pass every filter. The default is every
/// post in the groups the user follows, the user's own included.
#[derive(Debug, Clone, Default)]
pub struct PostQuery {
    /// Only posts in this group and the groups under it, whether the user
    /// follows them or not.
    pub prefix: Option<GroupName>,
    /// Only posts by this person: without a `prefix`, in every group, not
    /// just those the user follows. The reading mode doesn't hide them then,
    /// since the user asked for this person; mutes still apply.
    pub by: Option<PublicKey>,
    /// Only posts by other people, not the user's own.
    pub others: bool,
    /// Only posts the user hasn't read.
    pub unread: bool,
    /// Only posts written in this many days up to now.
    pub days: Option<u64>,
    /// Only the newest so many of those that pass the other filters.
    pub count: Option<usize>,
    /// But at least those down to this one, if it passes them: a list that
    /// is read again keeps what it had, however much came in above it.
    pub down_to: Option<EventId>,
    /// List posts by people the user muted and posts in threads they muted,
    /// too.
    pub muted: bool,
}

/// A stored post, where it is, and what may keep it out of a list.
pub(crate) struct ThreadPost<'a> {
    pub(crate) post: &'a Event,
    /// The first post of its thread, which may be this one.
    pub(crate) root: &'a Event,
    pub(crate) group: &'a GroupName,
    /// Its author deleted it.
    pub(crate) deleted: bool,
    /// The user muted its author or its thread.
    pub(crate) muted: bool,
    /// The reading mode hides it, as a post by someone the user doesn't
    /// know.
    pub(crate) hidden: bool,
}

/// The posts in `trees`, each judged as its thread shows it. `by_id` has
/// every stored post, and `taken_back` what its authors deleted.
pub(crate) fn thread_posts<'a>(
    trees: &'a HashMap<GroupName, Vec<ThreadTree>>,
    by_id: &HashMap<EventId, &'a Event>,
    taken_back: &HashSet<(PublicKey, EventId)>,
    reading: &Reading,
    mutes: &Mutes,
) -> Vec<ThreadPost<'a>> {
    let mut posts = Vec::new();
    for (group, trees) in trees {
        for tree in trees {
            let lines = tree.lines();
            let events: Vec<&Event> = lines.iter().map(|l| &l.node.event).collect();
            let root = by_id[&tree.root];
            let judged = reading.judge(root, &events[1..]);
            let thread_muted = mutes.thread(root).is_some();
            posts.extend(events.into_iter().map(|event| ThreadPost {
                post: by_id[&event.id],
                root,
                group,
                deleted: taken_back.contains(&(event.pubkey, event.id)),
                muted: thread_muted || mutes.author(&event.pubkey),
                hidden: judged.hidden.contains(&event.id)
                    || (event.id == root.id && judged.root_hidden),
            }));
        }
    }
    posts
}

impl Kremvax {
    /// The posts stored locally that `query` asks for, newest first. Reads
    /// only the local store, and marks nothing read.
    pub async fn posts(&self, query: &PostQuery) -> Result<PostList> {
        let me = self.public_key();
        let followed: HashSet<GroupName> = self.subscriptions()?.into_iter().collect();
        let since = query
            .days
            .map(|days| back(Timestamp::now(), days.saturating_mul(DAY)));
        let comments = self.store.comments().await?;
        let by_id: HashMap<EventId, &Event> = comments.iter().map(|e| (e.id, e)).collect();
        // As in Browse, a top-level name is a heading for the groups under
        // it, and a group of its own only for those who follow it.
        let trees = build_trees(&comments, |_, group| match &query.prefix {
            Some(prefix) => group.is_within(prefix) && keeps(group, &followed),
            None if query.by.is_some() => keeps(group, &followed),
            None => followed.contains(group),
        });
        let ids: Vec<EventId> = comments.iter().map(|e| e.id).collect();
        let read = self.state.read_among(&ids)?;
        // What the user wrote elsewhere has no read mark, and is no news.
        let is_unread = |post: &Event| post.pubkey != me && !read.contains(&post.id);
        let asked_for = |post: &Event| {
            query.by.is_none_or(|by| post.pubkey == by)
                && !(query.others && post.pubkey == me)
                && since.is_none_or(|since| post.created_at >= since)
                && (!query.unread || is_unread(post))
        };

        let taken_back = self.store.deletion_requests().await?;
        let (web, mutes) = self.standings().await?;
        let reading = Reading::new(self.reading_mode(), me, &web, &mutes);
        let mut found: Vec<ThreadPost> = Vec::new();
        let (mut muted, mut unknown, mut deleted) = (0, 0, 0);
        let posts = thread_posts(&trees, &by_id, &taken_back, &reading, &mutes);
        for post in posts.into_iter().filter(|p| asked_for(p.post)) {
            // Deleted ones first: nothing brings those back, so the other
            // counts say what the user would see.
            if post.deleted {
                deleted += 1;
            } else if post.muted && !query.muted {
                muted += 1;
            } else if post.hidden && query.by.is_none() {
                unknown += 1;
            } else {
                found.push(post);
            }
        }
        found.sort_by(|a, b| {
            let newest_first = b.post.created_at.cmp(&a.post.created_at);
            newest_first.then(a.post.id.cmp(&b.post.id))
        });
        let total = found.len();
        let unread = found
            .iter()
            .filter(|f| !f.muted && is_unread(f.post))
            .count();
        if let Some(count) = query.count {
            let last = query
                .down_to
                .and_then(|id| found.iter().position(|f| f.post.id == id));
            found.truncate(count.max(last.map_or(0, |at| at + 1)));
        }

        let mentioned: Vec<Vec<_>> = found
            .iter()
            .map(|f| text::mentions(&f.post.content))
            .collect();
        let people = mentioned.iter().flatten().map(|(_, pk)| *pk);
        let authors = found.iter().map(|f| f.post.pubkey);
        let names = self.authors_with(&web, authors.chain(people)).await?;
        let posts = found
            .iter()
            .zip(mentioned)
            .map(|(f, mentioned)| {
                let (post, root) = (f.post, f.root);
                let why = Why::of(post, root, &by_id, &me);
                ListedPost {
                    id: post.id,
                    thread: root.id,
                    parent: parent_of(post).unwrap_or(root.id),
                    group: f.group.clone(),
                    subject: match subject_tag(post) {
                        Some(subject) => subject.to_string(),
                        None if taken_back.contains(&(root.pubkey, root.id)) => {
                            "(deleted)".to_string()
                        }
                        None => display_subject(root),
                    },
                    author: names[&post.pubkey].clone(),
                    created_at: post.created_at,
                    to_your_post: why.to_your_post,
                    in_your_thread: why.in_your_thread,
                    mentions_you: why.mentions_you,
                    unread: is_unread(post),
                    muted: f.muted,
                    excerpt: text::excerpt(&post.content, EXCERPT, |linked| match linked {
                        Linked::Person(pk) => match names.get(&pk) {
                            Some(person) => format!("@{}", person.name),
                            None => format!("@{}", short_npub(&pk)),
                        },
                        Linked::Post(_) => text::A_POST.to_string(),
                    }),
                    body: post.content.clone(),
                    mentions: mentioned
                        .into_iter()
                        .map(|(range, pk)| Mention {
                            range,
                            person: names[&pk].clone(),
                        })
                        .collect(),
                }
            })
            .collect();
        Ok(PostList {
            posts,
            total,
            unread,
            muted,
            unknown,
            deleted,
            mode: reading.mode,
        })
    }
}
