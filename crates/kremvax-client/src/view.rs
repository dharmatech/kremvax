//! Plain data for screens: what the CLI prints and the GUI will draw.

use std::collections::BTreeSet;

use kremvax_core::{GroupName, GroupNode};
use nostr_sdk::prelude::*;

use crate::mute::Muted;

/// Longest profile name shown.
const MAX_NAME_CHARS: usize = 40;

/// Who wrote a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    pub pubkey: PublicKey,
    /// The profile name (kind 0) when known, otherwise a short npub.
    pub name: String,
}

impl Author {
    pub fn new(pubkey: PublicKey, profile: Option<&Metadata>) -> Self {
        let name = profile
            .and_then(profile_name)
            .unwrap_or_else(|| short_npub(&pubkey));
        Self { pubkey, name }
    }
}

/// A profile's display name, then its name, cleaned for showing on one
/// line. `None` if it has neither.
pub fn profile_name(profile: &Metadata) -> Option<String> {
    [&profile.display_name, &profile.name]
        .into_iter()
        .flatten()
        .map(|n| one_line(n, MAX_NAME_CHARS))
        .find(|n| !n.is_empty())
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
    let (y, m, d, hh, mm) = civil(t);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02} UTC")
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
        Kind::EventDeletion => "deletion request".to_string(),
        other => format!("kind {}", other.as_u16()),
    }
}

/// Collapse whitespace and cut to `max` characters.
fn one_line(text: &str, max: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = joined.chars().take(max).collect();
    if joined.chars().count() > max {
        out.push('…');
    }
    out
}

/// A subscribed group and how much is in it locally, muted threads and
/// posts left out.
#[derive(Debug, Clone)]
pub struct GroupSummary {
    pub group: GroupName,
    pub threads: usize,
    pub posts: usize,
    pub unread: usize,
}

/// What Browse shows: the groups with posts stored locally, and the
/// subscribed groups, each as a tree of names (spec section 3).
#[derive(Debug, Clone)]
pub struct BrowseList {
    /// Posts written in this many days count as recent.
    pub recent_days: u64,
    /// Groups with Kremvax posts (posts with index tags, spec 4.3),
    /// subscribed groups with no posts yet, and the branches above them.
    pub groups: Vec<GroupNode>,
    /// Groups with posts only from other Nostr clients.
    pub other_clients: Vec<GroupNode>,
    /// The groups you subscribe to.
    pub subscribed: BTreeSet<GroupName>,
}

impl BrowseList {
    /// The node for `group`, and whether it is among the other clients'
    /// groups. Looks in [`Self::groups`] first: a name can be a branch in
    /// both trees.
    pub fn find(&self, group: &GroupName) -> Option<(&GroupNode, bool)> {
        kremvax_core::hierarchy::find(&self.groups, group)
            .map(|n| (n, false))
            .or_else(|| {
                kremvax_core::hierarchy::find(&self.other_clients, group).map(|n| (n, true))
            })
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.other_clients.is_empty()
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
    /// Replies, apart from those by muted authors.
    pub replies: usize,
    /// Posts in the thread not yet read, the first post included and
    /// posts by muted authors left out.
    pub unread: usize,
    /// Replies by muted authors. They don't count as replies or unread,
    /// and don't move the thread up the list.
    pub hidden: usize,
    /// Why the thread is hidden from thread lists, if it is.
    pub muted: Option<Muted>,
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
}

impl ThreadView {
    pub fn unread(&self) -> usize {
        self.posts.iter().filter(|p| p.unread).count()
    }
}

/// One post in a [`ThreadView`].
#[derive(Debug, Clone)]
pub struct PostView {
    pub id: EventId,
    pub author: Author,
    pub created_at: Timestamp,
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
}

impl PostView {
    pub fn deleted(&self) -> bool {
        self.body.is_none()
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
    }

    #[test]
    fn names_fall_back_to_short_npub() {
        let pk = Keys::generate().public_key();
        let short = short_npub(&pk);
        assert!(short.starts_with("npub1"));
        assert_eq!(short.chars().count(), 16);
        assert_eq!(Author::new(pk, None).name, short);

        let blank = Metadata::new().name("  \n ");
        assert_eq!(Author::new(pk, Some(&blank)).name, short);

        let named = Metadata::new().name("alice").display_name("Alice\nLiddell");
        assert_eq!(Author::new(pk, Some(&named)).name, "Alice Liddell");

        let long = Metadata::new().name("x".repeat(60));
        assert_eq!(Author::new(pk, Some(&long)).name.chars().count(), 41);
    }
}
