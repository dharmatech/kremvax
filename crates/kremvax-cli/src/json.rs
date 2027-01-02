//! What `--json` prints (docs/json-output.md).
//!
//! These are the CLI's own structs, made from the library's views, so that
//! the output is a contract of its own: renaming a field in the library
//! can't change it by accident. Fields are added, never renamed or given a
//! new meaning. Two words mean one thing each: *muted* is the user's mutes,
//! and *hidden* is what the reading mode hides.

use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use kremvax_client::archive::FolderReport;
use kremvax_client::nostr_sdk::prelude::{Metadata, PublicKey, ToBech32};
use kremvax_client::text::{A_POST, Linked};
use kremvax_client::traffic::{self, Question, Step};
use kremvax_client::{
    Activity, Author, BrowseList, DistrustedEntry, Event, EventId, Export, GroupNode, Mentionable,
    Muted, MutedEntry, OlderReport, OutboxEntry, PeopleList, PostList, ReadingMode, RelayReport,
    RepliesToYou, ReplyToYou, ScanReport, Shown, SyncReport, ThreadSummary, ThreadView, Timestamp,
    TrustedEntry, Voucher, view,
};
use serde::Serialize;

/// Features a front end may check for in `kremvax version`: `json`,
/// `paths` (`whoami` and `init` say where the secret key and config are),
/// `replies` (the `replies` command, and `sync` names new replies to the
/// user), `mentions` (`show` gives each post's mentions, `post` and
/// `reply` whom they mention, `replies` mentions of the user, and `sync`
/// new ones), `likes` (the `like` and `unlike` commands, and `show`
/// gives each post's likes), `likes_of_you` (the `likes` command, and
/// `sync` names the user's posts with new likes), `older_quotes` (`show`
/// says which quotes to fold), `read_marks` (`show --peek`, and
/// `mark-read`), `excerpts` (`show` gives each post's `excerpt` and
/// `new_subject`), `mentionable` (the `mentionable` command), `new_posts`
/// (`sync` counts the posts to read), `traffic` (the `traffic` command,
/// and `--traffic` on `sync` and `browse --scan`), `older_threads`
/// (`threads` says whether there may be older ones, and `--older` fetches
/// them), `whole_sync` (`sync --whole`, and `sync` says how many groups
/// each relay was asked about in full), `posts` (the `posts` command),
/// `people` (the `people` command), `export` (the `export` command), and
/// `raw` (the `raw` command).
pub const FEATURES: &[&str] = &[
    "json",
    "paths",
    "replies",
    "mentions",
    "likes",
    "likes_of_you",
    "older_quotes",
    "read_marks",
    "excerpts",
    "mentionable",
    "new_posts",
    "traffic",
    "older_threads",
    "whole_sync",
    "posts",
    "people",
    "export",
    "raw",
];

fn hex(id: &EventId) -> String {
    id.to_hex()
}

fn secs(t: Timestamp) -> u64 {
    t.as_secs()
}

fn npub(pubkey: &PublicKey) -> String {
    pubkey.to_bech32().unwrap_or_else(|_| pubkey.to_hex())
}

fn muted(m: Option<Muted>) -> Option<&'static str> {
    m.map(|m| match m {
        Muted::Thread => "thread",
        Muted::Author => "author",
    })
}

// --- People ------------------------------------------------------------------

/// Anyone: an author, a voucher's subject, a list entry.
#[derive(Debug, Serialize)]
pub struct Person {
    pub pubkey: String,
    pub npub: String,
    /// The profile name, or a short npub. Anyone can copy it.
    pub name: String,
    pub trusted: bool,
    /// Whom trust came through, nearest the user first; empty for people
    /// trusted directly and for people not trusted.
    pub via: Vec<Key>,
    pub distrusted: bool,
    pub shares_trusted_name: bool,
}

/// A person named only by key and name, as in a trust path.
#[derive(Debug, Serialize)]
pub struct Key {
    pub pubkey: String,
    pub npub: String,
    pub name: String,
}

impl From<&Author> for Person {
    fn from(a: &Author) -> Self {
        Self {
            pubkey: a.pubkey.to_hex(),
            npub: a.npub(),
            name: a.name.clone(),
            trusted: a.trusted,
            via: a.via.iter().map(Key::from).collect(),
            distrusted: a.distrusted,
            shares_trusted_name: a.shares_trusted_name,
        }
    }
}

impl From<&Voucher> for Key {
    fn from(v: &Voucher) -> Self {
        Self {
            pubkey: v.pubkey.to_hex(),
            npub: npub(&v.pubkey),
            name: v.name.clone(),
        }
    }
}

// --- Getting started ---------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Usage {
    pub usage: String,
}

#[derive(Debug, Serialize)]
pub struct Version {
    pub version: &'static str,
    pub features: &'static [&'static str],
}

impl Version {
    pub fn new() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION"),
            features: FEATURES,
        }
    }
}

/// Where the secret key and the config are, as absolute paths. Part of
/// `whoami` and `init` (the `paths` feature).
#[derive(Debug, Serialize)]
pub struct Files {
    pub secret_key_file: String,
    pub config_file: String,
}

impl Files {
    pub fn new(secret_key_file: &Path, config_file: &Path) -> Self {
        Self {
            secret_key_file: secret_key_file.to_string_lossy().into_owned(),
            config_file: config_file.to_string_lossy().into_owned(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Whoami {
    pub pubkey: String,
    pub npub: String,
    #[serde(flatten)]
    pub files: Files,
}

#[derive(Debug, Serialize)]
pub struct Init {
    pub pubkey: String,
    pub npub: String,
    #[serde(flatten)]
    pub files: Files,
    pub relays: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Relays {
    pub relays: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct RelayChange {
    pub relay: String,
    pub changed: bool,
}

#[derive(Debug, Serialize)]
pub struct Profile {
    pub pubkey: String,
    pub npub: String,
    pub name: Option<String>,
    pub display_name: Option<String>,
    pub about: Option<String>,
    pub picture: Option<String>,
}

impl Profile {
    pub fn new(pubkey: &PublicKey, profile: Option<&Metadata>) -> Self {
        Self {
            pubkey: pubkey.to_hex(),
            npub: npub(pubkey),
            name: profile.and_then(|p| p.name.clone()),
            display_name: profile.and_then(|p| p.display_name.clone()),
            about: profile.and_then(|p| p.about.clone()),
            picture: profile.and_then(|p| p.picture.clone()),
        }
    }
}

// --- Groups ------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Subscription {
    pub group: String,
    pub changed: bool,
}

#[derive(Debug, Serialize)]
pub struct Groups {
    pub mode: &'static str,
    pub groups: Vec<Group>,
}

#[derive(Debug, Serialize)]
pub struct Group {
    pub group: String,
    pub threads: usize,
    pub posts: usize,
    pub unread: usize,
    /// Threads behind the strangers line.
    pub hidden_threads: usize,
    /// Posts the reading mode hides.
    pub hidden_posts: usize,
}

impl Groups {
    pub fn new(mode: ReadingMode, groups: &[view::GroupSummary]) -> Self {
        Self {
            mode: mode.as_str(),
            groups: groups
                .iter()
                .map(|g| Group {
                    group: g.group.to_string(),
                    threads: g.threads,
                    posts: g.posts,
                    unread: g.unread,
                    hidden_threads: g.unknown_threads,
                    hidden_posts: g.unknown_posts,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Browse {
    pub recent_days: u64,
    pub mode: &'static str,
    pub subscribed: Vec<String>,
    pub groups: Vec<Node>,
    /// Always empty: Browse doesn't list the groups of other Nostr clients
    /// any more, but a field, once printed, stays (docs/json-output.md,
    /// section 5).
    pub other_clients: Vec<Node>,
    pub scan: Option<Scan>,
}

/// One name in the tree of groups.
#[derive(Debug, Serialize)]
pub struct Node {
    pub group: String,
    /// The group's own activity; `None` when the name is only a branch.
    pub own: Option<Counts>,
    /// The group's activity together with every group under it.
    pub total: Counts,
    /// Groups in this branch, this one included.
    pub groups: usize,
    /// Posts the reading mode hides, in this branch.
    pub hidden_posts: usize,
    pub children: Vec<Node>,
}

#[derive(Debug, Serialize)]
pub struct Counts {
    pub threads: usize,
    pub recent_threads: usize,
    pub posts: usize,
    pub recent_posts: usize,
    pub people: usize,
    pub last_post_at: Option<u64>,
}

impl From<&Activity> for Counts {
    fn from(a: &Activity) -> Self {
        Self {
            threads: a.threads,
            recent_threads: a.recent_threads,
            posts: a.posts,
            recent_posts: a.recent_posts,
            people: a.people(),
            last_post_at: a.last_post_at.map(secs),
        }
    }
}

impl Browse {
    /// With what the scan took, if `traffic`.
    pub fn new(list: &BrowseList, scan: Option<&ScanReport>, traffic: bool) -> Self {
        Self {
            recent_days: list.recent_days,
            mode: list.mode.as_str(),
            subscribed: list.subscribed.iter().map(|g| g.to_string()).collect(),
            groups: list.groups.iter().map(|n| Node::new(list, n)).collect(),
            other_clients: Vec::new(),
            scan: scan.map(|s| Scan::new(s, traffic)),
        }
    }
}

impl Node {
    fn new(list: &BrowseList, node: &GroupNode) -> Self {
        Self {
            group: node.group.to_string(),
            own: node.own.as_ref().map(Counts::from),
            total: Counts::from(&node.total),
            groups: node.groups,
            hidden_posts: list.unknown_in(node),
            children: node.children.iter().map(|n| Self::new(list, n)).collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Scan {
    pub everything: bool,
    pub prefixes: Vec<String>,
    pub relays: Vec<Relay>,
    /// With `--traffic`.
    #[serde(flatten)]
    pub took: Option<Took>,
}

impl Scan {
    fn new(r: &ScanReport, traffic: bool) -> Self {
        Self {
            everything: r.everything,
            prefixes: r.prefixes.iter().map(|p| p.to_string()).collect(),
            relays: relays(&r.relays, traffic),
            took: traffic.then(|| Took::from(r.took)),
        }
    }
}

// --- Sync --------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Sync {
    pub sent: Vec<String>,
    pub unsent: Vec<Unsent>,
    /// The groups asked about: the subscribed groups.
    pub groups: Vec<String>,
    /// New replies to the user, in any group, newest first.
    pub replies: Vec<String>,
    /// New posts that only mention the user, in any group, newest first.
    pub mentions: Vec<String>,
    /// How many new posts there are to read: likes, profiles and deletion
    /// requests, which `new` counts too, aren't among them.
    pub new_posts: usize,
    /// The user's posts with new likes, in any group.
    pub likes: Vec<String>,
    pub relays: Vec<Relay>,
    /// With `--traffic`.
    #[serde(flatten)]
    pub took: Option<Took>,
}

#[derive(Debug, Serialize)]
pub struct Unsent {
    pub id: String,
    pub error: String,
}

/// What one relay did in a sync or a scan.
#[derive(Debug, Serialize)]
pub struct Relay {
    pub url: String,
    pub connected: bool,
    pub accepted: usize,
    pub received: usize,
    pub new: usize,
    pub duplicates: usize,
    pub invalid: usize,
    pub problems: Vec<String>,
    pub capped: bool,
    /// In a sync: how many groups it was asked about in full, and how many of
    /// the new items only came that way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_in_full: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_in_full: Option<usize>,
    /// With `--traffic`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traffic: Option<Traffic>,
}

impl From<&RelayReport> for Relay {
    fn from(r: &RelayReport) -> Self {
        Self {
            url: r.url.to_string(),
            connected: r.connected,
            accepted: r.accepted,
            received: r.received,
            new: r.new,
            duplicates: r.duplicates,
            invalid: r.invalid,
            problems: r.problems.clone(),
            capped: r.capped,
            asked_in_full: None,
            only_in_full: None,
            traffic: None,
        }
    }
}

/// What each relay did and, if `traffic`, what it took.
fn relays(reports: &[RelayReport], traffic: bool) -> Vec<Relay> {
    reports
        .iter()
        .map(|r| Relay {
            traffic: traffic.then(|| Traffic::from(&r.traffic)),
            ..Relay::from(r)
        })
        .collect()
}

impl Sync {
    /// With what the sync took, if `traffic`.
    pub fn new(r: &SyncReport, traffic: bool) -> Self {
        let mut relays = relays(&r.relays, traffic);
        for (relay, r) in relays.iter_mut().zip(&r.relays) {
            relay.asked_in_full = Some(r.whole);
            relay.only_in_full = Some(r.only_whole);
        }
        Self {
            sent: r.sent.iter().map(hex).collect(),
            unsent: r
                .unsent
                .iter()
                .map(|(id, error)| Unsent {
                    id: hex(id),
                    error: error.clone(),
                })
                .collect(),
            groups: r.groups.iter().map(|g| g.to_string()).collect(),
            replies: r.replies.iter().map(hex).collect(),
            mentions: r.mentions.iter().map(hex).collect(),
            new_posts: r.new_posts,
            likes: r.likes.iter().map(|p| hex(&p.id)).collect(),
            relays,
            took: traffic.then(|| Took::from(r.took)),
        }
    }
}

// --- Traffic -------------------------------------------------------------------

fn millis(d: Duration) -> u64 {
    d.as_millis() as u64
}

/// How long a sync or a scan took.
#[derive(Debug, Serialize)]
pub struct Took {
    pub took_ms: u64,
    pub connecting_ms: u64,
}

impl From<kremvax_client::Took> for Took {
    fn from(t: kremvax_client::Took) -> Self {
        Self {
            took_ms: millis(t.all),
            connecting_ms: millis(t.connecting),
        }
    }
}

/// What went by between Kremvax and a relay.
#[derive(Debug, Serialize)]
pub struct Traffic {
    pub connections: usize,
    pub questions: usize,
    /// Questions the relay refused, or didn't answer in time.
    pub unanswered: usize,
    /// Items the relay sent back.
    pub items: usize,
    /// Those of them stored for the first time.
    pub new: usize,
    pub bytes_up: u64,
    pub bytes_down: u64,
    /// Time spent waiting for the relay's answers.
    pub waited_ms: u64,
    pub asked: Vec<Asked>,
    pub sent: Sent,
}

/// The questions of one kind.
#[derive(Debug, Serialize)]
pub struct Asked {
    pub kind: &'static str,
    pub questions: usize,
    pub unanswered: usize,
    pub items: usize,
    pub new: usize,
    pub bytes_up: u64,
    pub bytes_down: u64,
    pub waited_ms: u64,
}

/// The user's own items, offered to the relay.
#[derive(Debug, Serialize)]
pub struct Sent {
    pub items: usize,
    pub refused: usize,
    pub bytes_up: u64,
    pub bytes_down: u64,
    pub waited_ms: u64,
}

impl From<&traffic::Traffic> for Traffic {
    fn from(t: &traffic::Traffic) -> Self {
        let total = t.total();
        let asked = Question::ALL
            .iter()
            .filter_map(|q| t.asked.get(q).map(|tally| (q, tally)));
        Self {
            connections: t.connections,
            questions: total.count,
            unanswered: total.failed,
            items: total.items,
            new: total.new,
            bytes_up: total.bytes_up,
            bytes_down: total.bytes_down,
            waited_ms: millis(total.waited),
            asked: asked
                .map(|(question, tally)| Asked {
                    kind: question.as_str(),
                    questions: tally.count,
                    unanswered: tally.failed,
                    items: tally.items,
                    new: tally.new,
                    bytes_up: tally.bytes_up,
                    bytes_down: tally.bytes_down,
                    waited_ms: millis(tally.waited),
                })
                .collect(),
            sent: Sent {
                items: t.sent.count,
                refused: t.sent.failed,
                bytes_up: t.sent.bytes_up,
                bytes_down: t.sent.bytes_down,
                waited_ms: millis(t.sent.waited),
            },
        }
    }
}

/// Whether statistics are kept: `traffic on`, `off` and `clear`.
#[derive(Debug, Serialize)]
pub struct TrafficKept {
    pub kept_since: Option<u64>,
    pub changed: bool,
}

/// The statistics kept on this computer: `traffic`.
#[derive(Debug, Serialize)]
pub struct TrafficHistory {
    pub kept_since: Option<u64>,
    /// `hour` or `day`.
    pub step: &'static str,
    /// The start of the first hour or day asked for.
    pub since: u64,
    pub relays: Vec<RelayTraffic>,
}

#[derive(Debug, Serialize)]
pub struct RelayTraffic {
    pub relay: String,
    pub total: Period,
    pub periods: Vec<Period>,
}

/// An hour or a day with one relay.
#[derive(Debug, Serialize)]
pub struct Period {
    pub start: u64,
    pub syncs: usize,
    pub scans: usize,
    pub downloads: usize,
    #[serde(flatten)]
    pub traffic: Traffic,
}

impl From<&traffic::Period> for Period {
    fn from(p: &traffic::Period) -> Self {
        Self {
            start: secs(p.start),
            syncs: p.syncs,
            scans: p.scans,
            downloads: p.downloads,
            traffic: Traffic::from(&p.traffic),
        }
    }
}

impl TrafficHistory {
    pub fn new(h: &traffic::TrafficHistory, step: Step) -> Self {
        Self {
            kept_since: h.kept_since.map(secs),
            step: match step {
                Step::Hour => "hour",
                Step::Day => "day",
            },
            since: secs(h.since),
            relays: h
                .relays
                .iter()
                .map(|r| RelayTraffic {
                    relay: r.relay.clone(),
                    total: Period::from(&r.total),
                    periods: r.periods.iter().map(Period::from).collect(),
                })
                .collect(),
        }
    }
}

// --- Reading -----------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Threads {
    pub group: String,
    pub subscribed: bool,
    pub mode: &'static str,
    pub threads: Vec<Thread>,
    /// Whether a relay may have threads older than those it was asked for.
    pub may_have_older: bool,
    /// With `--older`.
    pub older: Option<Older>,
}

/// What asking for older threads brought.
#[derive(Debug, Serialize)]
pub struct Older {
    /// Threads in the group stored for the first time.
    pub threads: usize,
    pub relays: Vec<Relay>,
}

/// One line of a thread list.
#[derive(Debug, Serialize)]
pub struct Thread {
    pub id: String,
    pub author: Person,
    pub subject: String,
    pub created_at: u64,
    pub last_post_at: u64,
    /// Replies, apart from muted and hidden ones.
    pub replies: usize,
    pub unread: usize,
    pub muted_replies: usize,
    pub hidden_replies: usize,
    /// `"thread"` or `"author"` when the thread is muted.
    pub muted: Option<&'static str>,
    /// Behind the strangers line: started by someone the user doesn't
    /// know, with nothing else to show.
    pub hidden: bool,
}

impl Threads {
    /// Every thread, in the library's order, with the hidden ones moved
    /// to the end as the strangers line does.
    pub fn new(
        group: &kremvax_client::GroupName,
        subscribed: bool,
        mode: ReadingMode,
        threads: &[ThreadSummary],
        may_have_older: bool,
        older: Option<&OlderReport>,
    ) -> Self {
        let (shown, hidden): (Vec<_>, Vec<_>) = threads.iter().partition(|t| !t.unknown_starter);
        Self {
            group: group.to_string(),
            subscribed,
            mode: mode.as_str(),
            threads: shown.into_iter().chain(hidden).map(Thread::from).collect(),
            may_have_older,
            older: older.map(|r| Older {
                threads: r.threads,
                relays: relays(&r.relays, false),
            }),
        }
    }
}

impl From<&ThreadSummary> for Thread {
    fn from(t: &ThreadSummary) -> Self {
        Self {
            id: hex(&t.id),
            author: Person::from(&t.author),
            subject: t.subject.clone(),
            created_at: secs(t.created_at),
            last_post_at: secs(t.last_post_at),
            replies: t.replies,
            unread: t.unread,
            muted_replies: t.hidden,
            hidden_replies: t.unknown,
            muted: muted(t.muted),
            hidden: t.unknown_starter,
        }
    }
}

/// Replies to the user, in any group.
#[derive(Debug, Serialize)]
pub struct Replies {
    pub mode: &'static str,
    /// Newest first.
    pub replies: Vec<Reply>,
    /// Left out: by people the user muted, or in threads they muted.
    pub muted_replies: usize,
    /// Left out: by people the user doesn't know, which the reading mode
    /// hides.
    pub hidden_replies: usize,
}

/// One reply to the user, and how every row of `posts` starts.
#[derive(Debug, Serialize)]
pub struct Reply {
    pub id: String,
    pub thread: String,
    pub parent: String,
    pub group: String,
    pub subject: String,
    pub author: Person,
    pub created_at: u64,
    /// It answers one of the user's posts.
    pub to_your_post: bool,
    /// It is in a thread the user started.
    pub in_your_thread: bool,
    /// Its text mentions the user, outside quotes.
    pub mentions_you: bool,
    pub unread: bool,
}

impl From<&RepliesToYou> for Replies {
    fn from(r: &RepliesToYou) -> Self {
        Self {
            mode: r.mode.as_str(),
            replies: r.replies.iter().map(Reply::from).collect(),
            muted_replies: r.muted,
            hidden_replies: r.unknown,
        }
    }
}

impl From<&ReplyToYou> for Reply {
    fn from(r: &ReplyToYou) -> Self {
        Self {
            id: hex(&r.id),
            thread: hex(&r.thread),
            parent: hex(&r.parent),
            group: r.group.to_string(),
            subject: r.subject.clone(),
            author: Person::from(&r.author),
            created_at: secs(r.created_at),
            to_your_post: r.to_your_post,
            in_your_thread: r.in_your_thread,
            mentions_you: r.mentions_you,
            unread: r.unread,
        }
    }
}

/// Posts from many threads in one list.
#[derive(Debug, Serialize)]
pub struct Posts {
    pub mode: &'static str,
    /// Newest first.
    pub posts: Vec<ListedPost>,
    /// How many there are to list: more than in `posts` when only the
    /// newest were asked for.
    pub total: usize,
    /// How many of `total` the user hasn't read, muted ones left out.
    pub unread: usize,
    /// Left out: by people the user muted, or in threads they muted.
    pub muted_posts: usize,
    /// Left out: by people the user doesn't know, which the reading mode
    /// hides.
    pub hidden_posts: usize,
    /// Left out: deleted by their authors.
    pub deleted_posts: usize,
}

/// One post in a list: a row of `replies`, and more.
#[derive(Debug, Serialize)]
pub struct ListedPost {
    #[serde(flatten)]
    pub row: Reply,
    /// By someone the user muted, or in a thread they muted. Only with
    /// `--all`.
    pub muted: bool,
    /// The start of what its author wrote, on one line.
    pub excerpt: String,
    /// With `--full`.
    pub body: Option<String>,
    /// The people the body mentions, in order, with `--full`.
    pub mentions: Vec<Mention>,
}

impl Posts {
    pub fn new(l: &PostList, full: bool) -> Self {
        Self {
            mode: l.mode.as_str(),
            posts: l.posts.iter().map(|p| ListedPost::new(p, full)).collect(),
            total: l.total,
            unread: l.unread,
            muted_posts: l.muted,
            hidden_posts: l.unknown,
            deleted_posts: l.deleted,
        }
    }
}

impl ListedPost {
    fn new(p: &kremvax_client::ListedPost, full: bool) -> Self {
        let mentions = p.mentions.iter().filter(|_| full);
        Self {
            row: Reply {
                id: hex(&p.id),
                thread: hex(&p.thread),
                parent: hex(&p.parent),
                group: p.group.to_string(),
                subject: p.subject.clone(),
                author: Person::from(&p.author),
                created_at: secs(p.created_at),
                to_your_post: p.to_your_post,
                in_your_thread: p.in_your_thread,
                mentions_you: p.mentions_you,
                unread: p.unread,
            },
            muted: p.muted,
            excerpt: p.excerpt.clone(),
            body: full.then(|| p.body.clone()),
            mentions: mentions.map(|m| Mention::new(&p.body, m)).collect(),
        }
    }
}

/// Who has posted, whoever posted first first.
#[derive(Debug, Serialize)]
pub struct People {
    pub mode: &'static str,
    pub people: Vec<ListedPerson>,
    /// Left out: people the user muted, or who wrote only in threads they
    /// muted.
    pub muted_people: usize,
    /// Left out: people the user doesn't know, all of whose posts the
    /// reading mode hides.
    pub hidden_people: usize,
    /// Left out: people who deleted all they wrote.
    pub deleted_people: usize,
}

/// Someone who has posted, and what they have posted.
#[derive(Debug, Serialize)]
pub struct ListedPerson {
    pub person: Person,
    pub posts: usize,
    pub first_post_at: u64,
    pub last_post_at: u64,
    pub groups: Vec<String>,
    /// Someone the user muted, or who wrote only in threads they muted.
    /// Only with `--all`.
    pub muted: bool,
}

impl From<&PeopleList> for People {
    fn from(l: &PeopleList) -> Self {
        Self {
            mode: l.mode.as_str(),
            people: l.people.iter().map(ListedPerson::from).collect(),
            muted_people: l.muted,
            hidden_people: l.unknown,
            deleted_people: l.deleted,
        }
    }
}

impl From<&kremvax_client::ListedPerson> for ListedPerson {
    fn from(p: &kremvax_client::ListedPerson) -> Self {
        Self {
            person: Person::from(&p.author),
            posts: p.posts,
            first_post_at: secs(p.first_post_at),
            last_post_at: secs(p.last_post_at),
            groups: p.groups.iter().map(ToString::to_string).collect(),
            muted: p.muted,
        }
    }
}

/// What an export wrote, and where.
#[derive(Debug, Serialize)]
pub struct Exported {
    /// Absolute. One of these two is there, and the other is null.
    pub file: Option<String>,
    pub folder: Option<String>,
    pub mode: &'static str,
    pub posts: usize,
    /// How many people wrote those.
    pub people: usize,
    pub groups: Vec<String>,
    pub likes: usize,
    pub profiles: usize,
    pub trust_lists: usize,
    pub deletion_requests: usize,
    /// All of these together: as many as there are lines.
    pub events: usize,
    pub bytes: u64,
    /// How many files there are now, how many of them were new or had
    /// changed, and how many had nothing left in them and were removed.
    pub files: usize,
    pub files_written: usize,
    pub files_removed: usize,
    /// Left out, unless `--all` was given: muted by the user, and hidden by
    /// the reading mode.
    pub muted_posts: usize,
    pub hidden_posts: usize,
    /// Left out whatever was given.
    pub deleted_posts: usize,
    pub unsent_posts: usize,
    pub protected_posts: usize,
    pub expired_posts: usize,
    pub posts_without_thread: usize,
}

impl Exported {
    pub fn to_file(export: &Export, file: String, bytes: u64) -> Self {
        let report = FolderReport {
            files: 1,
            bytes,
            written: 1,
            removed: 0,
        };
        Self::new(export, Some(file), None, &report)
    }

    pub fn to_folder(export: &Export, folder: String, report: &FolderReport) -> Self {
        Self::new(export, None, Some(folder), report)
    }

    fn new(
        e: &Export,
        file: Option<String>,
        folder: Option<String>,
        report: &FolderReport,
    ) -> Self {
        Self {
            file,
            folder,
            mode: e.mode.as_str(),
            posts: e.posts,
            people: e.people,
            groups: e.groups.iter().map(ToString::to_string).collect(),
            likes: e.likes,
            profiles: e.profiles,
            trust_lists: e.trust_lists,
            deletion_requests: e.deletion_requests,
            events: e.archive.len(),
            bytes: report.bytes,
            files: report.files,
            files_written: report.written,
            files_removed: report.removed,
            muted_posts: e.left_out.muted,
            hidden_posts: e.left_out.hidden,
            deleted_posts: e.left_out.deleted,
            unsent_posts: e.left_out.unsent,
            protected_posts: e.left_out.protected,
            expired_posts: e.left_out.expired,
            posts_without_thread: e.left_out.without_thread,
        }
    }
}

/// The user's posts that people like.
#[derive(Debug, Serialize)]
pub struct LikesOfYou {
    pub mode: &'static str,
    /// The one with the latest like first.
    pub posts: Vec<LikedPost>,
    /// Likes left out: from people the user muted, or in threads they
    /// muted.
    pub muted_likes: usize,
    /// Likes left out: from people the reading mode hides.
    pub hidden_likes: usize,
}

/// One of the user's posts, and who likes it.
#[derive(Debug, Serialize)]
pub struct LikedPost {
    pub id: String,
    pub thread: String,
    pub group: String,
    pub subject: String,
    /// The first words of its body, quotes left out.
    pub excerpt: String,
    pub created_at: u64,
    pub liked_at: u64,
    /// How many people's likes are new.
    pub new: usize,
    /// The first of those people, ordered as in `likes`.
    pub new_people: Vec<Person>,
    pub likes: Likes,
}

impl From<&kremvax_client::LikesOfYou> for LikesOfYou {
    fn from(l: &kremvax_client::LikesOfYou) -> Self {
        Self {
            mode: l.mode.as_str(),
            posts: l.posts.iter().map(LikedPost::from).collect(),
            muted_likes: l.muted,
            hidden_likes: l.unknown,
        }
    }
}

impl From<&kremvax_client::LikedPost> for LikedPost {
    fn from(p: &kremvax_client::LikedPost) -> Self {
        Self {
            id: hex(&p.id),
            thread: hex(&p.thread),
            group: p.group.to_string(),
            subject: p.subject.clone(),
            excerpt: p.excerpt.clone(),
            created_at: secs(p.created_at),
            liked_at: secs(p.liked_at),
            new: p.new,
            new_people: p.new_people.iter().map(Person::from).collect(),
            likes: Likes::from(&p.likes),
        }
    }
}

/// A whole thread.
#[derive(Debug, Serialize)]
pub struct Show {
    pub id: String,
    pub group: String,
    pub subject: String,
    pub mode: &'static str,
    pub muted: Option<&'static str>,
    pub posts: Vec<Post>,
    /// How the reading mode lays the thread out, as indexes into `posts`.
    pub lines: Vec<Line>,
}

#[derive(Debug, Serialize)]
pub struct Post {
    pub id: String,
    pub parent: Option<String>,
    pub author: Person,
    pub created_at: u64,
    pub depth: usize,
    /// Set only where a reply changes the thread's subject.
    pub subject: Option<String>,
    /// Set only where the subject isn't that of the post it answers,
    /// without the old one in `(was: …)`: for its line in a tree.
    pub new_subject: Option<String>,
    /// `None` when its author deleted it.
    pub body: Option<String>,
    /// The start of what its author wrote, on one line; `None` when
    /// deleted.
    pub excerpt: Option<String>,
    /// The quotes in the body to fold, in order; empty when deleted.
    pub older_quotes: Vec<OlderQuote>,
    pub missing_parent: bool,
    /// As it was before `show` marked the thread read.
    pub unread: bool,
    pub mine: bool,
    pub pending: bool,
    pub muted: bool,
    pub hidden: bool,
    /// The people the body mentions, in order; empty when deleted.
    pub mentions: Vec<Mention>,
    pub likes: Likes,
}

/// Who likes a post.
#[derive(Debug, Serialize)]
pub struct Likes {
    /// How many people's likes count.
    pub count: usize,
    /// The user's is one of them.
    pub mine: bool,
    /// The people to name, in order: the user, then those they trust, then
    /// the rest. When many like it, only the first of them.
    pub people: Vec<Person>,
    /// Likes that don't count, from people the reading mode hides.
    pub hidden: usize,
    /// Likes that don't count, from people the user muted.
    pub muted: usize,
}

impl From<&kremvax_client::Likes> for Likes {
    fn from(l: &kremvax_client::Likes) -> Self {
        Self {
            count: l.count,
            mine: l.mine,
            people: l.people.iter().map(Person::from).collect(),
            hidden: l.unknown,
            muted: l.muted,
        }
    }
}

/// A quote inside a quote, long enough to fold: what to replace in the
/// body with something that stands for it, counted as in [`Mention`].
#[derive(Debug, Serialize)]
pub struct OlderQuote {
    pub start: usize,
    pub end: usize,
}

impl OlderQuote {
    fn all(body: &str) -> Vec<Self> {
        kremvax_client::text::older_quotes(body)
            .iter()
            .map(|range| {
                let (start, end) = characters(body, range);
                Self { start, end }
            })
            .collect()
    }
}

/// A byte range of `body` as the characters it starts and ends at.
fn characters(body: &str, range: &Range<usize>) -> (usize, usize) {
    let start = body[..range.start].chars().count();
    (start, start + body[range.clone()].chars().count())
}

/// A mention in a post's body: where its `nostr:` link is, counted in
/// characters (Unicode code points), and whom it names.
#[derive(Debug, Serialize)]
pub struct Mention {
    pub start: usize,
    pub end: usize,
    pub person: Person,
}

impl Mention {
    fn new(body: &str, m: &kremvax_client::Mention) -> Self {
        let (start, end) = characters(body, &m.range);
        Self {
            start,
            end,
            person: Person::from(&m.person),
        }
    }
}

/// A line of the thread: one post, or a run of posts the reading mode
/// folds into one line.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Line {
    Post { post: usize, depth: usize },
    Hidden { hidden: Vec<usize>, depth: usize },
}

impl From<&ThreadView> for Show {
    fn from(v: &ThreadView) -> Self {
        Self {
            id: hex(&v.id),
            group: v.group.to_string(),
            subject: v.subject.clone(),
            mode: v.mode.as_str(),
            muted: muted(v.muted),
            posts: v
                .posts
                .iter()
                .map(|p| Post {
                    id: hex(&p.id),
                    parent: p.parent.as_ref().map(hex),
                    author: Person::from(&p.author),
                    created_at: secs(p.created_at),
                    depth: p.depth,
                    subject: p.changed_subject.clone(),
                    new_subject: v.new_subject(p).map(str::to_string),
                    body: p.body.clone(),
                    excerpt: p.excerpt(|linked| match linked {
                        Linked::Person(pk) => {
                            match p.mentions.iter().find(|m| m.person.pubkey == pk) {
                                Some(m) => format!("@{}", m.person.name),
                                None => format!("@{}", view::short_npub(&pk)),
                            }
                        }
                        Linked::Post(_) => A_POST.to_string(),
                    }),
                    older_quotes: p.body.as_deref().map(OlderQuote::all).unwrap_or_default(),
                    missing_parent: p.missing_parent,
                    unread: p.unread,
                    mine: p.mine,
                    pending: p.pending,
                    muted: p.muted,
                    hidden: p.hidden,
                    mentions: p
                        .body
                        .as_deref()
                        .map(|b| p.mentions.iter().map(|m| Mention::new(b, m)).collect())
                        .unwrap_or_default(),
                    likes: Likes::from(&p.likes),
                })
                .collect(),
            lines: v
                .lines()
                .into_iter()
                .map(|l| match l.shown {
                    Shown::Post(i) => Line::Post {
                        post: i,
                        depth: l.depth,
                    },
                    Shown::Hidden(posts) => Line::Hidden {
                        hidden: posts,
                        depth: l.depth,
                    },
                })
                .collect(),
        }
    }
}

/// The posts `mark-read` was given.
#[derive(Debug, Serialize)]
pub struct MarkedRead {
    pub posts: Vec<String>,
    /// Whether any of them wasn't read before.
    pub changed: bool,
}

impl MarkedRead {
    pub fn new(posts: &[EventId], changed: bool) -> Self {
        Self {
            posts: posts.iter().map(hex).collect(),
            changed,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Mode {
    pub mode: &'static str,
    pub changed: bool,
}

#[derive(Debug, Serialize)]
pub struct Depth {
    pub depth: u8,
    pub max: u8,
    pub changed: bool,
}

// --- Writing -----------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Draft {
    pub draft: String,
}

/// The people the user can mention by name, the nearest first.
#[derive(Debug, Serialize)]
pub struct MentionableList {
    pub people: Vec<MentionablePerson>,
}

#[derive(Debug, Serialize)]
pub struct MentionablePerson {
    pub person: Person,
    /// Their display name and name, each once.
    pub names: Vec<String>,
    /// What to write in a draft to mention them: `@name`, or their link.
    pub write: String,
}

impl From<&[Mentionable]> for MentionableList {
    fn from(people: &[Mentionable]) -> Self {
        Self {
            people: people
                .iter()
                .map(|p| MentionablePerson {
                    person: Person::from(&p.author),
                    names: p.names().to_vec(),
                    write: p.write.clone(),
                })
                .collect(),
        }
    }
}

/// A post just queued.
#[derive(Debug, Serialize)]
pub struct Posted {
    pub id: String,
    /// The thread's first post: `id` itself for a new thread.
    pub thread: String,
    pub parent: Option<String>,
    pub group: String,
    /// The post's subject: a new thread's, or a reply's own, or else its
    /// thread's.
    pub subject: String,
    pub created_at: u64,
    /// The people it mentions outside quotes, in order: tagged, so they
    /// can find it.
    pub mentioned: Vec<Person>,
    /// `@word`s that named nobody the user trusts, left as text, without
    /// the `@`.
    pub unmatched: Vec<String>,
}

impl Posted {
    pub fn new(
        posted: &kremvax_client::Posted,
        thread: &ThreadView,
        parent: Option<&EventId>,
    ) -> Self {
        let event = &posted.event;
        let subject = match kremvax_client::kremvax_core::subject_tag(event) {
            Some(s) => s.to_string(),
            None => thread.subject.clone(),
        };
        Self {
            id: hex(&event.id),
            thread: hex(&thread.id),
            parent: parent.map(hex),
            group: thread.group.to_string(),
            subject,
            created_at: secs(event.created_at),
            mentioned: posted.mentioned.iter().map(Person::from).collect(),
            unmatched: posted.unmatched.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Deleted {
    pub id: String,
    /// The deletion request sent to relays at the next sync.
    pub request: String,
}

impl Deleted {
    pub fn new(id: &EventId, request: &Event) -> Self {
        Self {
            id: hex(id),
            request: hex(&request.id),
        }
    }
}

/// A post the user likes now, or no longer.
#[derive(Debug, Serialize)]
pub struct LikeChange {
    pub id: String,
    pub changed: bool,
    /// The post's likes after the change.
    pub likes: Likes,
}

impl LikeChange {
    pub fn new(id: &EventId, changed: bool, thread: &ThreadView) -> Self {
        let likes = thread.posts.iter().find(|p| p.id == *id).map(|p| &p.likes);
        Self {
            id: hex(id),
            changed,
            likes: Likes::from(likes.unwrap_or(&kremvax_client::Likes::default())),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Outbox {
    pub items: Vec<Queued>,
    pub missed: Vec<Missed>,
}

/// A relay that hasn't taken everything another relay has.
#[derive(Debug, Serialize)]
pub struct Missed {
    pub relay: String,
    pub items: usize,
    pub last_error: Option<String>,
}

impl From<&kremvax_client::Missed> for Missed {
    fn from(m: &kremvax_client::Missed) -> Self {
        Self {
            relay: m.relay.to_string(),
            items: m.items,
            last_error: m.last_error.clone(),
        }
    }
}

/// Something waiting to be sent: a post, a deletion request, a profile, a
/// trust list.
#[derive(Debug, Serialize)]
pub struct Queued {
    pub id: String,
    /// The Nostr kind: 1111 for a post.
    pub kind: u16,
    /// What it is, for people, such as `thread in comp.lang.lisp: "…"`.
    pub description: String,
    pub queued_at: u64,
    pub attempts: u32,
    pub last_error: Option<String>,
}

impl From<&OutboxEntry> for Queued {
    fn from(e: &OutboxEntry) -> Self {
        Self {
            id: hex(&e.event.id),
            kind: e.event.kind.as_u16(),
            description: view::describe_event(&e.event),
            queued_at: secs(e.queued_at),
            attempts: e.attempts,
            last_error: e.last_error.clone(),
        }
    }
}

// --- Muting and trust --------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct MuteAuthor {
    pub author: Person,
    pub changed: bool,
}

#[derive(Debug, Serialize)]
pub struct MuteThread {
    pub thread: ThreadRef,
    pub changed: bool,
}

/// A thread named by its first post, with its group and subject when that
/// post is stored.
#[derive(Debug, Serialize)]
pub struct ThreadRef {
    pub id: String,
    pub group: Option<String>,
    pub subject: Option<String>,
}

impl From<&ThreadView> for ThreadRef {
    fn from(v: &ThreadView) -> Self {
        Self {
            id: hex(&v.id),
            group: Some(v.group.to_string()),
            subject: Some(v.subject.clone()),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct MutedList {
    pub authors: Vec<MutedAuthor>,
    pub threads: Vec<MutedThread>,
}

#[derive(Debug, Serialize)]
pub struct MutedAuthor {
    pub author: Person,
    pub muted_at: u64,
}

#[derive(Debug, Serialize)]
pub struct MutedThread {
    #[serde(flatten)]
    pub thread: ThreadRef,
    pub muted_at: u64,
}

impl From<&[MutedEntry]> for MutedList {
    fn from(entries: &[MutedEntry]) -> Self {
        let mut out = Self {
            authors: Vec::new(),
            threads: Vec::new(),
        };
        for e in entries {
            match e {
                MutedEntry::Author { author, muted_at } => out.authors.push(MutedAuthor {
                    author: Person::from(author),
                    muted_at: secs(*muted_at),
                }),
                MutedEntry::Thread {
                    id,
                    group,
                    subject,
                    muted_at,
                } => out.threads.push(MutedThread {
                    thread: ThreadRef {
                        id: hex(id),
                        group: group.as_ref().map(|g| g.to_string()),
                        subject: subject.clone(),
                    },
                    muted_at: secs(*muted_at),
                }),
            }
        }
        out
    }
}

/// After `trust`, `untrust`, `distrust` or `undistrust`.
#[derive(Debug, Serialize)]
pub struct PersonChange {
    /// With the marks as they are after the change.
    pub person: Person,
    pub changed: bool,
    /// For `trust`: other people trusted under the same name, one of whom
    /// may be a copy. Empty for the other commands.
    pub namesakes: Vec<Person>,
}

#[derive(Debug, Serialize)]
pub struct TrustedList {
    pub depth: u8,
    pub trusted: Vec<TrustedPerson>,
    pub distrusted: Vec<DistrustedPerson>,
    pub through_others: Vec<Person>,
}

#[derive(Debug, Serialize)]
pub struct TrustedPerson {
    pub person: Person,
    pub trusted_at: u64,
}

#[derive(Debug, Serialize)]
pub struct DistrustedPerson {
    pub person: Person,
    pub distrusted_at: u64,
}

impl TrustedList {
    pub fn new(
        depth: u8,
        trusted: &[TrustedEntry],
        distrusted: &[DistrustedEntry],
        others: &[Author],
    ) -> Self {
        Self {
            depth,
            trusted: trusted
                .iter()
                .map(|e| TrustedPerson {
                    person: Person::from(&e.author),
                    trusted_at: secs(e.trusted_at),
                })
                .collect(),
            distrusted: distrusted
                .iter()
                .map(|e| DistrustedPerson {
                    person: Person::from(&e.author),
                    distrusted_at: secs(e.distrusted_at),
                })
                .collect(),
            through_others: others.iter().map(Person::from).collect(),
        }
    }
}

// --- Errors ------------------------------------------------------------------

/// An error, as `{"error": {"kind": …, "message": …, …}}`. The kind is for
/// programs and stays; the message is for people and may be reworded.
#[derive(Debug, Serialize)]
pub struct ErrorOut {
    pub error: ErrorBody,
}

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub kind: &'static str,
    pub message: String,
    #[serde(flatten)]
    pub fields: ErrorFields,
}

/// What some kinds of error carry besides their message. Fields not set
/// are left out.
#[derive(Debug, Default, Serialize)]
pub struct ErrorFields {
    /// The post id given: `not_found`, `ambiguous_id`, `not_a_post`,
    /// `thread_missing`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// How many posts the id matches: `ambiguous_id`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matches: Option<usize>,
    /// What was given for a person: `not_a_person`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// The name, and the keys of the people who use it: `several_people`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub npubs: Option<Vec<String>>,
    /// What each relay did: `unreached`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<Relay>>,
}

impl ErrorOut {
    pub fn new(kind: &'static str, message: String, fields: ErrorFields) -> Self {
        Self {
            error: ErrorBody {
                kind,
                message,
                fields,
            },
        }
    }
}

/// The kind of a library error, and the fields it carries.
pub fn library_error(e: &kremvax_client::Error) -> (&'static str, ErrorFields) {
    use kremvax_client::Error as E;
    let mut f = ErrorFields::default();
    let kind = match e {
        E::NotInitialized(_) => "not_initialized",
        E::AlreadyInitialized(_) => "already_initialized",
        E::NotFound(id) => {
            f.id = Some(id.clone());
            "not_found"
        }
        E::Ambiguous(id, n) => {
            f.id = Some(id.clone());
            f.matches = Some(*n);
            "ambiguous_id"
        }
        E::NotAPost(id) => {
            f.id = Some(id.clone());
            "not_a_post"
        }
        E::Deleted(id) => {
            f.id = Some(id.clone());
            "deleted"
        }
        E::ThreadMissing(id) => {
            f.id = Some(id.clone());
            "thread_missing"
        }
        E::NotYourPost => "not_your_post",
        E::NotAPerson(input) => {
            f.input = Some(input.clone());
            "not_a_person"
        }
        E::SeveralPeople(name, npubs) => {
            f.name = Some(name.clone());
            f.npubs = Some(npubs.clone());
            "several_people"
        }
        E::NoRelays => "no_relays",
        E::Draft(_) => "draft",
        E::OwnEventsNotFetched => "sync_first",
        E::Relay(_) => "relay",
        E::NotAnArchive { .. } => "not_an_archive",
        _ => "error",
    };
    (kind, f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kremvax_client::nostr_sdk::prelude::Keys;
    use kremvax_client::{GroupName, PostView};
    use serde_json::{Value, json};

    fn value(v: &impl Serialize) -> Value {
        serde_json::to_value(v).unwrap()
    }

    fn person(name: &str) -> Author {
        Author {
            name: name.to_string(),
            ..Author::new(Keys::generate().public_key(), None)
        }
    }

    fn id(n: u8) -> EventId {
        EventId::from_byte_array([n; 32])
    }

    #[test]
    fn a_person_carries_keys_and_trust_marks() {
        let bob = person("bob");
        let carol = Author {
            trusted: true,
            via: vec![Voucher {
                pubkey: bob.pubkey,
                name: "bob".into(),
            }],
            ..person("carol")
        };
        let v = value(&Person::from(&carol));
        assert_eq!(v["name"], "carol");
        assert_eq!(v["pubkey"], carol.pubkey.to_hex());
        assert!(v["npub"].as_str().unwrap().starts_with("npub1"));
        assert_eq!(v["trusted"], true);
        assert_eq!(v["distrusted"], false);
        assert_eq!(v["shares_trusted_name"], false);
        assert_eq!(
            v["via"],
            json!([{ "pubkey": bob.pubkey.to_hex(), "npub": bob.npub(), "name": "bob" }])
        );
    }

    #[test]
    fn thread_lists_keep_every_thread_with_its_flags() {
        let thread = |n: u8, muted: Option<Muted>, unknown_starter: bool| ThreadSummary {
            id: id(n),
            group: GroupName::parse("test.kremvax").unwrap(),
            author: person("nova"),
            created_at: Timestamp::from(1_765_000_000),
            last_post_at: Timestamp::from(1_765_000_000 + u64::from(n)),
            subject: format!("Thread {n}"),
            replies: 2,
            unread: 1,
            hidden: 3,
            unknown: 4,
            muted,
            unknown_starter,
        };
        let group = GroupName::parse("test.kremvax").unwrap();
        let list = Threads::new(
            &group,
            false,
            ReadingMode::Collapse,
            &[
                thread(1, None, true),
                thread(2, Some(Muted::Thread), false),
                thread(3, Some(Muted::Author), false),
                thread(4, None, false),
            ],
            true,
            None,
        );
        let v = value(&list);
        assert_eq!(v["group"], "test.kremvax");
        assert_eq!(v["may_have_older"], true);
        assert_eq!(v["older"], Value::Null);
        assert_eq!(v["subscribed"], false);
        assert_eq!(v["mode"], "collapse");
        let threads = v["threads"].as_array().unwrap();
        // The thread behind the strangers line goes last.
        let subjects: Vec<&str> = threads
            .iter()
            .map(|t| t["subject"].as_str().unwrap())
            .collect();
        assert_eq!(subjects, ["Thread 2", "Thread 3", "Thread 4", "Thread 1"]);
        assert_eq!(threads[0]["muted"], "thread");
        assert_eq!(threads[1]["muted"], "author");
        assert_eq!(threads[2]["muted"], Value::Null);
        assert_eq!(threads[3]["hidden"], true);
        assert_eq!(threads[0]["hidden"], false);
        // Muted means mutes; hidden means the reading mode.
        assert_eq!(threads[0]["muted_replies"], 3);
        assert_eq!(threads[0]["hidden_replies"], 4);
        assert_eq!(threads[0]["id"], id(2).to_hex());
        assert_eq!(threads[0]["last_post_at"], 1_765_000_002);
    }

    #[test]
    fn a_thread_gives_its_posts_and_the_reading_modes_lines() {
        let post = |n: u8, parent: Option<u8>, depth: usize, prefix: &str, hidden: bool| PostView {
            id: id(n),
            author: person(&format!("p{n}")),
            created_at: Timestamp::from(1_765_000_000),
            parent: parent.map(id),
            depth,
            prefix: prefix.to_string(),
            continuation: String::new(),
            changed_subject: None,
            body: Some(format!("Post {n}.")),
            missing_parent: false,
            unread: !hidden,
            mine: false,
            pending: false,
            muted: false,
            hidden,
            links: vec![],
            mentions: Vec::new(),
            likes: kremvax_client::Likes {
                count: usize::from(n),
                mine: n == 2,
                people: vec![person("alice")],
                unknown: 7,
                muted: 1,
            },
        };
        let mut view = ThreadView {
            id: id(1),
            group: GroupName::parse("test.kremvax").unwrap(),
            subject: "New here".into(),
            posts: vec![
                post(1, None, 0, "", false),
                post(2, Some(1), 1, "├─ ", true),
                post(3, Some(1), 1, "├─ ", true),
                post(4, Some(1), 1, "├─ ", false),
                post(5, Some(1), 1, "└─ ", true),
            ],
            muted: Some(Muted::Thread),
            mode: ReadingMode::Collapse,
        };
        view.posts[3].changed_subject = Some("Welcome".into());
        view.posts[4].body = None;

        let v = value(&Show::from(&view));
        assert_eq!(v["subject"], "New here");
        assert_eq!(v["mode"], "collapse");
        assert_eq!(v["muted"], "thread");
        let posts = v["posts"].as_array().unwrap();
        assert_eq!(posts.len(), 5, "every post, hidden ones included");
        assert_eq!(posts[0]["parent"], Value::Null);
        assert_eq!(posts[1]["parent"], id(1).to_hex());
        assert_eq!(posts[1]["hidden"], true);
        assert_eq!(posts[1]["body"], "Post 2.");
        assert_eq!(posts[3]["subject"], "Welcome");
        assert_eq!(posts[0]["subject"], Value::Null);
        assert_eq!(posts[4]["body"], Value::Null, "deleted");
        assert_eq!(posts[4]["excerpt"], Value::Null, "deleted");
        assert_eq!(posts[4]["older_quotes"], json!([]));
        assert_eq!(posts[1]["excerpt"], "Post 2.");
        assert_eq!(posts[3]["new_subject"], "Welcome");
        assert_eq!(posts[1]["new_subject"], Value::Null);
        assert!(posts[0].get("prefix").is_none(), "no box drawing");
        let likes = &posts[1]["likes"];
        assert_eq!((&likes["count"], &likes["mine"]), (&json!(2), &json!(true)));
        assert_eq!(likes["people"][0]["name"], "alice");
        assert_eq!((&likes["hidden"], &likes["muted"]), (&json!(7), &json!(1)));
        assert_eq!(
            v["lines"],
            json!([
                { "post": 0, "depth": 0 },
                { "hidden": [1, 2], "depth": 1 },
                { "post": 3, "depth": 1 },
                { "hidden": [4], "depth": 1 },
            ])
        );

        view.mode = ReadingMode::Trusted;
        let v = value(&Show::from(&view));
        assert_eq!(
            v["lines"],
            json!([{ "post": 0, "depth": 0 }, { "post": 3, "depth": 1 }])
        );
    }

    #[test]
    fn errors_have_a_kind_and_their_own_fields() {
        let e = kremvax_client::Error::SeveralPeople(
            "bob".into(),
            vec!["npub1a".into(), "npub1b".into()],
        );
        let (kind, fields) = library_error(&e);
        let v = value(&ErrorOut::new(kind, e.to_string(), fields));
        assert_eq!(
            v,
            json!({ "error": {
                "kind": "several_people",
                "message": e.to_string(),
                "name": "bob",
                "npubs": ["npub1a", "npub1b"],
            }})
        );

        let e = kremvax_client::Error::Ambiguous("abcd1234".into(), 2);
        let (kind, fields) = library_error(&e);
        assert_eq!(kind, "ambiguous_id");
        assert_eq!(fields.id.as_deref(), Some("abcd1234"));
        assert_eq!(fields.matches, Some(2));

        let e = kremvax_client::Error::MuteSelf;
        assert_eq!(library_error(&e).0, "error");
    }

    #[test]
    fn replies_to_you_say_where_they_are_and_what_was_left_out() {
        let group = GroupName::parse("test.kremvax").unwrap();
        let reply = ReplyToYou {
            id: id(3),
            thread: id(1),
            parent: id(2),
            group: group.clone(),
            subject: "This is a test".into(),
            author: person("rms"),
            created_at: Timestamp::from(1_766_000_000),
            to_your_post: true,
            in_your_thread: false,
            mentions_you: true,
            unread: true,
        };
        let replies = RepliesToYou {
            replies: vec![reply],
            threads: Vec::new(),
            muted: 1,
            unknown: 2,
            mode: ReadingMode::Trusted,
        };
        let v = value(&Replies::from(&replies));
        assert_eq!(v["mode"], "trusted");
        assert_eq!(v["muted_replies"], 1);
        assert_eq!(v["hidden_replies"], 2);
        let r = &v["replies"][0];
        assert_eq!(r["id"], id(3).to_hex());
        assert_eq!(r["thread"], id(1).to_hex());
        assert_eq!(r["parent"], id(2).to_hex());
        assert_eq!(r["group"], "test.kremvax");
        assert_eq!(r["subject"], "This is a test");
        assert_eq!(r["author"]["name"], "rms");
        assert_eq!(r["created_at"], 1_766_000_000);
        assert_eq!(r["to_your_post"], true);
        assert_eq!(r["in_your_thread"], false);
        assert_eq!(r["mentions_you"], true);
        assert_eq!(r["unread"], true);
    }

    #[test]
    fn mentions_count_characters() {
        let bob = person("bob");
        let link = format!("nostr:{}", bob.pubkey.to_bech32().unwrap());
        let body = format!("é {link}!");
        let range = kremvax_client::text::mentions(&body)[0].0.clone();
        let m = value(&Mention::new(
            &body,
            &kremvax_client::Mention {
                range,
                person: bob.clone(),
            },
        ));
        assert_eq!(m["start"], 2);
        assert_eq!(m["end"], 2 + link.len());
        assert_eq!(m["person"]["name"], "bob");
        assert_eq!(m["person"]["npub"], bob.npub());
    }

    #[test]
    fn version_lists_the_features() {
        let v = value(&Version::new());
        assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(
            v["features"],
            json!([
                "json",
                "paths",
                "replies",
                "mentions",
                "likes",
                "likes_of_you",
                "older_quotes",
                "read_marks",
                "excerpts",
                "mentionable",
                "new_posts",
                "traffic",
                "older_threads",
                "whole_sync",
                "posts",
                "people",
                "export",
                "raw"
            ])
        );
    }
}
