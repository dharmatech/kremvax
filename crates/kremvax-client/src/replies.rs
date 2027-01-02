//! Replies to the user: posts by others that answer one of the user's
//! posts, are in a thread the user started, or mention the user, in any
//! group, whether the user subscribes to it or not.
//!
//! Sync asks every relay for them by their `p` and `P` tags (see the
//! `sync` module); this reads them from the local store. What counts is
//! where a post sits and what it says, not only how it is tagged: a reply
//! counts when the post it answers is the user's, or its thread is, and
//! any post counts when its text mentions the user outside quotes (spec
//! section 4.4), the first post of a thread included. Only when the post
//! a reply answers isn't stored does the reply's own `p` tag decide, and
//! not if the text mentions the user, since a mention is tagged with `p`
//! too.
//!
//! Anyone can tag anyone, so mutes and the reading mode apply as they do
//! in the thread: a reply they hide is counted, not listed. Read marks are
//! the posts' own, so reading a reply in its thread marks it read here.

use std::collections::{HashMap, HashSet};

use kremvax_core::tree::MAX_DEPTH;
use kremvax_core::{GroupName, Post, classify, display_subject, subject_tag};
use nostr_sdk::prelude::*;

use crate::error::Result;
use crate::reading::Reading;
use crate::text::{self, Named};
use crate::view::{RepliesToYou, ReplyToYou, ThreadSummary};
use crate::{Kremvax, build_trees};

/// Why a post is for the user, if it is: at least one holds then.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Why {
    pub(crate) to_your_post: bool,
    pub(crate) in_your_thread: bool,
    pub(crate) mentions_you: bool,
}

impl Why {
    /// Why `event`, in the thread `root` starts, is for `me`. What the user
    /// writes themselves never is.
    pub(crate) fn of(
        event: &Event,
        root: &Event,
        by_id: &HashMap<EventId, &Event>,
        me: &PublicKey,
    ) -> Self {
        if event.pubkey == *me {
            return Self::default();
        }
        let mentions_you = mentions(&event.content, me);
        let to_your_post = match classify(event) {
            Some(Post::Reply { parent, .. } | Post::LooseReply { parent, .. }) => {
                match by_id.get(&parent) {
                    Some(p) => p.pubkey == *me,
                    None => !mentions_you && event.tags.public_keys().any(|pk| pk == *me),
                }
            }
            _ => false,
        };
        Self {
            to_your_post,
            in_your_thread: root.pubkey == *me,
            mentions_you,
        }
    }

    fn any(self) -> bool {
        self.to_your_post || self.in_your_thread || self.mentions_you
    }
}

impl Kremvax {
    /// The replies to the user stored locally, and the threads they are
    /// in (see [`RepliesToYou`]). Reads only the local store.
    pub async fn replies_to_you(&self) -> Result<RepliesToYou> {
        let me = self.public_key();
        let comments = self.store.comments().await?;
        let by_id: HashMap<EventId, &Event> = comments.iter().map(|e| (e.id, e)).collect();

        // Posts by others whose parent or thread is the user's, or that
        // mention the user, and why.
        let mut wanted: HashMap<EventId, Why> = HashMap::new();
        let mut roots: HashSet<EventId> = HashSet::new();
        for event in comments.iter().filter(|e| e.pubkey != me) {
            let Some(root) = root_of(event, &by_id) else {
                continue;
            };
            let why = Why::of(event, root, &by_id, &me);
            if why.any() {
                wanted.insert(event.id, why);
                roots.insert(root.id);
            }
        }

        // Each one as its thread shows it.
        let trees = build_trees(&comments, |root, _| roots.contains(&root.id));
        let (web, mutes) = self.standings().await?;
        let reading = Reading::new(self.reading_mode(), me, &web, &mutes);
        let mut kept: Vec<(&Event, &Event, GroupName)> = Vec::new();
        let (mut muted, mut unknown) = (0, 0);
        for (group, trees) in &trees {
            for tree in trees {
                let lines = tree.lines();
                let root = &lines[0].node.event;
                let replies: Vec<&Event> = lines[1..].iter().map(|l| &l.node.event).collect();
                let judged = reading.judge(root, &replies);
                let thread_muted = mutes.thread(root).is_some();
                // The first post too, when it mentions the user.
                for post in lines.iter().map(|l| &l.node.event) {
                    if !wanted.contains_key(&post.id) {
                        continue;
                    }
                    let is_root = post.id == root.id;
                    if thread_muted || judged.muted.contains(&post.id) {
                        muted += 1;
                    } else if judged.hidden.contains(&post.id) || (is_root && judged.root_hidden) {
                        unknown += 1;
                    } else {
                        kept.push((by_id[&post.id], by_id[&root.id], group.clone()));
                    }
                }
            }
        }
        // A reply its author took back is no longer news.
        let events: Vec<&Event> = kept.iter().map(|(e, ..)| *e).collect();
        let deleted = self.deleted_among(&events).await?;
        kept.retain(|(e, ..)| !deleted.contains(&e.id));
        kept.sort_by(|(a, ..), (b, ..)| b.created_at.cmp(&a.created_at).then(a.id.cmp(&b.id)));

        let ids: Vec<EventId> = kept.iter().map(|(e, ..)| e.id).collect();
        let read = self.state.read_among(&ids)?;
        let names = self
            .authors_with(&web, kept.iter().map(|(e, ..)| e.pubkey))
            .await?;
        let replies: Vec<ReplyToYou> = kept
            .iter()
            .map(|(event, root, group)| ReplyToYou {
                id: event.id,
                thread: root.id,
                parent: match classify(event) {
                    Some(Post::Reply { parent, .. } | Post::LooseReply { parent, .. }) => parent,
                    _ => root.id,
                },
                group: group.clone(),
                subject: subject_tag(event)
                    .map(str::to_string)
                    .unwrap_or_else(|| display_subject(root)),
                author: names[&event.pubkey].clone(),
                created_at: event.created_at,
                to_your_post: wanted[&event.id].to_your_post,
                in_your_thread: wanted[&event.id].in_your_thread,
                mentions_you: wanted[&event.id].mentions_you,
                unread: !read.contains(&event.id),
            })
            .collect();

        // The threads, the one with the newest reply to the user first.
        let newest: HashMap<EventId, Timestamp> = replies
            .iter()
            .rev()
            .map(|r| (r.thread, r.created_at))
            .collect();
        let mut threads: Vec<ThreadSummary> = Vec::new();
        for (group, trees) in trees {
            let held: Vec<_> = trees
                .into_iter()
                .filter(|t| newest.contains_key(&t.root))
                .collect();
            if !held.is_empty() {
                threads.extend(self.summaries(&group, &held, &web, &mutes).await?);
            }
        }
        threads.sort_by(|a, b| {
            newest[&b.id]
                .cmp(&newest[&a.id])
                .then_with(|| a.id.cmp(&b.id))
        });

        Ok(RepliesToYou {
            replies,
            threads,
            muted,
            unknown,
            mode: reading.mode,
        })
    }
}

/// Whether `body` mentions `me` outside quotes: someone else's words,
/// quoted, are not news.
fn mentions(body: &str, me: &PublicKey) -> bool {
    // Most posts mention nobody; skip parsing them.
    (body.contains("nostr:") || body.contains("NOSTR:"))
        && text::names(body)
            .iter()
            .any(|n| !n.quoted && n.what == Named::Link(*me))
}

/// The first post of the thread `event` is in, if it is stored: the
/// thread a reply names, or for a strict NIP-22 reply, the one found by
/// following its parents.
pub(crate) fn root_of<'a>(
    event: &'a Event,
    by_id: &HashMap<EventId, &'a Event>,
) -> Option<&'a Event> {
    let mut current = event;
    for _ in 0..MAX_DEPTH {
        let next = match classify(current)? {
            Post::Thread { .. } => return Some(current),
            Post::Reply { thread, .. } => thread,
            Post::LooseReply { parent, .. } => parent,
        };
        current = by_id.get(&next)?;
    }
    None
}
