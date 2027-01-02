//! Plain data for screens: what the CLI prints and the GUI will draw.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use kremvax_core::{GroupName, GroupNode};
use nostr_sdk::prelude::*;

use crate::mute::Muted;
use crate::reading::ReadingMode;
use crate::text::Linked;

/// Longest profile name shown.
const MAX_NAME_CHARS: usize = 40;

/// Who wrote a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    pub pubkey: PublicKey,
    /// The profile name (kind 0) when known, otherwise a short npub.
    /// Anyone can copy anyone's name: only `pubkey` says who this is.
    pub name: String,
    /// The user trusts this person, directly or through the trust lists
    /// of people they trust, within the trust depth (Phase 3 design,
    /// section 8, steps 2 and 3). Set from the key, never from the name,
    /// so a copied profile doesn't carry it.
    pub trusted: bool,
    /// For trust through others, whom it came through, nearest the user
    /// first, along the shortest path: `[bob]` when the user trusts bob
    /// and bob's list names this person. Empty when the user trusts them
    /// directly, or doesn't trust them.
    pub via: Vec<Voucher>,
    /// The user chose not to trust this person. Private; it overrides
    /// trust through others.
    pub distrusted: bool,
    /// Goes by a name (display name or name) of someone the user trusts
    /// more closely: this person isn't trusted, or is trusted through more
    /// people. Perhaps a copy of them.
    pub shares_trusted_name: bool,
}

/// Someone a trust path goes through: a trusted person whose trust list
/// passed trust on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voucher {
    pub pubkey: PublicKey,
    /// As [`Author::name`].
    pub name: String,
}

impl Author {
    /// An author not trusted; [`crate::Kremvax`] sets `trusted` when it
    /// names people.
    pub fn new(pubkey: PublicKey, profile: Option<&Metadata>) -> Self {
        let name = profile
            .and_then(profile_name)
            .unwrap_or_else(|| short_npub(&pubkey));
        Self {
            pubkey,
            name,
            trusted: false,
            via: Vec::new(),
            distrusted: false,
            shares_trusted_name: false,
        }
    }

    /// Whether the user trusts this person themselves, not through others.
    pub fn trusted_directly(&self) -> bool {
        self.trusted && self.via.is_empty()
    }

    /// For trust through others, the names it came through, such as `bob`
    /// or `alice → bob`; `None` otherwise.
    pub fn trust_path(&self) -> Option<String> {
        if !self.trusted || self.via.is_empty() {
            return None;
        }
        Some(
            self.via
                .iter()
                .map(|v| v.name.as_str())
                .collect::<Vec<_>>()
                .join(" → "),
        )
    }

    /// Whether a stored profile gave a name; otherwise `name` is a short
    /// npub.
    pub fn is_named(&self) -> bool {
        self.name != short_npub(&self.pubkey)
    }

    /// The full `npub1…` key.
    pub fn npub(&self) -> String {
        self.pubkey
            .to_bech32()
            .unwrap_or_else(|_| self.pubkey.to_hex())
    }
}

/// A profile's display name, then its name, cleaned for showing on one
/// line. `None` if it has neither.
pub fn profile_name(profile: &Metadata) -> Option<String> {
    [&profile.display_name, &profile.name]
        .into_iter()
        .flatten()
        .map(|n| shown_name(n))
        .find(|n| !n.is_empty())
}

/// A name from a profile, cleaned for showing on one line.
pub(crate) fn shown_name(name: &str) -> String {
    one_line(name, MAX_NAME_CHARS)
}

/// A name as it is compared: one line, without regard to case.
pub(crate) fn fold_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A profile's display name and name, as they are compared, leaving out
/// empty ones.
pub(crate) fn folded_names(profile: &Metadata) -> Vec<String> {
    [&profile.display_name, &profile.name]
        .into_iter()
        .flatten()
        .map(|n| fold_name(n))
        .filter(|n| !n.is_empty())
        .collect()
}

/// `npub1abcdefg…wxyz`: enough to tell people apart at a glance.
pub fn short_npub(pubkey: &PublicKey) -> String {
    let npub = pubkey.to_bech32().unwrap_or_else(|_| pubkey.to_hex());
    let chars: Vec<char> = npub.chars().collect();
    if chars.len() <= 16 {
        return npub;
    }
    let head: String = chars[..11].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

/// The first 8 hex digits of an event id, as shown in lists.
pub fn short_id(id: &EventId) -> String {
    id.to_hex()[..8].to_string()
}

/// `2026-12-13`, in UTC.
pub fn utc_date(t: Timestamp) -> String {
    let (y, m, d, _, _) = civil(t);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `2026-12-13 03:14 UTC`.
pub fn utc_datetime(t: Timestamp) -> String {
    format!("{} UTC", utc_minute(t))
}

/// `2026-12-13 03:14`, in UTC, for a column whose heading says so.
pub fn utc_minute(t: Timestamp) -> String {
    let (y, m, d, hh, mm) = civil(t);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}")
}

/// `03:14 UTC` for a time today, otherwise as [`utc_datetime`].
pub fn utc_time(t: Timestamp, now: Timestamp) -> String {
    if utc_date(t) == utc_date(now) {
        let (_, _, _, hh, mm) = civil(t);
        format!("{hh:02}:{mm:02} UTC")
    } else {
        utc_datetime(t)
    }
}

/// Year, month, day, hour and minute of a timestamp, in UTC.
fn civil(t: Timestamp) -> (i64, u32, u32, u32, u32) {
    let secs = t.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, (rem / 3_600) as u32, (rem % 3_600 / 60) as u32)
}

/// `14:03` for a time earlier the same day as `now` (UTC), otherwise
/// `2026-12-13`. For lists, where a full date and time is too wide.
pub fn list_time(t: Timestamp, now: Timestamp) -> String {
    let (y, m, d, hh, mm) = civil(t);
    let (ny, nm, nd, _, _) = civil(now);
    if (y, m, d) == (ny, nm, nd) {
        format!("{hh:02}:{mm:02}")
    } else {
        utc_date(t)
    }
}

/// `14:03` for a time earlier the same day as `now` (UTC), otherwise
/// `2026-12-13 14:03`. For lists of posts: with only the date, as
/// [`list_time`] has it, all of a day's posts would say the same.
pub fn post_time(t: Timestamp, now: Timestamp) -> String {
    if utc_date(t) == utc_date(now) {
        list_time(t, now)
    } else {
        utc_minute(t)
    }
}

/// What an event of the user's is, in a few words, such as
/// `thread in comp.lang.lisp: "Macros"` or `reply: "Functions first…"`.
/// For lists of posts waiting to be sent.
pub fn describe_event(event: &Event) -> String {
    match event.kind {
        Kind::Comment => match kremvax_core::classify(event) {
            Some(kremvax_core::Post::Thread { group }) => format!(
                "thread in {group}: \"{}\"",
                one_line(&kremvax_core::display_subject(event), 60)
            ),
            _ => format!("reply: \"{}\"", one_line(&event.content, 60)),
        },
        Kind::Metadata => "profile".to_string(),
        Kind::Reaction if kremvax_core::liked(event).is_some() => "like".to_string(),
        Kind::EventDeletion if deletes_a_reaction(event) => "taking back a like".to_string(),
        Kind::EventDeletion => "deletion request".to_string(),
        Kind::FollowSet if crate::trust::is_trust_list(event) => {
            match crate::trust::trusted_in(event).len() {
                1 => "trust list, 1 person".to_string(),
                n => format!("trust list, {n} people"),
            }
        }
        other => format!("kind {}", other.as_u16()),
    }
}

/// Whether a deletion request says (`k`) that it is for a reaction. The
/// only reactions Kremvax makes, and so deletes, are likes.
fn deletes_a_reaction(request: &Event) -> bool {
    let reaction = Kind::Reaction.as_u16().to_string();
    request
        .tags
        .iter()
        .any(|t| t.kind() == "k" && t.content() == Some(reaction.as_str()))
}

/// Collapse whitespace and cut to `max` characters.
pub(crate) fn one_line(text: &str, max: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = joined.chars().take(max).collect();
    if joined.chars().count() > max {
        out.push('…');
    }
    out
}

/// The longest [`LikedPost::excerpt`], in characters: enough to tell a post
/// from its author's others.
pub(crate) const LIKED_EXCERPT: usize = 120;

/// The longest [`PostView::excerpt`] and [`ListedPost::excerpt`], in
/// characters: more than fits on a line, which a client cuts off where it
/// ends.
pub(crate) const EXCERPT: usize = 240;

/// A subscribed group and how much is in it locally, muted threads and
/// posts, and those the reading mode hides, left out.
#[derive(Debug, Clone)]
pub struct GroupSummary {
    pub group: GroupName,
    pub threads: usize,
    pub posts: usize,
    pub unread: usize,
    /// Threads the reading mode moves behind the line at the end of the
    /// thread list: started by people the user doesn't know, with nothing
    /// else to show.
    pub unknown_threads: usize,
    /// Posts the reading mode hides: those threads, and replies by people
    /// the user doesn't know in the others.
    pub unknown_posts: usize,
}

/// What Browse shows: the groups with posts stored locally, and the
/// subscribed groups, each as a tree of names (spec section 3).
#[derive(Debug, Clone)]
pub struct BrowseList {
    /// Posts written in this many days count as recent.
    pub recent_days: u64,
    /// Groups with Kremvax posts (posts with index tags, spec 4.3),
    /// subscribed groups, and the branches above them. Each has a dot in its
    /// name: a top-level name is only a branch here, whatever is posted to
    /// it from other Nostr clients.
    pub groups: Vec<GroupNode>,
    /// The groups you subscribe to, those with a top-level name included.
    pub subscribed: BTreeSet<GroupName>,
    /// The reading mode the counts below were made for.
    pub mode: ReadingMode,
    /// For each group, how many of its posts the reading mode hides (as
    /// [`GroupSummary::unknown_posts`]). Groups where it hides none are
    /// left out. The activity counts include them: Browse is for finding
    /// groups, and in a group nobody you know posts in, everyone is
    /// unknown.
    pub unknown: BTreeMap<GroupName, usize>,
}

impl BrowseList {
    /// The node for `group`.
    pub fn find(&self, group: &GroupName) -> Option<&GroupNode> {
        kremvax_core::hierarchy::find(&self.groups, group)
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Whether `node` is a group the user subscribes to. False for a
    /// top-level name: its line stands for the groups under it.
    pub fn follows(&self, node: &GroupNode) -> bool {
        node.own.is_some() && self.subscribed.contains(&node.group)
    }

    /// How many posts the reading mode hides in `node` and every group
    /// under it.
    pub fn unknown_in(&self, node: &GroupNode) -> usize {
        node.walk()
            .into_iter()
            .map(|n| self.unknown.get(&n.group).copied().unwrap_or(0))
            .sum()
    }
}

/// One line of a newsreader-style thread list.
#[derive(Debug, Clone)]
pub struct ThreadSummary {
    pub id: EventId,
    pub group: GroupName,
    pub author: Author,
    pub created_at: Timestamp,
    /// Newest post in the thread.
    pub last_post_at: Timestamp,
    /// The thread's subject (spec section 5.5).
    pub subject: String,
    /// Replies, apart from those by muted authors and those the reading
    /// mode hides.
    pub replies: usize,
    /// Posts in the thread not yet read, the first post included and
    /// posts by muted authors, or hidden by the reading mode, left out.
    pub unread: usize,
    /// Replies by muted authors. They don't count as replies or unread,
    /// and don't move the thread up the list.
    pub hidden: usize,
    /// Replies the reading mode hides: by people the user doesn't know.
    /// Like muted replies, they don't count as replies or unread, and
    /// don't move the thread up the list.
    pub unknown: usize,
    /// Why the thread is hidden from thread lists, if it is.
    pub muted: Option<Muted>,
    /// The reading mode moves the thread behind a line at the end of
    /// thread lists: someone the user doesn't know started it, and no
    /// reply is left to show. Never set for a muted thread.
    pub unknown_starter: bool,
}

/// A reply to the user: a post by someone else that answers one of the
/// user's posts, is in a thread the user started, or mentions the user,
/// in any group.
#[derive(Debug, Clone)]
pub struct ReplyToYou {
    pub id: EventId,
    /// The thread's first post.
    pub thread: EventId,
    /// The post it answers.
    pub parent: EventId,
    pub group: GroupName,
    /// Its subject: its own, or else the thread's (spec section 5.5).
    pub subject: String,
    pub author: Author,
    pub created_at: Timestamp,
    /// It answers one of the user's posts.
    pub to_your_post: bool,
    /// It is in a thread the user started.
    pub in_your_thread: bool,
    /// Its text mentions the user outside quotes (spec section 4.4). It
    /// may be the first post of a thread, whose `thread` and `parent` are
    /// then its own id.
    pub mentions_you: bool,
    pub unread: bool,
}

impl ReplyToYou {
    /// It is only a mention: neither an answer to one of the user's posts
    /// nor in a thread they started.
    pub fn only_mentions(&self) -> bool {
        self.mentions_you && !self.to_your_post && !self.in_your_thread
    }
}

/// The replies to the user, mentions of the user included, and the
/// threads they are in, whether the user subscribes to the groups or not. Replies by muted people or in muted
/// threads, those the reading mode hides, and deleted ones are left out.
#[derive(Debug, Clone)]
pub struct RepliesToYou {
    /// Newest first.
    pub replies: Vec<ReplyToYou>,
    /// The threads that hold them, the one with the newest reply to the
    /// user first, as thread lists show them.
    pub threads: Vec<ThreadSummary>,
    /// Replies to the user left out because the user muted their author or
    /// their thread.
    pub muted: usize,
    /// Replies to the user left out because the reading mode hides them:
    /// by people the user doesn't know.
    pub unknown: usize,
    /// The reading mode the list was made for.
    pub mode: ReadingMode,
}

impl RepliesToYou {
    /// Replies to the user not yet read.
    pub fn unread(&self) -> usize {
        self.replies.iter().filter(|r| r.unread).count()
    }
}

/// A post in a list of posts from many threads. The fields it shares with
/// [`ReplyToYou`] mean the same in both.
#[derive(Debug, Clone)]
pub struct ListedPost {
    pub id: EventId,
    /// The thread's first post, which may be this one.
    pub thread: EventId,
    /// The post it answers, or its own id when it starts a thread.
    pub parent: EventId,
    pub group: GroupName,
    /// Its subject: its own, or else the thread's (spec section 5.5).
    pub subject: String,
    pub author: Author,
    pub created_at: Timestamp,
    /// It answers one of the user's posts. This and the next two are never
    /// set on what the user wrote themselves.
    pub to_your_post: bool,
    /// It is in a thread the user started.
    pub in_your_thread: bool,
    /// Its text mentions the user outside quotes (spec section 4.4).
    pub mentions_you: bool,
    /// Not read yet. Never set on the user's own posts.
    pub unread: bool,
    /// The user muted its author or its thread. Such posts are listed only
    /// when asked for.
    pub muted: bool,
    /// The start of what its author wrote, on one line
    /// ([`crate::text::excerpt`]).
    pub excerpt: String,
    pub body: String,
    /// The people the body mentions (spec 4.4), in order.
    pub mentions: Vec<Mention>,
}

impl ListedPost {
    /// It is for the user: it answers one of their posts, is in a thread
    /// they started, or mentions them.
    pub fn for_you(&self) -> bool {
        self.to_your_post || self.in_your_thread || self.mentions_you
    }

    /// Its text starts with its subject, as that of a thread without a
    /// subject of its own does. A list then says it once.
    pub fn starts_with_subject(&self) -> bool {
        let subject = one_line(&self.subject, usize::MAX);
        self.id == self.thread
            && !self.excerpt.is_empty()
            && self.excerpt.starts_with(subject.trim_end_matches('…'))
    }
}

/// Posts from many threads in one list, as [`crate::Kremvax::posts`] finds
/// them. The counts are of posts that match what was asked for, however
/// many of them were to be listed.
#[derive(Debug, Clone)]
pub struct PostList {
    /// Newest first.
    pub posts: Vec<ListedPost>,
    /// How many there are to list: more than in `posts` when only the newest
    /// were asked for.
    pub total: usize,
    /// How many of `total` the user hasn't read, muted ones left out.
    pub unread: usize,
    /// Left out because the user muted their author or their thread.
    pub muted: usize,
    /// Left out because the reading mode hides them: by people the user
    /// doesn't know.
    pub unknown: usize,
    /// Left out because their authors deleted them.
    pub deleted: usize,
    /// The reading mode the list was made for.
    pub mode: ReadingMode,
}

/// Someone in a list of people, and what they have posted.
#[derive(Debug, Clone)]
pub struct ListedPerson {
    pub author: Author,
    /// How many posts of theirs count, at least one.
    pub posts: usize,
    /// The times of the first and the last of them, as their author gave
    /// them.
    pub first_post_at: Timestamp,
    pub last_post_at: Timestamp,
    /// The groups they are in, by name.
    pub groups: Vec<GroupName>,
    /// The user muted them, or every thread they are counted in. Such
    /// people are listed only when asked for.
    pub muted: bool,
}

/// People who have posted, as [`crate::Kremvax::people`] finds them.
#[derive(Debug, Clone)]
pub struct PeopleList {
    /// Whoever posted first comes first.
    pub people: Vec<ListedPerson>,
    /// People left out because the user muted them, or every thread they
    /// posted in.
    pub muted: usize,
    /// Left out because the reading mode hides all they wrote: people the
    /// user doesn't know.
    pub unknown: usize,
    /// Left out because they deleted all they wrote.
    pub deleted: usize,
    /// The reading mode the list was made for.
    pub mode: ReadingMode,
}

impl PeopleList {
    /// How many posts those listed have written.
    pub fn posts(&self) -> usize {
        self.people.iter().map(|p| p.posts).sum()
    }

    /// How many groups they have written in.
    pub fn groups(&self) -> usize {
        let groups = self.people.iter().flat_map(|p| &p.groups);
        groups.collect::<BTreeSet<_>>().len()
    }
}

/// A whole thread, ready to draw.
#[derive(Debug, Clone)]
pub struct ThreadView {
    pub id: EventId,
    pub group: GroupName,
    pub subject: String,
    /// Depth-first, in display order.
    pub posts: Vec<PostView>,
    /// Why the thread is hidden from thread lists, if it is. Its posts are
    /// shown all the same when it is opened.
    pub muted: Option<Muted>,
    /// The reading mode the thread was read in; [`ThreadView::lines`]
    /// shows it that way.
    pub mode: ReadingMode,
}

impl ThreadView {
    pub fn unread(&self) -> usize {
        self.posts.iter().filter(|p| p.unread).count()
    }

    /// The subject of `post`, one of this thread's, where it is not that
    /// of the post it answers: for its line in a tree. The old subject in
    /// `(was: …)` after it is left out, since the lines above show it.
    pub fn new_subject<'a>(&'a self, post: &'a PostView) -> Option<&'a str> {
        let parent = self.posts.iter().find(|p| Some(p.id) == post.parent)?;
        if post.deleted() || post.changed_subject == parent.changed_subject {
            return None;
        }
        let subject = post.changed_subject.as_deref().unwrap_or(&self.subject);
        Some(without_old_subject(subject))
    }
}

/// `subject` without the old one in `(was: …)` after it.
fn without_old_subject(subject: &str) -> &str {
    match subject.find("(was:") {
        Some(at) if at > 0 && subject.ends_with(')') => subject[..at].trim_end(),
        _ => subject,
    }
}

/// One post in a [`ThreadView`].
#[derive(Debug, Clone)]
pub struct PostView {
    pub id: EventId,
    pub author: Author,
    pub created_at: Timestamp,
    /// The post it hangs under: its parent, or the thread's first post
    /// when the parent is missing. `None` for the first post.
    pub parent: Option<EventId>,
    pub depth: usize,
    /// Box-drawing prefix for the post's own line, such as `│  ├─ `.
    pub prefix: String,
    /// Box-drawing prefix for lines under it, such as its body.
    pub continuation: String,
    /// The reply's subject where it differs from the thread's (spec 5.5).
    pub changed_subject: Option<String>,
    /// The body, or `None` when its author deleted it (spec 5.6).
    pub body: Option<String>,
    /// The reply's parent is not available, so it hangs under the first post.
    pub missing_parent: bool,
    pub unread: bool,
    /// Written by the user.
    pub mine: bool,
    /// Still in the outbox: no relay has accepted it yet.
    pub pending: bool,
    /// Written by someone the user muted: shown as a stub that keeps its
    /// place in the tree, with the body still here for showing on request.
    /// Never unread.
    pub muted: bool,
    /// Hidden by the reading mode: written by someone the user doesn't
    /// know (not trusted, and not replied to by the user or anyone they
    /// trust in this thread). The body is still here for showing on
    /// request. Never unread, and never set on the thread's first post.
    pub hidden: bool,
    /// The people the body mentions (spec 4.4), in order. Empty when the
    /// post is deleted.
    pub mentions: Vec<Mention>,
    /// The posts the body links to (spec 4.4), in order. Empty when the
    /// post is deleted.
    pub links: Vec<PostLink>,
    /// Who likes it. Nobody, when the post is deleted.
    pub likes: Likes,
}

/// Who likes a post. A like counts if the thread shows the user posts by
/// that person: not if the user muted them, nor if the reading mode hides
/// them there. A person counts once, and a post's own author never.
#[derive(Debug, Clone, Default)]
pub struct Likes {
    /// How many people's likes count.
    pub count: usize,
    /// The user's is one of them.
    pub mine: bool,
    /// The people whose likes count, to be named: the user, then the
    /// people they trust, the nearest first, then the rest, the earliest
    /// like first. At most [`LIKERS_NAMED`](crate::LIKERS_NAMED) of them.
    pub people: Vec<Author>,
    /// Likes left out of `count`: those of people the user doesn't know,
    /// whom the reading mode hides.
    pub unknown: usize,
    /// Likes left out of `count`: those of people the user muted.
    pub muted: usize,
}

impl Likes {
    /// The people to name when there is room for `most`, and how many
    /// others there are. Someone without a stored profile is one of the
    /// others, unless it is the user: a key says nothing to a reader, and
    /// in a flood there are only keys.
    pub fn named(&self, most: usize) -> (Vec<&Author>, usize) {
        let named: Vec<&Author> = self
            .people
            .iter()
            .enumerate()
            .filter(|(i, a)| a.is_named() || (self.mine && *i == 0))
            .map(|(_, a)| a)
            .take(most)
            .collect();
        let others = self.count.saturating_sub(named.len());
        (named, others)
    }

    /// The likes left out of `count`, in words, if there are any: `3 from
    /// people you don't know and 1 from someone you muted`.
    pub fn left_out(&self) -> Option<String> {
        let part = |n: usize, one: &str, more: &str| match n {
            0 => None,
            1 => Some(format!("1 from {one}")),
            n => Some(format!("{n} from {more}")),
        };
        let parts: Vec<String> = [
            part(
                self.unknown,
                "someone you don't know",
                "people you don't know",
            ),
            part(self.muted, "someone you muted", "people you muted"),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(" and "))
    }
}

/// One of the user's posts, and who likes it.
#[derive(Debug, Clone)]
pub struct LikedPost {
    pub id: EventId,
    /// The thread's first post, which may be this one.
    pub thread: EventId,
    pub group: GroupName,
    /// Its subject: its own, or else the thread's (spec section 5.5).
    pub subject: String,
    /// The first words of the body on one line, quotes left out
    /// ([`crate::text::excerpt`]).
    pub excerpt: String,
    pub created_at: Timestamp,
    /// When the latest like that counts was made.
    pub liked_at: Timestamp,
    /// How many people's likes are news to the user.
    pub new: usize,
    /// The people whose likes are news, to be named, in the order of
    /// [`Likes::people`] and at most as many.
    pub new_people: Vec<Author>,
    /// Who likes it, as the thread shows it.
    pub likes: Likes,
}

impl LikedPost {
    /// What tells it from the user's other posts: the subject of a thread
    /// they started, or the first words of a reply.
    pub fn title(&self) -> &str {
        if self.id == self.thread || self.excerpt.is_empty() {
            &self.subject
        } else {
            &self.excerpt
        }
    }

    /// Who likes it, in a few words: `nooga`, `nooga and Alan Kay`, `nooga
    /// and 2 others`, `3 people`. Those whose likes are news are named
    /// first. People the user trusts are marked `✓`.
    pub fn who(&self) -> String {
        let old = self.likes.people.iter();
        let old = old.filter(|a| self.new_people.iter().all(|new| new.pubkey != a.pubkey));
        a_few(self.new_people.iter().chain(old), self.likes.count)
    }

    /// Whose likes are news, in the same words.
    pub fn who_new(&self) -> String {
        a_few(self.new_people.iter(), self.new)
    }
}

/// A few of `total` people, given the first of them. Two are named only if
/// they are all there is. Someone without a profile is only counted.
/// Anyone can copy a name, so people the user trusts are marked, and copies
/// of their names too.
fn a_few<'a>(people: impl Iterator<Item = &'a Author>, total: usize) -> String {
    let named: Vec<&Author> = people.filter(|a| a.is_named()).take(2).collect();
    let others = total.saturating_sub(named.len());
    let name = |a: &Author| match (a.trusted, a.shares_trusted_name) {
        (_, true) => format!("{0} (not the {0} you trust)", a.name),
        (true, _) => format!("{} ✓", a.name),
        _ => a.name.clone(),
    };
    match (named.as_slice(), others) {
        ([], 1) => "someone".to_string(),
        ([], n) => format!("{n} people"),
        ([one], 0) => name(one),
        ([one, two], 0) => format!("{} and {}", name(one), name(two)),
        ([one, ..], _) if total == 2 => format!("{} and 1 other", name(one)),
        ([one, ..], _) => format!("{} and {} others", name(one), total - 1),
    }
}

/// The user's posts that people like, whether the user subscribes to the
/// groups or not. A post is listed when at least one like counts, by the
/// rule for [`Likes`]. Posts in muted threads and posts the user deleted
/// are left out.
#[derive(Debug, Clone)]
pub struct LikesOfYou {
    /// The one with the latest like first.
    pub posts: Vec<LikedPost>,
    /// Likes that don't count, of any of the user's posts: those of people
    /// the user doesn't know, whom the reading mode hides.
    pub unknown: usize,
    /// Likes that don't count: those of people the user muted, and any in
    /// threads the user muted.
    pub muted: usize,
    /// The reading mode the list was made for.
    pub mode: ReadingMode,
    /// The likes that seeing this list makes old news, those that don't
    /// count included.
    pub(crate) unseen: Vec<EventId>,
}

impl LikesOfYou {
    /// How many posts have likes that are news. Posts, not people, so that
    /// a crowd liking one post counts once.
    pub fn new_posts(&self) -> usize {
        self.posts.iter().filter(|p| p.new > 0).count()
    }
}

/// A relay that hasn't taken everything the user's other relays have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missed {
    pub relay: RelayUrl,
    /// How many of the user's posts, likes and so on it still lacks, not
    /// counting those no relay has yet: they are in the outbox.
    pub items: usize,
    /// Why it didn't take one when it was last asked. `None` if it could
    /// not be reached.
    pub last_error: Option<String>,
}

/// A post the user just wrote, and what became of the people it names.
#[derive(Debug, Clone)]
pub struct Posted {
    pub event: Event,
    /// The people it mentions outside quotes, in order, so the people it
    /// tells.
    pub mentioned: Vec<Author>,
    /// The `@word`s that named nobody the user trusts, left as text, as
    /// typed.
    pub unmatched: Vec<String>,
}

/// A mention in a post's body: where its link is, and whom it names.
#[derive(Debug, Clone)]
pub struct Mention {
    /// The `nostr:npub1…` or `nostr:nprofile1…` link, as a byte range of
    /// the body.
    pub range: Range<usize>,
    /// Named and marked as authors are.
    pub person: Author,
}

/// A link in a post's body to a post: where it is, and what it leads to.
#[derive(Debug, Clone)]
pub struct PostLink {
    /// The `nostr:nevent1…` or `nostr:note1…` link, as a byte range of the
    /// body.
    pub range: Range<usize>,
    pub id: EventId,
    /// The post, or `None` when it, or the thread it is in, is not in the
    /// local store ([`Kremvax::download`](crate::Kremvax::download) asks
    /// the relays for it).
    pub to: Option<LinkedPost>,
}

/// A post as a link to it shows it: from the reader's own store, never from
/// the text around the link.
#[derive(Debug, Clone)]
pub struct LinkedPost {
    pub id: EventId,
    /// The thread's first post, which may be this one.
    pub thread: EventId,
    pub group: GroupName,
    /// Its subject: its own, or else the thread's (spec section 5.5).
    pub subject: String,
    /// Named and marked as authors are.
    pub author: Author,
    pub created_at: Timestamp,
    /// The start of what its author wrote, on one line
    /// ([`crate::text::excerpt`]). Empty when it is deleted.
    pub excerpt: String,
    /// Its author deleted it.
    pub deleted: bool,
    /// Written by someone the user muted.
    pub muted: bool,
}

impl PostView {
    /// What the body's link to `id` leads to, if that is stored here.
    pub fn linked(&self, id: &EventId) -> Option<&LinkedPost> {
        self.links.iter().find(|l| l.id == *id)?.to.as_ref()
    }

    pub fn deleted(&self) -> bool {
        self.body.is_none()
    }

    /// The start of what its author wrote, on one line, for a line in a
    /// tree ([`crate::text::excerpt`]), with each mention and link to a post
    /// as `name` of what it leads to. `None` when it is deleted.
    pub fn excerpt(&self, name: impl Fn(Linked) -> String) -> Option<String> {
        let body = self.body.as_deref()?;
        Some(crate::text::excerpt(body, EXCERPT, name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_dates_in_utc() {
        assert_eq!(utc_datetime(Timestamp::from(0)), "1970-01-01 00:00 UTC");
        assert_eq!(utc_date(Timestamp::from(951_782_400)), "2000-02-29");
        assert_eq!(
            utc_datetime(Timestamp::from(1_700_000_000)),
            "2023-11-14 22:13 UTC"
        );
    }

    #[test]
    fn list_times() {
        let now = Timestamp::from(1_700_000_000); // 2023-11-14 22:13 UTC
        assert_eq!(list_time(Timestamp::from(1_699_999_000), now), "21:56");
        assert_eq!(list_time(Timestamp::from(1_699_919_999), now), "2023-11-13");
        assert_eq!(post_time(Timestamp::from(1_699_999_000), now), "21:56");
        assert_eq!(
            post_time(Timestamp::from(1_699_919_999), now),
            "2023-11-13 23:59"
        );
        assert_eq!(utc_time(Timestamp::from(1_699_999_000), now), "21:56 UTC");
        assert_eq!(
            utc_time(Timestamp::from(1_699_919_999), now),
            "2023-11-13 23:59 UTC"
        );
    }

    #[test]
    fn describes_events() {
        let keys = Keys::generate();
        let group = GroupName::parse("comp.lang.lisp").unwrap();
        let thread = kremvax_core::thread(&group, "Macros", "Body")
            .finalize(&keys)
            .unwrap();
        assert_eq!(
            describe_event(&thread),
            "thread in comp.lang.lisp: \"Macros\""
        );
        let reply = kremvax_core::reply(&thread, &thread, "Functions\nfirst.", None, None)
            .unwrap()
            .finalize(&keys)
            .unwrap();
        assert_eq!(describe_event(&reply), "reply: \"Functions first.\"");
        let profile = EventBuilder::new(Kind::Metadata, "{}")
            .finalize(&keys)
            .unwrap();
        assert_eq!(describe_event(&profile), "profile");
        let other = Keys::generate().public_key();
        let list = crate::trust::trust_list(&[other]).finalize(&keys).unwrap();
        assert_eq!(describe_event(&list), "trust list, 1 person");
    }

    #[test]
    fn likes_are_told_in_a_few_words() {
        let person = |name: Option<&str>| {
            let profile = name.map(|n| Metadata::new().name(n));
            Author::new(Keys::generate().public_key(), profile.as_ref())
        };
        let post = |names: &[Option<&str>], count: usize, new: usize| LikedPost {
            id: EventId::from_byte_array([1; 32]),
            thread: EventId::from_byte_array([2; 32]),
            group: GroupName::parse("test.kremvax").unwrap(),
            subject: "Terminals".into(),
            excerpt: "A VT220.".into(),
            created_at: Timestamp::from(0),
            liked_at: Timestamp::from(0),
            new,
            new_people: vec![],
            likes: Likes {
                count,
                people: names.iter().map(|n| person(*n)).collect(),
                ..Likes::default()
            },
        };
        let (nooga, kay) = (Some("nooga"), Some("Alan Kay"));
        assert_eq!(post(&[nooga], 1, 0).who(), "nooga");
        assert_eq!(post(&[nooga, kay], 2, 0).who(), "nooga and Alan Kay");
        assert_eq!(post(&[nooga, None], 2, 0).who(), "nooga and 1 other");
        assert_eq!(post(&[nooga, kay, None], 3, 0).who(), "nooga and 2 others");
        assert_eq!(post(&[None], 1, 0).who(), "someone");
        assert_eq!(post(&[None; 10], 1_755, 0).who(), "1755 people");

        // Those whose likes are new come first, and are named once.
        let mut news = post(&[nooga, kay], 2, 1);
        news.new_people = vec![news.likes.people[1].clone()];
        assert_eq!(news.who(), "Alan Kay and nooga");
        assert_eq!(news.who_new(), "Alan Kay");
        // A flood of keys doesn't push out the names there are.
        let mut flood = post(&[nooga; 1], 2_001, 2_000);
        flood.new_people = vec![person(None); 10];
        assert_eq!(flood.who(), "nooga and 2000 others");
        assert_eq!(flood.who_new(), "2000 people");

        // A name can be copied, so say whose it is.
        let mut marked = post(&[nooga], 1, 0);
        marked.likes.people[0].trusted = true;
        assert_eq!(marked.who(), "nooga ✓");
        marked.likes.people[0].trusted = false;
        marked.likes.people[0].shares_trusted_name = true;
        assert_eq!(marked.who(), "nooga (not the nooga you trust)");

        // A reply goes by its words, a thread by its subject.
        let mut one = post(&[nooga], 1, 1);
        assert_eq!(one.title(), "A VT220.");
        one.thread = one.id;
        assert_eq!(one.title(), "Terminals");
    }

    #[test]
    fn a_subject_is_new_where_it_is_not_that_of_the_post_above() {
        let post = |n: u8, parent: Option<u8>, subject: Option<&str>| PostView {
            id: EventId::from_byte_array([n; 32]),
            author: Author::new(Keys::generate().public_key(), None),
            created_at: Timestamp::from(0),
            parent: parent.map(|p| EventId::from_byte_array([p; 32])),
            depth: usize::from(parent.is_some()),
            prefix: String::new(),
            continuation: String::new(),
            changed_subject: subject.map(str::to_string),
            body: Some("Text.".into()),
            missing_parent: false,
            unread: false,
            mine: false,
            pending: false,
            muted: false,
            hidden: false,
            mentions: Vec::new(),
            links: Vec::new(),
            likes: Likes::default(),
        };
        let reader = "Reader macros (was: Macros)";
        let mut view = ThreadView {
            id: EventId::from_byte_array([1; 32]),
            group: GroupName::parse("comp.lang.lisp").unwrap(),
            subject: "Macros".into(),
            posts: vec![
                post(1, None, None),
                post(2, Some(1), None),
                post(3, Some(1), Some(reader)),
                post(4, Some(3), Some(reader)),
                post(5, Some(4), None),
                post(6, Some(1), Some("(was: Macros)")),
            ],
            muted: None,
            mode: ReadingMode::Everyone,
        };
        let new = |view: &ThreadView| -> Vec<Option<String>> {
            view.posts
                .iter()
                .map(|p| view.new_subject(p).map(str::to_string))
                .collect()
        };
        assert_eq!(
            new(&view),
            [
                None,
                None,
                Some("Reader macros".into()),
                None,
                Some("Macros".into()),
                Some("(was: Macros)".into()),
            ]
        );
        view.posts[2].body = None;
        assert_eq!(new(&view)[2], None, "deleted");
    }

    #[test]
    fn names_fall_back_to_short_npub() {
        let pk = Keys::generate().public_key();
        let short = short_npub(&pk);
        assert!(short.starts_with("npub1"));
        assert_eq!(short.chars().count(), 16);
        assert_eq!(Author::new(pk, None).name, short);
        assert!(!Author::new(pk, None).is_named());

        let blank = Metadata::new().name("  \n ");
        assert_eq!(Author::new(pk, Some(&blank)).name, short);

        let named = Metadata::new().name("alice").display_name("Alice\nLiddell");
        assert_eq!(Author::new(pk, Some(&named)).name, "Alice Liddell");
        assert!(Author::new(pk, Some(&named)).is_named());

        let long = Metadata::new().name("x".repeat(60));
        assert_eq!(Author::new(pk, Some(&long)).name.chars().count(), 41);
    }
}
