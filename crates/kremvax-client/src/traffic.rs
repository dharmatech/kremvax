//! Traffic statistics: what Kremvax asks of each relay, and how much data
//! that takes.
//!
//! Every connection counts what goes by, in memory: the questions of each
//! kind, the items a relay sent back and how many of them were new, the
//! posts sent, the bytes each way and the time spent waiting. Counting asks
//! nothing of a relay. The counts are in [`RelayReport::traffic`], for
//! whoever wants to show them.
//!
//! They are forgotten afterwards, unless the user asks to keep them
//! ([`Kremvax::keep_traffic`]). Then each sync, scan and download adds a
//! line per relay to `traffic.db`, beside the other files, for
//! [`Kremvax::traffic`] to add up by the hour or the day. They stay on this
//! computer: nothing sends them anywhere. Whether they are kept is written
//! in that file too, so it takes effect at once in every Kremvax that is
//! open, and as long as it was never asked for, there is no such file.
//!
//! Bytes are those of the Nostr messages, as nostr-sdk counts them. What a
//! connection takes besides, to open it, encrypt it and frame each message,
//! is not in them.
//!
//! [`lookup_profile`](crate::lookup_profile) isn't counted: it runs before
//! there is an identity to keep anything for, and asks each relay one
//! question.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use nostr_sdk::prelude::*;
use rusqlite::{Connection, OptionalExtension, params};

use crate::Kremvax;
use crate::error::Result;
use crate::sync::RelayReport;
use crate::trust::TRUST_LIST_KIND;

/// How long statistics are kept, in days.
pub const TRAFFIC_DAYS: u64 = 30;

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

/// What a question asks a relay for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Question {
    /// What is new since the last check, by the names of the groups and by
    /// people: any of the questions of a short check.
    ShortCheck,
    /// New threads in a group.
    Threads,
    /// New replies to the threads in a group.
    Replies,
    /// Likes and other reactions to some posts.
    Likes,
    /// Deletion requests for some posts and likes.
    Deletions,
    /// Replies to the user, and posts in their threads.
    RepliesToYou,
    Profiles,
    TrustLists,
    /// Posts that others point to, by their ids.
    PostsById,
    /// Everything under a name such as `comp`, in a scan.
    UnderName,
    /// Threads in every group, in a scan of everything.
    EveryGroup,
    Other,
}

impl Question {
    pub const ALL: [Self; 12] = [
        Self::ShortCheck,
        Self::Threads,
        Self::Replies,
        Self::Likes,
        Self::Deletions,
        Self::RepliesToYou,
        Self::Profiles,
        Self::TrustLists,
        Self::PostsById,
        Self::UnderName,
        Self::EveryGroup,
        Self::Other,
    ];

    /// What `filter` asks for. It goes by the filter, so that no question
    /// is left out because someone forgot to say what it is. Only a short
    /// check says so itself: its filters look like others.
    pub fn of(filter: &Filter) -> Self {
        let asks = |kind: Kind| filter.kinds.as_ref().is_some_and(|k| k.contains(&kind));
        let by = |tag: SingleLetterTag| filter.generic_tags.contains_key(&tag);
        if filter.ids.is_some() {
            Self::PostsById
        } else if asks(Kind::Metadata) {
            Self::Profiles
        } else if asks(TRUST_LIST_KIND) {
            Self::TrustLists
        } else if asks(Kind::Reaction) {
            Self::Likes
        } else if asks(Kind::EventDeletion) {
            Self::Deletions
        } else if !asks(Kind::Comment) {
            Self::Other
        } else if by(SingleLetterTag::UPPERCASE_I) {
            Self::Threads
        } else if by(SingleLetterTag::UPPERCASE_E) {
            Self::Replies
        } else if by(SingleLetterTag::LOWERCASE_P) || by(SingleLetterTag::UPPERCASE_P) {
            Self::RepliesToYou
        } else if by(SingleLetterTag::LOWERCASE_T) {
            Self::UnderName
        } else if by(SingleLetterTag::UPPERCASE_K) {
            Self::EveryGroup
        } else {
            Self::Other
        }
    }

    /// A name for programs, which never changes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ShortCheck => "short_check",
            Self::Threads => "threads",
            Self::Replies => "replies",
            Self::Likes => "likes",
            Self::Deletions => "deletions",
            Self::RepliesToYou => "replies_to_you",
            Self::Profiles => "profiles",
            Self::TrustLists => "trust_lists",
            Self::PostsById => "posts_by_id",
            Self::UnderName => "under_name",
            Self::EveryGroup => "every_group",
            Self::Other => "other",
        }
    }

    fn parse(name: &str) -> Self {
        let known = Self::ALL.into_iter().find(|q| q.as_str() == name);
        known.unwrap_or(Self::Other)
    }

    /// A name for people.
    pub fn label(self) -> &'static str {
        match self {
            Self::ShortCheck => "short check",
            Self::Threads => "new threads",
            Self::Replies => "new replies",
            Self::Likes => "likes",
            Self::Deletions => "deletions",
            Self::RepliesToYou => "replies to you",
            Self::Profiles => "profiles",
            Self::TrustLists => "trust lists",
            Self::PostsById => "posts by id",
            Self::UnderName => "all under a name",
            Self::EveryGroup => "every group",
            Self::Other => "other",
        }
    }
}

/// Questions of one kind, or posts sent, added up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    /// How many questions, or posts.
    pub count: usize,
    /// Those the relay refused, or didn't answer in full in time.
    pub failed: usize,
    /// Items the relay sent back: posts, likes, profiles and so on.
    pub items: usize,
    /// Those of them stored for the first time.
    pub new: usize,
    pub bytes_up: u64,
    pub bytes_down: u64,
    /// Time from asking until the answer was complete. Questions asked
    /// together were waited for once.
    pub waited: Duration,
}

impl Tally {
    fn add(&mut self, other: &Self) {
        self.count += other.count;
        self.failed += other.failed;
        self.items += other.items;
        self.new += other.new;
        self.bytes_up += other.bytes_up;
        self.bytes_down += other.bytes_down;
        self.waited += other.waited;
    }
}

/// What went by between Kremvax and one relay.
#[derive(Debug, Clone, Default)]
pub struct Traffic {
    /// Connections opened. More than one in a sync if the relay hung up in
    /// the middle, and none if it could not be reached.
    pub connections: usize,
    /// The questions, by kind.
    pub asked: BTreeMap<Question, Tally>,
    /// The user's posts, likes, profile and so on, sent to this relay.
    pub sent: Tally,
    /// The part of the time waited in which Kremvax waited for another relay
    /// too, and that is in its count as well: offering both the same thing,
    /// or asking both at once.
    shared: Duration,
    meter: Option<Meter>,
}

/// nostr-sdk's counters for a connection, and how far they were counted.
#[derive(Debug, Clone)]
struct Meter {
    stats: RelayConnectionStats,
    up: usize,
    down: usize,
    last: Exchange,
}

/// What a message between Kremvax and a relay belongs to.
#[derive(Debug, Clone, Copy)]
enum Exchange {
    Question(Question),
    Post,
}

impl Traffic {
    /// Every question and every post sent, added up. `count` and `failed`
    /// are of the questions alone.
    pub fn total(&self) -> Tally {
        let mut total = Tally::default();
        for tally in self.asked.values() {
            total.add(tally);
        }
        let (count, failed) = (total.count, total.failed);
        total.add(&self.sent);
        Tally {
            count,
            failed,
            ..total
        }
    }

    fn add(&mut self, other: &Self) {
        self.connections += other.connections;
        for (question, tally) in &other.asked {
            self.asked.entry(*question).or_default().add(tally);
        }
        self.sent.add(&other.sent);
        self.shared += other.shared;
    }

    /// Count what goes by on the connection `stats` is about.
    pub(crate) fn watch(&mut self, stats: RelayConnectionStats) {
        self.connections = stats.success();
        self.meter = Some(Meter {
            stats,
            up: 0,
            down: 0,
            last: Exchange::Question(Question::Other),
        });
    }

    fn tally(&mut self, exchange: Exchange) -> &mut Tally {
        match exchange {
            Exchange::Question(question) => self.asked.entry(question).or_default(),
            Exchange::Post => &mut self.sent,
        }
    }

    /// Put the bytes that went by since the last time down to `exchange`.
    ///
    /// After an answer, nostr-sdk tells the relay that the question is
    /// closed, 44 bytes, at a moment of its own: those may be put down to
    /// the next question instead. The sum is right all the same.
    fn read_meter(&mut self, exchange: Exchange) {
        let Some(meter) = &mut self.meter else {
            return;
        };
        let (up, down) = (meter.stats.bytes_sent(), meter.stats.bytes_received());
        let bytes_up = (up - meter.up) as u64;
        let bytes_down = (down - meter.down) as u64;
        (meter.up, meter.down, meter.last) = (up, down, exchange);
        if bytes_up + bytes_down > 0 {
            let tally = self.tally(exchange);
            tally.bytes_up += bytes_up;
            tally.bytes_down += bytes_down;
        }
    }

    /// A question was asked, and the relay sent `items` back.
    pub(crate) fn asked(
        &mut self,
        question: Question,
        items: usize,
        answered: bool,
        waited: Duration,
    ) {
        let tally = self.asked.entry(question).or_default();
        tally.count += 1;
        tally.failed += usize::from(!answered);
        tally.items += items;
        tally.waited += waited;
        self.read_meter(Exchange::Question(question));
    }

    /// The questions of a short check were asked together, each with its own
    /// count in `each`, and after so long all of them were answered. Their
    /// bytes can't be told apart.
    pub(crate) fn together(&mut self, each: Vec<Self>, waited: Duration) {
        let tally = self.asked.entry(Question::ShortCheck).or_default();
        for traffic in each {
            for count in traffic.asked.values() {
                tally.add(&Tally {
                    waited: Duration::ZERO,
                    ..*count
                });
            }
        }
        tally.waited += waited;
        self.read_meter(Exchange::Question(Question::ShortCheck));
    }

    /// `new` of the items that answered `question` were stored for the
    /// first time.
    pub(crate) fn stored(&mut self, question: Question, new: usize) {
        if new > 0 {
            self.asked.entry(question).or_default().new += new;
        }
    }

    /// The last question asked.
    pub(crate) fn last_question(&self) -> Question {
        match self.meter.as_ref().map(|m| m.last) {
            Some(Exchange::Question(question)) => question,
            _ => Question::Other,
        }
    }

    /// The relay was offered a post of the user's: `together` with others,
    /// of which the first has counted the wait already, or by itself.
    pub(crate) fn offered(&mut self, accepted: bool, waited: Duration, together: bool) {
        if together {
            self.shared += waited;
        }
        self.sent.count += 1;
        self.sent.failed += usize::from(!accepted);
        self.sent.waited += waited;
        self.read_meter(Exchange::Post);
    }

    /// For so long, another relay was waited for at the same time, and has
    /// that in its count.
    pub(crate) fn shared(&mut self, waited: Duration) {
        self.shared += waited;
    }

    /// The connection is closed: count what went by last.
    pub(crate) fn hung_up(&mut self) {
        if let Some(meter) = &self.meter {
            let last = meter.last;
            self.connections = meter.stats.success();
            self.read_meter(last);
            self.meter = None;
        }
    }
}

/// What Kremvax connects to relays for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Errand {
    Sync,
    /// Sending a post as soon as it is written ([`Kremvax::send`]).
    Send,
    /// Looking for groups ([`Kremvax::scan`]).
    Scan,
    /// Fetching something the user asked for: a post someone linked to
    /// ([`Kremvax::download`]), or older threads
    /// ([`Kremvax::older_threads`]).
    Download,
}

impl Errand {
    fn as_str(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Send => "send",
            Self::Scan => "scan",
            Self::Download => "download",
        }
    }
}

/// How long a sync or a scan took.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Took {
    /// From start to end. What is left after `connecting` and `waiting` is
    /// work on this computer.
    pub all: Duration,
    /// Connecting to the relays, to all of them at once.
    pub connecting: Duration,
    /// Waiting for the relays' answers. Less than their [`Tally::waited`]
    /// added up, when several were asked or sent something at once.
    pub waiting: Duration,
}

/// Open connections to the relays, for one errand.
pub(crate) struct Line {
    pub client: Client,
    pub started: Instant,
    pub connecting: Duration,
}

/// How [`Kremvax::traffic`] adds statistics up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Hour,
    /// From midnight to midnight, in UTC.
    Day,
}

impl Step {
    fn secs(self) -> u64 {
        match self {
            Self::Hour => HOUR,
            Self::Day => DAY,
        }
    }
}

/// The statistics kept on this computer, added up.
#[derive(Debug, Clone)]
pub struct TrafficHistory {
    /// Since when statistics have been kept, or `None` while they aren't.
    pub kept_since: Option<Timestamp>,
    /// The start of the first hour or day asked for.
    pub since: Timestamp,
    /// One entry per relay, by its address.
    pub relays: Vec<RelayHistory>,
}

/// The statistics of one relay.
#[derive(Debug, Clone)]
pub struct RelayHistory {
    pub relay: String,
    /// The hours or days with any traffic, oldest first.
    pub periods: Vec<Period>,
    /// All of them together, from the start of the first.
    pub total: Period,
}

/// An hour or a day with one relay.
#[derive(Debug, Clone)]
pub struct Period {
    pub start: Timestamp,
    /// Syncs, those that could not reach the relay included.
    pub syncs: usize,
    /// Scans, for Browse.
    pub scans: usize,
    /// Posts downloaded because someone linked to them.
    pub downloads: usize,
    pub traffic: Traffic,
}

impl Period {
    fn new(start: Timestamp) -> Self {
        Self {
            start,
            syncs: 0,
            scans: 0,
            downloads: 0,
            traffic: Traffic::default(),
        }
    }

    fn add(&mut self, other: &Self) {
        self.syncs += other.syncs;
        self.scans += other.scans;
        self.downloads += other.downloads;
        self.traffic.add(&other.traffic);
    }
}

// --- The file ------------------------------------------------------------------

/// `calls` has a line for each relay in each errand, `tallies` one for each
/// kind of question asked in it, and one, `posts`, for the posts sent.
/// `kept` has the time since when statistics are kept, while they are.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS kept (since INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS calls (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    errand TEXT NOT NULL,
    relay TEXT NOT NULL,
    connections INTEGER NOT NULL,
    ms INTEGER NOT NULL,
    connecting_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS calls_at ON calls (at);
CREATE TABLE IF NOT EXISTS tallies (
    call INTEGER NOT NULL,
    what TEXT NOT NULL,
    count INTEGER NOT NULL,
    failed INTEGER NOT NULL,
    items INTEGER NOT NULL,
    new INTEGER NOT NULL,
    bytes_up INTEGER NOT NULL,
    bytes_down INTEGER NOT NULL,
    ms INTEGER NOT NULL,
    PRIMARY KEY (call, what)
) WITHOUT ROWID;
";

/// `tallies.what` for the posts sent.
const POSTS: &str = "posts";

struct Records {
    conn: Connection,
}

impl Records {
    /// Open the file, making it if there is none.
    fn create(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Open the file if there is one.
    fn open(path: &Path) -> Result<Option<Self>> {
        if path.exists() {
            Self::create(path).map(Some)
        } else {
            Ok(None)
        }
    }

    fn kept_since(&self) -> Result<Option<Timestamp>> {
        let since = self
            .conn
            .query_row("SELECT since FROM kept", [], |r| r.get::<_, i64>(0))
            .optional()?;
        Ok(since.map(time))
    }

    fn keep(&self, on: bool, now: Timestamp) -> Result<()> {
        if on {
            self.conn
                .execute("INSERT INTO kept (since) VALUES (?1)", [secs(now)])?;
        } else {
            self.conn.execute("DELETE FROM kept", [])?;
        }
        Ok(())
    }

    /// Add an errand that began at `at`, and forget those too old to keep.
    fn add(
        &mut self,
        errand: Errand,
        at: Timestamp,
        took: Took,
        relays: &[RelayReport],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        let too_old = secs(at) - (TRAFFIC_DAYS * DAY) as i64;
        tx.execute(
            "DELETE FROM tallies WHERE call IN (SELECT id FROM calls WHERE at < ?1)",
            [too_old],
        )?;
        tx.execute("DELETE FROM calls WHERE at < ?1", [too_old])?;
        for relay in relays {
            tx.execute(
                "INSERT INTO calls (at, errand, relay, connections, ms, connecting_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    secs(at),
                    errand.as_str(),
                    relay.url.to_string(),
                    relay.traffic.connections as i64,
                    millis(took.all),
                    millis(took.connecting),
                ],
            )?;
            let call = tx.last_insert_rowid();
            let add = |what: &str, t: &Tally| {
                tx.execute(
                    "INSERT INTO tallies VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        call,
                        what,
                        t.count as i64,
                        t.failed as i64,
                        t.items as i64,
                        t.new as i64,
                        t.bytes_up as i64,
                        t.bytes_down as i64,
                        millis(t.waited),
                    ],
                )
            };
            for (question, tally) in &relay.traffic.asked {
                add(question.as_str(), tally)?;
            }
            if relay.traffic.sent != Tally::default() {
                add(POSTS, &relay.traffic.sent)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The hours or days from `since` on, by relay and then by time.
    fn periods(&self, since: Timestamp, step: Step) -> Result<Vec<RelayHistory>> {
        let mut found: BTreeMap<String, BTreeMap<u64, Period>> = BTreeMap::new();
        let mut period = |relay: String, at: i64, change: &mut dyn FnMut(&mut Period)| {
            let start = time(at).as_secs() / step.secs() * step.secs();
            let periods = found.entry(relay).or_default();
            let start = Timestamp::from(start);
            change(
                periods
                    .entry(start.as_secs())
                    .or_insert_with(|| Period::new(start)),
            );
        };

        let mut calls = self
            .conn
            .prepare("SELECT relay, at, errand, connections FROM calls WHERE at >= ?1")?;
        let mut rows = calls.query([secs(since)])?;
        while let Some(r) = rows.next()? {
            let errand: String = r.get(2)?;
            let connections = size(r.get(3)?);
            period(r.get(0)?, r.get(1)?, &mut |p| {
                p.traffic.connections += connections;
                match errand.as_str() {
                    "scan" => p.scans += 1,
                    "download" => p.downloads += 1,
                    // It shows in the posts sent, and in the connections.
                    "send" => {}
                    _ => p.syncs += 1,
                }
            });
        }

        let mut tallies = self.conn.prepare(
            "SELECT relay, at, what, count, failed, items, new, bytes_up, bytes_down, tallies.ms
             FROM tallies JOIN calls ON calls.id = call WHERE at >= ?1",
        )?;
        let mut rows = tallies.query([secs(since)])?;
        while let Some(r) = rows.next()? {
            let what: String = r.get(2)?;
            let tally = Tally {
                count: size(r.get(3)?),
                failed: size(r.get(4)?),
                items: size(r.get(5)?),
                new: size(r.get(6)?),
                bytes_up: size(r.get(7)?) as u64,
                bytes_down: size(r.get(8)?) as u64,
                waited: Duration::from_millis(size(r.get(9)?) as u64),
            };
            period(r.get(0)?, r.get(1)?, &mut |p| {
                let exchange = match what.as_str() {
                    POSTS => Exchange::Post,
                    what => Exchange::Question(Question::parse(what)),
                };
                p.traffic.tally(exchange).add(&tally);
            });
        }

        Ok(found
            .into_iter()
            .map(|(relay, periods)| {
                let periods: Vec<Period> = periods.into_values().collect();
                let mut total = Period::new(periods.first().map_or(since, |p| p.start));
                for period in &periods {
                    total.add(period);
                }
                RelayHistory {
                    relay,
                    periods,
                    total,
                }
            })
            .collect())
    }

    /// Forget everything, but for whether to keep more, from `now` on.
    fn clear(&self, now: Timestamp) -> Result<()> {
        self.conn
            .execute("UPDATE kept SET since = ?1", [secs(now)])?;
        self.conn
            .execute_batch("DELETE FROM tallies; DELETE FROM calls; VACUUM;")?;
        Ok(())
    }
}

fn secs(t: Timestamp) -> i64 {
    t.as_secs() as i64
}

fn time(secs: i64) -> Timestamp {
    Timestamp::from(secs.max(0) as u64)
}

fn millis(d: Duration) -> i64 {
    d.as_millis() as i64
}

fn size(n: i64) -> usize {
    n.max(0) as usize
}

impl Kremvax {
    /// Whether traffic statistics are kept, and since when.
    pub fn traffic_kept_since(&self) -> Result<Option<Timestamp>> {
        match Records::open(&self.paths().traffic_db())? {
            Some(records) => records.kept_since(),
            None => Ok(None),
        }
    }

    /// Keep traffic statistics from now on, or stop: those kept so far
    /// stay. Returns false if that is how it was already.
    pub fn keep_traffic(&self, on: bool) -> Result<bool> {
        if self.traffic_kept_since()?.is_some() == on {
            return Ok(false);
        }
        Records::create(&self.paths().traffic_db())?.keep(on, Timestamp::now())?;
        Ok(true)
    }

    /// Forget the statistics kept so far. Whether more are kept doesn't
    /// change.
    pub fn clear_traffic(&self) -> Result<()> {
        match Records::open(&self.paths().traffic_db())? {
            Some(records) => records.clear(Timestamp::now()),
            None => Ok(()),
        }
    }

    /// The statistics kept on this computer: those of the last `steps`
    /// hours or days, this one included. Asks no relay anything.
    pub fn traffic(&self, step: Step, steps: u64) -> Result<TrafficHistory> {
        let now = Timestamp::now().as_secs() / step.secs();
        let first = now.saturating_sub(steps.saturating_sub(1));
        let since = Timestamp::from(first * step.secs());
        let records = Records::open(&self.paths().traffic_db())?;
        Ok(match records {
            Some(records) => TrafficHistory {
                kept_since: records.kept_since()?,
                since,
                relays: records.periods(since, step)?,
            },
            None => TrafficHistory {
                kept_since: None,
                since,
                relays: Vec::new(),
            },
        })
    }

    /// Close the connections, finish counting, and keep the counts if the
    /// user wants them.
    pub(crate) async fn hang_up(
        &self,
        line: Line,
        errand: Errand,
        relays: &mut [RelayReport],
    ) -> Took {
        line.client.shutdown().await;
        for relay in relays.iter_mut() {
            relay.traffic.hung_up();
        }
        let took = Took {
            all: line.started.elapsed(),
            connecting: line.connecting,
            waiting: relays
                .iter()
                .map(|r| r.traffic.total().waited - r.traffic.shared)
                .sum(),
        };
        // A sync that worked hasn't failed because its statistics could not
        // be written: they have a gap then.
        let _ = self.note_traffic(errand, took, relays);
        took
    }

    fn note_traffic(&self, errand: Errand, took: Took, relays: &[RelayReport]) -> Result<()> {
        let Some(mut records) = Records::open(&self.paths().traffic_db())? else {
            return Ok(());
        };
        if records.kept_since()?.is_none() {
            return Ok(());
        }
        let at = Timestamp::from(
            Timestamp::now()
                .as_secs()
                .saturating_sub(took.all.as_secs()),
        );
        records.add(errand, at, took, relays)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay(url: &str, items: usize) -> RelayReport {
        let mut report = RelayReport::new(RelayUrl::parse(url).unwrap(), true);
        report.traffic.connections = 1;
        report.traffic.asked.insert(
            Question::Threads,
            Tally {
                count: 2,
                failed: 1,
                items,
                new: 1,
                bytes_up: 300,
                bytes_down: 5_000,
                waited: Duration::from_millis(80),
            },
        );
        report
    }

    fn at(secs: u64) -> Timestamp {
        Timestamp::from(secs)
    }

    #[test]
    fn hours_and_days_are_added_up() {
        let dir = tempfile::tempdir().unwrap();
        let mut records = Records::create(&dir.path().join("traffic.db")).unwrap();
        let midnight = 1_767_052_800;
        assert_eq!(midnight % DAY, 0);
        let took = Took::default();
        let both = || [relay("wss://a.example", 3), relay("wss://b.example", 4)];
        for (errand, time) in [
            (Errand::Sync, midnight - 1),
            (Errand::Sync, midnight),
            (Errand::Scan, midnight + HOUR - 1),
            (Errand::Sync, midnight + HOUR),
        ] {
            records.add(errand, at(time), took, &both()).unwrap();
        }
        let mut posts = relay("wss://a.example", 0);
        posts.traffic.sent = Tally {
            count: 5,
            bytes_up: 700,
            ..Tally::default()
        };
        records
            .add(Errand::Download, at(midnight + HOUR), took, &[posts])
            .unwrap();

        let hours = records.periods(at(midnight - HOUR), Step::Hour).unwrap();
        assert_eq!(hours.len(), 2);
        let a = &hours[0];
        assert_eq!(a.relay, "wss://a.example");
        let starts: Vec<u64> = a.periods.iter().map(|p| p.start.as_secs()).collect();
        assert_eq!(starts, [midnight - HOUR, midnight, midnight + HOUR]);
        let first = &a.periods[1];
        assert_eq!((first.syncs, first.scans, first.downloads), (1, 1, 0));
        assert_eq!(first.traffic.connections, 2);
        assert_eq!(
            first.traffic.total(),
            Tally {
                count: 4,
                failed: 2,
                items: 6,
                new: 2,
                bytes_up: 600,
                bytes_down: 10_000,
                waited: Duration::from_millis(160),
            }
        );
        let last = &a.periods[2];
        assert_eq!((last.syncs, last.downloads), (1, 1));
        assert_eq!(last.traffic.sent.count, 5);
        // Posts aren't questions, but their bytes are in the total.
        assert_eq!(last.traffic.total().count, 4);
        assert_eq!(last.traffic.total().bytes_up, 1_300);
        assert_eq!(a.total.traffic.total().items, 3 + 6 + 3);
        assert_eq!(hours[1].total.syncs, 3);

        // By the day, and only from the time asked for.
        let days = records.periods(at(midnight), Step::Day).unwrap();
        assert_eq!(days[0].periods.len(), 1);
        assert_eq!(days[0].periods[0].start, at(midnight));
        assert_eq!(days[0].total.syncs, 2);
    }

    /// Posts sent without a sync show in what was sent, and aren't syncs.
    #[test]
    fn sending_is_not_a_sync() {
        let dir = tempfile::tempdir().unwrap();
        let mut records = Records::create(&dir.path().join("traffic.db")).unwrap();
        let mut sent = relay("wss://a.example", 0);
        sent.traffic.sent.count = 1;
        let took = Took::default();
        records.add(Errand::Send, at(DAY), took, &[sent]).unwrap();
        let day = &records.periods(at(0), Step::Day).unwrap()[0].total;
        assert_eq!((day.syncs, day.scans, day.downloads), (0, 0, 0));
        assert_eq!((day.traffic.connections, day.traffic.sent.count), (1, 1));
    }

    #[test]
    fn old_statistics_are_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let mut records = Records::create(&dir.path().join("traffic.db")).unwrap();
        let relays = [relay("wss://a.example", 3)];
        let start = 1_767_052_800;
        for time in [start, start + DAY, start + TRAFFIC_DAYS * DAY + 1] {
            records
                .add(Errand::Sync, at(time), Took::default(), &relays)
                .unwrap();
        }
        let all = records.periods(at(0), Step::Day).unwrap();
        assert_eq!(all[0].total.syncs, 2);
        let left: i64 = records
            .conn
            .query_row("SELECT count(*) FROM tallies", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 2);

        records.keep(true, at(start)).unwrap();
        records.clear(at(start + DAY)).unwrap();
        assert!(records.periods(at(0), Step::Day).unwrap().is_empty());
        assert_eq!(records.kept_since().unwrap(), Some(at(start + DAY)));
    }

    #[test]
    fn every_kind_of_question_has_a_name_of_its_own() {
        let names: std::collections::HashSet<_> =
            Question::ALL.iter().map(|q| q.as_str()).collect();
        assert_eq!(names.len(), Question::ALL.len());
        for question in Question::ALL {
            assert_eq!(Question::parse(question.as_str()), question);
        }
        assert_eq!(Question::parse("from a newer Kremvax"), Question::Other);
    }
}
