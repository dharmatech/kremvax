//! Reading modes (Phase 3 design, section 8, step 4): how much to show of
//! people the user doesn't know.
//!
//! People stand in this order, strongest first (section 8.2): muted; not
//! trusted, by the user's own choice; trusted by the user; trusted through
//! others, within the trust depth; known; unknown. *Known* is per thread:
//! someone the user, or someone they trust, replied to in that thread. It
//! doesn't pass on: a known person's reply makes nobody else known.
//!
//! The modes, one setting for every group:
//!
//! - **Show everyone** (the default) hides nothing.
//! - **Collapse unknown authors**: in a thread, each run of their posts is
//!   one line that keeps its place and can be shown.
//! - **Trusted only**: their posts are left out of threads and only
//!   counted. One that has replies to show stays as a line, to hold the
//!   tree together.
//!
//! In both, threads started by people the user doesn't know, with no
//! reply anyone else could see, move behind a line at the end of thread
//! lists, and nothing hidden counts as unread or moves a thread up the
//! list. A thread's first post is always shown when the thread is opened.
//!
//! People the user chose not to trust count as unknown, even where someone
//! trusted replied to them. Mutes work as before in every mode: a muted
//! person's posts are stubs, and never count as unknown.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::str::FromStr;

use kremvax_core::{GroupName, Post, classify};
use nostr_sdk::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::mute::Mutes;
use crate::trust::TrustWeb;
use crate::{Kremvax, view};

/// How posts by people the user doesn't know are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadingMode {
    /// Everyone's posts are shown.
    #[default]
    Everyone,
    /// Posts by people the user doesn't know collapse into one line per
    /// run, which can be shown.
    Collapse,
    /// Posts by people the user doesn't know are left out, and counted.
    Trusted,
}

impl ReadingMode {
    /// Every mode, from showing the most to the least.
    pub const ALL: [Self; 3] = [Self::Everyone, Self::Collapse, Self::Trusted];

    /// The mode's name in the config file and on the command line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Everyone => "everyone",
            Self::Collapse => "collapse",
            Self::Trusted => "trusted",
        }
    }

    /// The mode as a setting is labeled.
    pub fn label(self) -> &'static str {
        match self {
            Self::Everyone => "Show everyone",
            Self::Collapse => "Collapse unknown authors",
            Self::Trusted => "Trusted only",
        }
    }

    /// What the mode does, in a sentence.
    pub fn meaning(self) -> &'static str {
        match self {
            Self::Everyone => "Everyone's posts are shown.",
            Self::Collapse => {
                "Posts from people you don't know collapse into one line in threads, and \
                 their threads move to the end of thread lists."
            }
            Self::Trusted => {
                "Posts from people you don't know are left out of threads and only counted, \
                 and their threads move to the end of thread lists."
            }
        }
    }

    /// Whether the mode hides anything.
    pub fn hides(self) -> bool {
        self != Self::Everyone
    }
}

impl fmt::Display for ReadingMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ReadingMode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let wanted = s.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|m| m.as_str() == wanted)
            .ok_or_else(|| Error::ReadingMode(s.to_string()))
    }
}

/// The post a reply answers, as the reply states it.
pub(crate) fn parent_of(event: &Event) -> Option<EventId> {
    match classify(event) {
        Some(Post::Reply { parent, .. } | Post::LooseReply { parent, .. }) => Some(parent),
        _ => None,
    }
}

/// Who a reading mode shows: the user, the people they trust within the
/// trust depth, and in each thread the people those replied to.
pub(crate) struct Reading<'a> {
    pub(crate) mode: ReadingMode,
    me: PublicKey,
    web: &'a TrustWeb,
    mutes: &'a Mutes,
}

/// What a reading mode makes of one thread.
#[derive(Debug, Default)]
pub(crate) struct Judged {
    /// Replies the mode hides.
    pub(crate) hidden: HashSet<EventId>,
    /// Replies by muted people.
    pub(crate) muted: HashSet<EventId>,
    /// The thread goes behind the line at the end of thread lists: the
    /// mode hides whoever started it, and no reply is left to show.
    pub(crate) starter_hidden: bool,
    /// The mode hides whoever started the thread, whatever its replies.
    pub(crate) root_hidden: bool,
}

impl Judged {
    /// The posts that count, of the thread's `events`, the first post
    /// first: all but those of muted people and those the mode hides. The
    /// first post counts though the mode hides whoever wrote it, since the
    /// thread is listed for its replies.
    pub(crate) fn shown<'e>(
        &'e self,
        events: &'e [&'e Event],
        mutes: &'e Mutes,
    ) -> impl Iterator<Item = &'e Event> {
        let (root, replies) = events.split_at(events.len().min(1));
        let root = root.iter().filter(|e| !mutes.author(&e.pubkey));
        let replies = replies
            .iter()
            .filter(|e| !self.muted.contains(&e.id) && !self.hidden.contains(&e.id));
        root.chain(replies).copied()
    }
}

impl<'a> Reading<'a> {
    pub(crate) fn new(
        mode: ReadingMode,
        me: PublicKey,
        web: &'a TrustWeb,
        mutes: &'a Mutes,
    ) -> Self {
        Self {
            mode,
            me,
            web,
            mutes,
        }
    }

    /// Whether `pk`'s replies make known the people they answer: the user
    /// and everyone they trust, unless muted.
    fn vouches(&self, pk: &PublicKey) -> bool {
        !self.mutes.author(pk) && (*pk == self.me || self.web.hops(pk).is_some())
    }

    /// The people known in a thread whose posts are `posts`: those the
    /// user, or someone they trust, replied to there.
    pub(crate) fn known(&self, posts: &[&Event]) -> HashSet<PublicKey> {
        let authors: HashMap<EventId, PublicKey> = posts.iter().map(|e| (e.id, e.pubkey)).collect();
        posts
            .iter()
            .filter(|e| self.vouches(&e.pubkey))
            .filter_map(|e| parent_of(e))
            .filter_map(|parent| authors.get(&parent).copied())
            .collect()
    }

    /// Whether `pk` is someone the user doesn't know, in a thread where
    /// `known` are known: not the user, not trusted, and not known there,
    /// or not trusted by the user's choice. Muted people are left to
    /// mutes.
    pub(crate) fn unknown(&self, pk: &PublicKey, known: &HashSet<PublicKey>) -> bool {
        *pk != self.me
            && !self.mutes.author(pk)
            && self.web.hops(pk).is_none()
            && (self.web.is_distrusted(pk) || !known.contains(pk))
    }

    /// Whether the mode hides a post by `pk` in a thread where `known` are
    /// known.
    pub(crate) fn hides(&self, pk: &PublicKey, known: &HashSet<PublicKey>) -> bool {
        self.mode.hides() && self.unknown(pk, known)
    }

    /// What the mode makes of the thread that `root` starts, with
    /// `replies`.
    pub(crate) fn judge(&self, root: &Event, replies: &[&Event]) -> Judged {
        let mut posts = Vec::with_capacity(replies.len() + 1);
        posts.push(root);
        posts.extend(replies.iter().copied());
        let known = self.known(&posts);
        let mut judged = Judged::default();
        for reply in replies {
            if self.mutes.author(&reply.pubkey) {
                judged.muted.insert(reply.id);
            } else if self.hides(&reply.pubkey, &known) {
                judged.hidden.insert(reply.id);
            }
        }
        judged.root_hidden = self.hides(&root.pubkey, &known);
        judged.starter_hidden =
            judged.root_hidden && judged.hidden.len() + judged.muted.len() == replies.len();
        judged
    }

    /// How many of `posts` the mode hides in each group, counted as for
    /// [`view::GroupSummary::unknown_posts`]: a thread that goes behind the
    /// line with its replies, and elsewhere the replies by people the user
    /// doesn't know. A reply whose thread is not among `posts` is judged by
    /// its author alone, and counted under the group its index tags name.
    /// Groups where nothing is hidden are left out.
    pub(crate) fn hidden_by_group(&self, posts: &[&Event]) -> BTreeMap<GroupName, usize> {
        let by_id: HashMap<EventId, &Event> = posts.iter().map(|e| (e.id, *e)).collect();
        // The thread each post belongs to: stated, or for a strict NIP-22
        // reply, found by following its parents.
        let thread_of = |event: &Event| -> Option<EventId> {
            let mut current = event;
            for _ in 0..kremvax_core::tree::MAX_DEPTH {
                match classify(current)? {
                    Post::Thread { .. } => return Some(current.id),
                    Post::Reply { thread, .. } => return Some(thread),
                    Post::LooseReply { parent, .. } => current = by_id.get(&parent)?,
                }
            }
            None
        };
        let mut threads: HashMap<EventId, Vec<&Event>> = HashMap::new();
        let mut strays: Vec<&Event> = Vec::new();
        for event in posts {
            match thread_of(event) {
                Some(root) if by_id.contains_key(&root) => {
                    let replies = threads.entry(root).or_default();
                    if root != event.id {
                        replies.push(event);
                    }
                }
                _ => strays.push(event),
            }
        }
        let mut out: BTreeMap<GroupName, usize> = BTreeMap::new();
        for (root, replies) in &threads {
            let root = by_id[root];
            let Some(Post::Thread { group }) = classify(root) else {
                continue;
            };
            let judged = self.judge(root, replies);
            let hidden = judged.hidden.len() + usize::from(judged.starter_hidden);
            if hidden > 0 {
                *out.entry(group).or_default() += hidden;
            }
        }
        let nobody = HashSet::new();
        for stray in strays {
            let group = match classify(stray) {
                Some(Post::LooseReply { group, .. }) => Some(group),
                Some(Post::Reply { .. }) => kremvax_core::index_group(stray),
                _ => None,
            };
            if let Some(group) = group
                && self.hides(&stray.pubkey, &nobody)
            {
                *out.entry(group).or_default() += 1;
            }
        }
        out
    }
}

/// One line of a thread as a reading mode shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadLine {
    pub shown: Shown,
    /// The depth in the tree, 0 for the first post.
    pub depth: usize,
    /// Box-drawing prefix for the line, as [`view::PostView::prefix`],
    /// drawn for the lines shown: where the reading mode leaves posts out,
    /// a branch ends at the last line shown.
    pub prefix: String,
    /// Box-drawing prefix for lines under it, as
    /// [`view::PostView::continuation`].
    pub continuation: String,
}

/// What a [`ThreadLine`] shows, by places in [`view::ThreadView::posts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    Post(usize),
    /// Posts the reading mode hides, in a row at one place in the tree:
    /// the first, and any after it at its depth or deeper. Drawn as one
    /// line, such as "3 posts from people you don't know".
    Hidden(Vec<usize>),
}

impl view::ThreadView {
    /// How many posts the reading mode hides.
    pub fn hidden(&self) -> usize {
        self.posts.iter().filter(|p| p.hidden).count()
    }

    /// The thread's lines as its reading mode shows them. In collapse mode,
    /// each run of hidden posts is one [`Shown::Hidden`] line. In trusted
    /// mode, hidden posts are left out, apart from those with a post to show
    /// among their replies: each of those is a line of its own, so the tree
    /// holds together. Muted posts are lines like any other; the caller
    /// draws them as stubs.
    pub fn lines(&self) -> Vec<ThreadLine> {
        if self.mode == ReadingMode::Trusted {
            return self.trusted_lines();
        }
        let mut out: Vec<ThreadLine> = Vec::new();
        // The depth the run in progress started at.
        let mut run: Option<usize> = None;
        for (i, post) in self.posts.iter().enumerate() {
            if !post.hidden {
                run = None;
                out.push(ThreadLine {
                    shown: Shown::Post(i),
                    depth: post.depth,
                    prefix: post.prefix.clone(),
                    continuation: post.continuation.clone(),
                });
                continue;
            }
            match (run, out.last_mut()) {
                (Some(depth), Some(line)) if post.depth >= depth => {
                    if let Shown::Hidden(posts) = &mut line.shown {
                        posts.push(i);
                    }
                    // The line ends a branch when its last post at its
                    // depth does.
                    if post.depth == depth {
                        line.prefix = post.prefix.clone();
                        line.continuation = hidden_continuation(&post.prefix);
                    }
                }
                _ => {
                    run = Some(post.depth);
                    out.push(ThreadLine {
                        shown: Shown::Hidden(vec![i]),
                        depth: post.depth,
                        prefix: post.prefix.clone(),
                        continuation: hidden_continuation(&post.prefix),
                    });
                }
            }
        }
        out
    }

    /// [`ThreadView::lines`] in trusted mode, with the tree drawn again for
    /// the posts left in.
    fn trusted_lines(&self) -> Vec<ThreadLine> {
        let keep = self.leads_to_shown();
        let kept: Vec<usize> = (0..self.posts.len()).filter(|i| keep[*i]).collect();
        // Every post kept has its parent kept, so the depths make a tree.
        let depths: Vec<usize> = kept.iter().map(|i| self.posts[*i].depth).collect();
        let last = last_of_siblings(&depths);
        let mut out = Vec::with_capacity(kept.len());
        // For each depth above the line, whether the post there has more
        // siblings to come, so its branch line goes on down.
        let mut open: Vec<bool> = Vec::new();
        for (n, &i) in kept.iter().enumerate() {
            let depth = depths[n];
            let indent: String = open
                .iter()
                .take(depth.saturating_sub(1))
                .map(|o| if *o { "│  " } else { "   " })
                .collect();
            let has_replies = depths.get(n + 1).is_some_and(|d| *d > depth);
            let down = if has_replies { "│  " } else { "   " };
            let (prefix, continuation) = if depth == 0 {
                (String::new(), down.to_string())
            } else {
                let (branch, along) = if last[n] {
                    ("└─ ", "   ")
                } else {
                    ("├─ ", "│  ")
                };
                (
                    format!("{indent}{branch}"),
                    format!("{indent}{along}{down}"),
                )
            };
            if depth > 0 {
                open.truncate(depth - 1);
                open.push(!last[n]);
            }
            out.push(ThreadLine {
                shown: if self.posts[i].hidden {
                    Shown::Hidden(vec![i])
                } else {
                    Shown::Post(i)
                },
                depth,
                prefix,
                continuation,
            });
        }
        out
    }

    /// For each post, whether it or a reply under it, however deep, is
    /// shown.
    fn leads_to_shown(&self) -> Vec<bool> {
        // Posts are in depth-first order, so a post's replies come right
        // after it, deeper; walking backwards sees them first.
        let mut out = vec![false; self.posts.len()];
        // The shown posts below, by depth, of the subtree being walked.
        let mut below: Vec<bool> = Vec::new();
        for (i, post) in self.posts.iter().enumerate().rev() {
            let under = below
                .get(post.depth + 1..)
                .is_some_and(|d| d.iter().any(|b| *b));
            below.truncate(post.depth + 1);
            below.resize(post.depth + 1, false);
            let leads = !post.hidden || under;
            out[i] = leads;
            below[post.depth] |= leads;
        }
        out
    }
}

impl Kremvax {
    /// The reading mode: [`ReadingMode::Everyone`] unless set.
    pub fn reading_mode(&self) -> ReadingMode {
        self.config().reading_mode.unwrap_or_default()
    }

    /// Change the reading mode, and save it in the config.
    pub fn set_reading_mode(&self, mode: ReadingMode) -> Result<()> {
        self.update_config(|config| config.reading_mode = Some(mode))
    }
}

/// The prefix for lines under a line of hidden posts whose prefix is
/// `prefix`: the tree's lines go on past it.
fn hidden_continuation(prefix: &str) -> String {
    let indent: String = prefix
        .chars()
        .take(prefix.chars().count().saturating_sub(3))
        .collect();
    let along = if prefix.ends_with("├─ ") {
        "│  "
    } else {
        "   "
    };
    format!("{indent}{along}   ")
}

/// For each line of a tree given by its depths, in depth-first order,
/// whether it is the last reply to its parent.
fn last_of_siblings(depths: &[usize]) -> Vec<bool> {
    let mut out = vec![true; depths.len()];
    // For each depth, whether a sibling was seen after the line (walking
    // backwards), within the same parent.
    let mut later: Vec<bool> = Vec::new();
    for (n, &depth) in depths.iter().enumerate().rev() {
        later.truncate(depth + 1);
        later.resize(depth + 1, false);
        out[n] = !later[depth];
        later[depth] = true;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{Author, Likes, PostView, ThreadView};
    use kremvax_core::{GroupName, ThreadTree, reply, thread};

    /// A thread view of this tree, everyone shown, in `mode`:
    ///
    /// ```text
    /// root
    /// ├─ a
    /// │  ├─ a1
    /// │  │  └─ a1x
    /// │  └─ a2
    /// ├─ b
    /// └─ c
    ///    └─ c1
    /// ```
    fn view(mode: ReadingMode) -> ThreadView {
        let k = Keys::generate();
        let g = GroupName::parse("comp.lang.lisp").unwrap();
        let at = |b: EventBuilder, secs: u64| {
            b.custom_created_at(Timestamp::from(secs))
                .finalize(&k)
                .unwrap()
        };
        let root = at(thread(&g, "S", "root"), 10);
        let r = |parent: &Event, text: &str, secs| {
            at(reply(&root, parent, text, None, None).unwrap(), secs)
        };
        let a = r(&root, "a", 20);
        let a1 = r(&a, "a1", 30);
        let a1x = r(&a1, "a1x", 40);
        let a2 = r(&a, "a2", 35);
        let b = r(&root, "b", 50);
        let c = r(&root, "c", 60);
        let c1 = r(&c, "c1", 70);
        let tree = ThreadTree::build(&root, [&a, &a1, &a1x, &a2, &b, &c, &c1]);
        let posts = tree
            .lines()
            .iter()
            .map(|l| PostView {
                id: l.node.event.id,
                author: Author::new(k.public_key(), None),
                created_at: l.node.event.created_at,
                parent: l.node.parent,
                depth: l.depth,
                prefix: l.prefix.clone(),
                continuation: l.continuation.clone(),
                changed_subject: None,
                body: Some(l.node.event.content.clone()),
                missing_parent: false,
                unread: false,
                mine: false,
                pending: false,
                muted: false,
                hidden: false,
                links: vec![],
                mentions: Vec::new(),
                likes: Likes::default(),
            })
            .collect();
        ThreadView {
            id: root.id,
            group: g,
            subject: "S".into(),
            posts,
            muted: None,
            mode,
        }
    }

    /// Each line as its prefix and the bodies it stands for.
    fn drawn(view: &ThreadView) -> Vec<String> {
        view.lines()
            .iter()
            .map(|line| {
                let body = |i: &usize| view.posts[*i].body.clone().unwrap();
                match &line.shown {
                    Shown::Post(i) => format!("{}{}", line.prefix, body(i)),
                    Shown::Hidden(posts) => {
                        let bodies: Vec<String> = posts.iter().map(body).collect();
                        format!("{}[{}]", line.prefix, bodies.join(" "))
                    }
                }
            })
            .collect()
    }

    fn hide(view: &mut ThreadView, bodies: &[&str]) {
        for post in &mut view.posts {
            post.hidden = bodies.contains(&post.body.as_deref().unwrap());
        }
    }

    #[test]
    fn a_tree_with_nothing_left_out_is_drawn_as_before() {
        for mode in ReadingMode::ALL {
            let view = view(mode);
            let lines = view.lines();
            assert_eq!(lines.len(), view.posts.len());
            for (line, post) in lines.iter().zip(&view.posts) {
                assert_eq!(
                    (&line.prefix, &line.continuation),
                    (&post.prefix, &post.continuation),
                    "{mode}"
                );
            }
        }
    }

    #[test]
    fn collapse_makes_each_run_one_line_in_its_place() {
        let mut v = view(ReadingMode::Collapse);
        hide(&mut v, &["a", "a1", "a1x", "b", "c1"]);
        assert_eq!(
            drawn(&v),
            [
                "root",
                "├─ [a a1 a1x]",
                "│  └─ a2",
                "├─ [b]",
                "└─ c",
                "   └─ [c1]"
            ]
        );
        // A run that ends the branch ends it on screen too.
        hide(&mut v, &["b", "c", "c1"]);
        assert_eq!(drawn(&v)[5], "└─ [b c c1]");
        assert_eq!(v.lines()[5].continuation, "      ");
    }

    #[test]
    fn trusted_only_leaves_out_what_leads_nowhere_and_redraws_the_tree() {
        let mut v = view(ReadingMode::Trusted);
        hide(&mut v, &["a", "a1", "a1x", "b", "c", "c1"]);
        assert_eq!(drawn(&v), ["root", "└─ [a]", "   └─ a2"]);
        hide(&mut v, &["a", "a2", "b", "c1"]);
        assert_eq!(
            drawn(&v),
            ["root", "├─ [a]", "│  └─ a1", "│     └─ a1x", "└─ c"]
        );
        assert_eq!(v.lines()[2].continuation, "│     │  ");
        assert_eq!(v.hidden(), 4);
    }

    #[test]
    fn modes_have_names() {
        for mode in ReadingMode::ALL {
            assert_eq!(mode.as_str().parse::<ReadingMode>().unwrap(), mode);
        }
        assert_eq!(
            " Collapse ".parse::<ReadingMode>().unwrap(),
            ReadingMode::Collapse
        );
        assert!(matches!(
            "strangers".parse::<ReadingMode>(),
            Err(Error::ReadingMode(_))
        ));
        assert_eq!(ReadingMode::default(), ReadingMode::Everyone);
        assert!(!ReadingMode::Everyone.hides());
        assert!(ReadingMode::Trusted.hides());
    }
}
