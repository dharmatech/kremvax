//! Kremvax's own state, in a SQLite file separate from the event store
//! (see `docs/spike-protocol.md`, "Storage decision").
//!
//! - `subscriptions`: groups the user follows.
//! - `read_marks`: posts the user has read.
//! - `outbox`: signed posts not yet accepted by any relay.
//! - `missed`: posts some relay accepted and another configured one hasn't
//!   yet, one row for each such relay.
//! - `sync_positions`: per relay and filter, the newest `created_at` seen.
//! - `reached`: per relay and filter, how far back the relay has been asked.
//! - `relay_threads`: threads whose whole history has been asked of a
//!   relay, so later syncs can ask only for what is new.
//! - `asked`: when each relay was asked about what, for the short check
//!   ([`crate::asked`]).
//! - `mutes`: authors and threads the user muted (schema version 2).
//! - `trusts`: people the user trusts (schema version 3).
//! - `distrusts`: people the user chose not to trust (schema version 4).
//!   Private: never published.
//! - `meta`: single values, by name (schema version 5). `own_events` is
//!   `unfetched` from when a key is imported until a sync has fetched the
//!   user's profile and trust list from their relays. `likes_since` is when
//!   this home was first opened by a Kremvax that tells the user about
//!   likes of their posts: older ones aren't news.
//!
//! Read marks are also kept for likes of the user's posts, once the user
//! has been told of them.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use kremvax_core::GroupName;
use nostr_sdk::prelude::*;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::asked::{CHECK, LIST, PROFILE, Times, What};
use crate::error::{Error, Result};
use crate::mute::Mute;

const SCHEMA_VERSION: i64 = 5;

const SCHEMA: &str = "
CREATE TABLE subscriptions (
    group_name TEXT PRIMARY KEY,
    subscribed_at INTEGER NOT NULL
);
CREATE TABLE read_marks (
    event_id TEXT PRIMARY KEY,
    read_at INTEGER NOT NULL
);
CREATE TABLE outbox (
    event_id TEXT PRIMARY KEY,
    event_json TEXT NOT NULL,
    queued_at INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT
);
CREATE TABLE sync_positions (
    relay TEXT NOT NULL,
    filter TEXT NOT NULL,
    newest INTEGER NOT NULL,
    PRIMARY KEY (relay, filter)
);
CREATE TABLE relay_threads (
    relay TEXT NOT NULL,
    thread_id TEXT NOT NULL,
    PRIMARY KEY (relay, thread_id)
);
";

/// What takes a database from each version to the next: `MIGRATIONS[0]`
/// from version 1 to 2, and so on. A new database gets `SCHEMA` and then
/// every migration.
const MIGRATIONS: [&str; 4] = [
    "
CREATE TABLE mutes (
    kind TEXT NOT NULL,
    value TEXT NOT NULL,
    muted_at INTEGER NOT NULL,
    PRIMARY KEY (kind, value)
);
",
    "
CREATE TABLE trusts (
    pubkey TEXT PRIMARY KEY,
    trusted_at INTEGER NOT NULL
);
",
    "
CREATE TABLE distrusts (
    pubkey TEXT PRIMARY KEY,
    distrusted_at INTEGER NOT NULL
);
",
    "
CREATE TABLE meta (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
",
];

/// Added when missing, without a new schema version, so an older Kremvax
/// can still open the database: it leaves this table alone. `noted_at` is
/// when another relay accepted the post, and `tried_at` when this relay
/// last failed to.
const MISSED: &str = "
CREATE TABLE IF NOT EXISTS missed (
    relay TEXT NOT NULL,
    event_id TEXT NOT NULL,
    noted_at INTEGER NOT NULL,
    tried_at INTEGER,
    last_error TEXT,
    PRIMARY KEY (relay, event_id)
)";

/// Added when missing, as `missed` is. Everything from `oldest` up to the
/// sync position of the same relay and filter has been asked for; 0 is as
/// far back as the relay goes. A position without a row here is that of an
/// older Kremvax, which looked back a number of days.
const REACHED: &str = "
CREATE TABLE IF NOT EXISTS reached (
    relay TEXT NOT NULL,
    filter TEXT NOT NULL,
    oldest INTEGER NOT NULL,
    PRIMARY KEY (relay, filter)
)";

/// Added when missing, as `missed` is: an older Kremvax leaves it alone, and
/// asks about everything at every sync. What `at` and `tried` mean is in
/// [`Times`].
const ASKED: &str = "
CREATE TABLE IF NOT EXISTS asked (
    relay TEXT NOT NULL,
    what TEXT NOT NULL,
    at INTEGER,
    tried INTEGER,
    PRIMARY KEY (relay, what)
)";

/// The `meta` entry set while the user's own profile and trust list are
/// still to be fetched.
const OWN_EVENTS: &str = "own_events";

/// The `meta` entry saying since when likes of the user's posts are news.
/// It is added when missing, without a new schema version, so an older
/// Kremvax can still open the database.
const LIKES_SINCE: &str = "likes_since";

/// What [`State::reached`] says of a relay that has nothing older.
pub const FROM_THE_START: Timestamp = Timestamp::zero();

/// Remembers a sync position, unless a newer one is stored.
const ADVANCE: &str = "
INSERT INTO sync_positions (relay, filter, newest) VALUES (?1, ?2, ?3)
ON CONFLICT (relay, filter) DO UPDATE SET newest = max(newest, excluded.newest)";

/// Remembers that a relay was asked about something, now (`?3`).
const TRIED: &str = "
INSERT INTO asked (relay, what, tried) VALUES (?1, ?2, ?3)
ON CONFLICT (relay, what) DO UPDATE SET tried = excluded.tried";

/// Remembers the time of a full answer, unless a newer one is stored. But one
/// that is later than now (`?4`) comes from a clock that was fast, and is
/// replaced: it counts as never, so everything would be due at every sync
/// until that time has come.
const ANSWERED: &str = "
INSERT INTO asked (relay, what, at) VALUES (?1, ?2, ?3)
ON CONFLICT (relay, what) DO UPDATE SET at =
    CASE WHEN at > ?4 THEN excluded.at ELSE max(ifnull(at, 0), excluded.at) END";

/// A signed post waiting to be accepted by a relay.
#[derive(Debug, Clone)]
pub struct OutboxEntry {
    pub event: Event,
    pub queued_at: Timestamp,
    /// Syncs that tried to send it.
    pub attempts: u32,
    /// Why the last attempt failed.
    pub last_error: Option<String>,
}

/// A post some relay accepted and `relay` hasn't yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissedPost {
    pub relay: RelayUrl,
    pub id: EventId,
    /// When this relay last failed to take it: not at all if it could not
    /// be reached since.
    pub tried_at: Option<Timestamp>,
    /// Why it didn't.
    pub last_error: Option<String>,
}

/// One remembered sync position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPosition {
    pub relay: String,
    /// Which filter, such as `threads #comp.lang.lisp`.
    pub filter: String,
    /// The newest `created_at` seen from that relay for that filter.
    pub newest: Timestamp,
}

/// The state database.
#[derive(Debug)]
pub struct State {
    conn: Mutex<Connection>,
}

impl State {
    pub fn open(path: &Path) -> Result<Self> {
        Self::setup(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::setup(Connection::open_in_memory()?)
    }

    fn setup(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(Error::Store(format!(
                "the state database was written by a newer Kremvax (schema {version})"
            )));
        }
        if version < SCHEMA_VERSION {
            let tx = conn.transaction()?;
            if version == 0 {
                tx.execute_batch(SCHEMA)?;
            }
            for migration in &MIGRATIONS[(version.max(1) - 1) as usize..] {
                tx.execute_batch(migration)?;
            }
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
        conn.execute_batch(MISSED)?;
        conn.execute_batch(REACHED)?;
        conn.execute_batch(ASKED)?;
        let state = Self {
            conn: Mutex::new(conn),
        };
        if state.meta(LIKES_SINCE)?.is_none() {
            state.conn().execute(
                "INSERT OR IGNORE INTO meta (name, value) VALUES (?1, ?2)",
                params![LIKES_SINCE, now().to_string()],
            )?;
        }
        Ok(state)
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock leaves SQLite consistent, so keep going.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // --- Subscriptions -----------------------------------------------------

    /// Returns false if already subscribed.
    pub fn subscribe(&self, group: &GroupName) -> Result<bool> {
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO subscriptions (group_name, subscribed_at) VALUES (?1, ?2)",
            params![group.as_str(), now()],
        )?;
        Ok(n > 0)
    }

    /// Returns false if not subscribed.
    pub fn unsubscribe(&self, group: &GroupName) -> Result<bool> {
        let n = self.conn().execute(
            "DELETE FROM subscriptions WHERE group_name = ?1",
            params![group.as_str()],
        )?;
        Ok(n > 0)
    }

    /// Subscribed groups, in name order.
    pub fn subscriptions(&self) -> Result<Vec<GroupName>> {
        let groups = self.subscribed()?;
        Ok(groups.into_iter().map(|(group, _)| group).collect())
    }

    /// Subscribed groups, in name order, each with when the user subscribed.
    pub fn subscribed(&self) -> Result<Vec<(GroupName, Timestamp)>> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT group_name, subscribed_at FROM subscriptions ORDER BY group_name")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        // Names were validated when stored; skip any that no longer parse.
        Ok(rows
            .iter()
            .filter_map(|(name, at)| Some((GroupName::parse(name).ok()?, time(*at))))
            .collect())
    }

    // --- Read marks --------------------------------------------------------

    /// Returns how many of `ids` weren't marked before.
    pub fn mark_read(&self, ids: &[EventId]) -> Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut marked = 0;
        {
            let mut stmt =
                tx.prepare("INSERT OR IGNORE INTO read_marks (event_id, read_at) VALUES (?1, ?2)")?;
            let at = now();
            for id in ids {
                marked += stmt.execute(params![id.to_hex(), at])?;
            }
        }
        tx.commit()?;
        Ok(marked)
    }

    /// Which of `ids` have been read.
    pub fn read_among(&self, ids: &[EventId]) -> Result<HashSet<EventId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT 1 FROM read_marks WHERE event_id = ?1")?;
        let mut out = HashSet::new();
        for id in ids {
            if stmt.exists(params![id.to_hex()])? {
                out.insert(*id);
            }
        }
        Ok(out)
    }

    // --- Outbox ------------------------------------------------------------

    pub fn queue(&self, event: &Event) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO outbox (event_id, event_json, queued_at) VALUES (?1, ?2, ?3)",
            params![event.id.to_hex(), event.as_json(), now()],
        )?;
        Ok(())
    }

    /// Waiting posts, oldest first.
    pub fn outbox(&self) -> Result<Vec<OutboxEntry>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT event_json, queued_at, attempts, last_error FROM outbox ORDER BY queued_at, event_id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(json, queued_at, attempts, last_error)| {
                let event = Event::from_json(&json).map_err(|e| Error::Nostr(e.to_string()))?;
                Ok(OutboxEntry {
                    event,
                    queued_at: Timestamp::from(queued_at.max(0) as u64),
                    attempts: attempts.max(0) as u32,
                    last_error,
                })
            })
            .collect()
    }

    pub fn outbox_ids(&self) -> Result<HashSet<EventId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT event_id FROM outbox")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids
            .iter()
            .filter_map(|h| EventId::from_hex(h).ok())
            .collect())
    }

    /// A relay accepted the post: take it out of the outbox, and note the
    /// relays in `missed` that didn't, each with the reason if it was
    /// asked.
    pub fn sent(&self, id: &EventId, missed: &[(RelayUrl, Option<String>)]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let (id, now) = (id.to_hex(), now());
        for (relay, error) in missed {
            tx.execute(
                "INSERT OR IGNORE INTO missed (relay, event_id, noted_at, tried_at, last_error)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![relay.as_str(), id, now, error.as_ref().map(|_| now), error],
            )?;
        }
        tx.execute("DELETE FROM outbox WHERE event_id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    /// Take a post out of the outbox without sending it, as when a newer
    /// version of a list replaces it.
    pub fn unqueue(&self, id: &EventId) -> Result<()> {
        self.conn().execute(
            "DELETE FROM outbox WHERE event_id = ?1",
            params![id.to_hex()],
        )?;
        Ok(())
    }

    /// No relay accepted the post: keep it for the next sync.
    pub fn send_failed(&self, id: &EventId, error: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE outbox SET attempts = attempts + 1, last_error = ?2 WHERE event_id = ?1",
            params![id.to_hex(), error],
        )?;
        Ok(())
    }

    // --- Posts a relay missed ----------------------------------------------

    /// What each relay missed, in the order it was sent to the others.
    pub fn missed(&self) -> Result<Vec<MissedPost>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT relay, event_id, tried_at, last_error FROM missed ORDER BY noted_at, rowid",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(relay, id, tried_at, last_error)| {
                Some(MissedPost {
                    relay: RelayUrl::parse(&relay).ok()?,
                    id: EventId::from_hex(&id).ok()?,
                    tried_at: tried_at.map(|at| Timestamp::from(at.max(0) as u64)),
                    last_error,
                })
            })
            .collect())
    }

    /// `relay` was asked again and didn't take the post.
    pub fn missed_again(&self, relay: &RelayUrl, id: &EventId, error: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE missed SET tried_at = ?3, last_error = ?4 WHERE relay = ?1 AND event_id = ?2",
            params![relay.as_str(), id.to_hex(), now(), error],
        )?;
        Ok(())
    }

    /// `relay` has the post now, or needn't have it any more.
    pub fn forget_missed(&self, relay: &RelayUrl, id: &EventId) -> Result<()> {
        self.conn().execute(
            "DELETE FROM missed WHERE relay = ?1 AND event_id = ?2",
            params![relay.as_str(), id.to_hex()],
        )?;
        Ok(())
    }

    /// Forget everything `relay` missed, as when the user removes it.
    pub fn forget_missed_by(&self, relay: &RelayUrl) -> Result<()> {
        self.conn().execute(
            "DELETE FROM missed WHERE relay = ?1",
            params![relay.as_str()],
        )?;
        Ok(())
    }

    /// Give up on what was noted before `before`.
    pub fn forget_missed_before(&self, before: Timestamp) -> Result<()> {
        self.conn().execute(
            "DELETE FROM missed WHERE noted_at < ?1",
            params![before.as_secs() as i64],
        )?;
        Ok(())
    }

    // --- Sync positions ----------------------------------------------------

    pub fn position(&self, relay: &RelayUrl, filter: &str) -> Result<Option<Timestamp>> {
        let newest: Option<i64> = self
            .conn()
            .query_row(
                "SELECT newest FROM sync_positions WHERE relay = ?1 AND filter = ?2",
                params![relay.as_str(), filter],
                |r| r.get(0),
            )
            .optional()?;
        Ok(newest.map(|n| Timestamp::from(n.max(0) as u64)))
    }

    /// Remember `newest`, unless a newer position is already stored.
    pub fn advance_position(
        &self,
        relay: &RelayUrl,
        filter: &str,
        newest: Timestamp,
    ) -> Result<()> {
        self.conn().execute(
            ADVANCE,
            params![relay.as_str(), filter, newest.as_secs() as i64],
        )?;
        Ok(())
    }

    /// [`State::advance_position`] for several filters at once.
    pub fn advance_positions(
        &self,
        relay: &RelayUrl,
        filters: &[String],
        newest: Timestamp,
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(ADVANCE)?;
            for filter in filters {
                stmt.execute(params![relay.as_str(), filter, newest.as_secs() as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn positions(&self) -> Result<Vec<SyncPosition>> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT relay, filter, newest FROM sync_positions ORDER BY relay, filter")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SyncPosition {
                    relay: r.get(0)?,
                    filter: r.get(1)?,
                    newest: Timestamp::from(r.get::<_, i64>(2)?.max(0) as u64),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// How far back `relay` has been asked for what `filter` matches, if it
    /// was ever asked by a Kremvax that notes it. [`FROM_THE_START`] is as far
    /// as it goes.
    pub fn reached(&self, relay: &RelayUrl, filter: &str) -> Result<Option<Timestamp>> {
        let oldest: Option<i64> = self
            .conn()
            .query_row(
                "SELECT oldest FROM reached WHERE relay = ?1 AND filter = ?2",
                params![relay.as_str(), filter],
                |r| r.get(0),
            )
            .optional()?;
        Ok(oldest.map(|t| Timestamp::from(t.max(0) as u64)))
    }

    /// Note that `relay` has been asked for everything `filter` matches
    /// from `oldest` on.
    pub fn set_reached(&self, relay: &RelayUrl, filter: &str, oldest: Timestamp) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO reached (relay, filter, oldest) VALUES (?1, ?2, ?3)",
            params![relay.as_str(), filter, oldest.as_secs() as i64],
        )?;
        Ok(())
    }

    /// Threads whose whole history has been asked of `relay`.
    pub fn relay_threads(&self, relay: &RelayUrl) -> Result<HashSet<EventId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT thread_id FROM relay_threads WHERE relay = ?1")?;
        let ids = stmt
            .query_map(params![relay.as_str()], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids
            .iter()
            .filter_map(|h| EventId::from_hex(h).ok())
            .collect())
    }

    // --- When a relay was asked about what ----------------------------------

    /// When `relay` was asked about `what`.
    pub fn asked(&self, relay: &RelayUrl, what: &What) -> Result<Times> {
        Ok(self.asked_each(relay, std::slice::from_ref(what))?[0])
    }

    /// [`State::asked`] for each of `whats`, in the same order.
    pub fn asked_each(&self, relay: &RelayUrl, whats: &[What]) -> Result<Vec<Times>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT at, tried FROM asked WHERE relay = ?1 AND what = ?2")?;
        whats
            .iter()
            .map(|what| {
                let times = stmt.query_row(params![relay.as_str(), what.key()], |r| {
                    Ok(Times {
                        at: r.get::<_, Option<i64>>(0)?.map(time),
                        tried: r.get::<_, Option<i64>>(1)?.map(time),
                    })
                });
                Ok(times.optional()?.unwrap_or_default())
            })
            .collect()
    }

    /// When any of `relays` was last asked the questions of a short check, by
    /// whichever program.
    pub fn last_checked(&self, relays: &[RelayUrl]) -> Result<Option<Timestamp>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT max(tried) FROM asked WHERE relay = ?1 AND substr(what, 1, length(?2)) = ?2",
        )?;
        let mut last = None;
        for relay in relays {
            let tried: Option<i64> =
                stmt.query_row(params![relay.as_str(), CHECK], |r| r.get(0))?;
            last = last.max(tried.map(time));
        }
        Ok(last)
    }

    /// `relay` is about to be asked about `whats`. Written before asking, so
    /// that another program can leave alone what this one is doing.
    pub fn tried(&self, relay: &RelayUrl, whats: &[What], now: Timestamp) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(TRIED)?;
            for what in whats {
                stmt.execute(params![relay.as_str(), what.key(), now.as_secs() as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// `relay` is to be asked about `whats`, if it never was. So whatever keeps
    /// it from being asked now, it is known later
    /// ([`State::profiles_unanswered`]).
    pub fn to_ask(&self, relay: &RelayUrl, whats: &[What]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("INSERT OR IGNORE INTO asked (relay, what) VALUES (?1, ?2)")?;
            for what in whats {
                stmt.execute(params![relay.as_str(), what.key()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// `relay` answered about `whats` in full. `at` is the time to note
    /// ([`Times::at`]), and never moves back.
    pub fn answered(
        &self,
        relay: &RelayUrl,
        whats: &[What],
        at: Timestamp,
        now: Timestamp,
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let (at, now) = (at.as_secs() as i64, now.as_secs() as i64);
            let mut stmt = tx.prepare(ANSWERED)?;
            for what in whats {
                stmt.execute(params![relay.as_str(), what.key(), at, now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Ask `relay` about `whats` in full again, as soon as may be: a flood
    /// cut a check short. What it was never asked about is due already.
    pub fn ask_again(&self, relay: &RelayUrl, whats: &[What]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "UPDATE asked SET at = 0 WHERE relay = ?1 AND what = ?2 AND at IS NOT NULL",
            )?;
            for what in whats {
                stmt.execute(params![relay.as_str(), what.key()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The people whose profile `relay` was, or is, to be asked for, and never
    /// answered about in full, each with when it was asked last.
    pub fn profiles_unanswered(&self, relay: &RelayUrl) -> Result<Vec<(PublicKey, Times)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT what, tried FROM asked
             WHERE relay = ?1 AND at IS NULL AND substr(what, 1, length(?2)) = ?2
             ORDER BY what",
        )?;
        let rows = stmt
            .query_map(params![relay.as_str(), PROFILE], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .iter()
            .filter_map(|(what, tried)| {
                let times = Times {
                    at: None,
                    tried: tried.map(time),
                };
                Some((PublicKey::from_hex(&what[PROFILE.len()..]).ok()?, times))
            })
            .collect())
    }

    /// Forget that any relay was asked for the trust lists of people who
    /// aren't among `counting`: no check asks for changes to those, so if
    /// one counts again, it is asked for in full.
    pub fn forget_lists_but(&self, counting: &HashSet<PublicKey>) -> Result<()> {
        let mut conn = self.conn();
        // It reads before it writes, so it has to say from the start that it
        // will write: SQLite doesn't wait for another program otherwise.
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut stmt = tx.prepare(
                "SELECT DISTINCT what FROM asked WHERE substr(what, 1, length(?1)) = ?1",
            )?;
            let known = stmt
                .query_map([LIST], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut forget = tx.prepare("DELETE FROM asked WHERE what = ?1")?;
            for what in known {
                let who = PublicKey::from_hex(&what[LIST.len()..]).ok();
                if !who.is_some_and(|pk| counting.contains(&pk)) {
                    forget.execute([what])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    // --- Mutes -------------------------------------------------------------

    /// Returns false if already muted.
    pub fn mute(&self, mute: &Mute) -> Result<bool> {
        let (kind, value) = mute.key();
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO mutes (kind, value, muted_at) VALUES (?1, ?2, ?3)",
            params![kind, value, now()],
        )?;
        Ok(n > 0)
    }

    /// Returns false if not muted.
    pub fn unmute(&self, mute: &Mute) -> Result<bool> {
        let (kind, value) = mute.key();
        let n = self.conn().execute(
            "DELETE FROM mutes WHERE kind = ?1 AND value = ?2",
            params![kind, value],
        )?;
        Ok(n > 0)
    }

    /// Every mute with when it was made, most recent first. Kinds this
    /// version doesn't know are left out.
    pub fn mutes(&self) -> Result<Vec<(Mute, Timestamp)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT kind, value, muted_at FROM mutes ORDER BY muted_at DESC, kind, value",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .iter()
            .filter_map(|(kind, value, at)| {
                Mute::from_key(kind, value).map(|m| (m, Timestamp::from((*at).max(0) as u64)))
            })
            .collect())
    }

    // --- Trust -------------------------------------------------------------

    /// Returns false if already trusted.
    pub fn trust(&self, pubkey: &PublicKey) -> Result<bool> {
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO trusts (pubkey, trusted_at) VALUES (?1, ?2)",
            params![pubkey.to_hex(), now()],
        )?;
        Ok(n > 0)
    }

    /// Returns false if not trusted.
    pub fn untrust(&self, pubkey: &PublicKey) -> Result<bool> {
        let n = self.conn().execute(
            "DELETE FROM trusts WHERE pubkey = ?1",
            params![pubkey.to_hex()],
        )?;
        Ok(n > 0)
    }

    /// Trust each of `people` not trusted yet, as of `at`, in the order
    /// given. For a trust list fetched from relays, whose dates are lost.
    pub fn trust_all(&self, people: &[PublicKey], at: Timestamp) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("INSERT OR IGNORE INTO trusts (pubkey, trusted_at) VALUES (?1, ?2)")?;
            for pk in people {
                stmt.execute(params![pk.to_hex(), at.as_secs() as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Everyone trusted, with when, in the order they were trusted.
    pub fn trusts(&self) -> Result<Vec<(PublicKey, Timestamp)>> {
        self.people("SELECT pubkey, trusted_at FROM trusts ORDER BY trusted_at, rowid")
    }

    // --- Don't trust -------------------------------------------------------

    /// Returns false if already not trusted.
    pub fn distrust(&self, pubkey: &PublicKey) -> Result<bool> {
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO distrusts (pubkey, distrusted_at) VALUES (?1, ?2)",
            params![pubkey.to_hex(), now()],
        )?;
        Ok(n > 0)
    }

    /// Returns false if they were not marked as not trusted.
    pub fn undistrust(&self, pubkey: &PublicKey) -> Result<bool> {
        let n = self.conn().execute(
            "DELETE FROM distrusts WHERE pubkey = ?1",
            params![pubkey.to_hex()],
        )?;
        Ok(n > 0)
    }

    /// Everyone not trusted, with when, in the order they were marked.
    pub fn distrusts(&self) -> Result<Vec<(PublicKey, Timestamp)>> {
        self.people("SELECT pubkey, distrusted_at FROM distrusts ORDER BY distrusted_at, pubkey")
    }

    // --- The user's own events ----------------------------------------------

    /// Mark the user's own profile and trust list as still to be fetched
    /// from relays (`true`), or as fetched (`false`).
    pub fn set_own_events_unfetched(&self, unfetched: bool) -> Result<()> {
        let conn = self.conn();
        if unfetched {
            conn.execute(
                "INSERT OR REPLACE INTO meta (name, value) VALUES (?1, 'unfetched')",
                params![OWN_EVENTS],
            )?;
        } else {
            conn.execute("DELETE FROM meta WHERE name = ?1", params![OWN_EVENTS])?;
        }
        Ok(())
    }

    /// Whether the user's own profile and trust list are still to be
    /// fetched from relays.
    pub fn own_events_unfetched(&self) -> Result<bool> {
        Ok(self.meta(OWN_EVENTS)?.as_deref() == Some("unfetched"))
    }

    /// Since when likes of the user's posts are news: when this home was
    /// first opened by a Kremvax that tells of them.
    pub fn likes_since(&self) -> Result<Timestamp> {
        let since = self.meta(LIKES_SINCE)?.and_then(|v| v.parse().ok());
        Ok(since.map_or_else(Timestamp::now, |secs: u64| Timestamp::from(secs)))
    }

    /// The value of a `meta` entry, if it is set.
    fn meta(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT value FROM meta WHERE name = ?1",
                params![name],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Rows of a hex key and a time, as people and timestamps. Keys that
    /// no longer parse are left out.
    fn people(&self, query: &str) -> Result<Vec<(PublicKey, Timestamp)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(query)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .iter()
            .filter_map(|(hex, at)| {
                PublicKey::from_hex(hex)
                    .ok()
                    .map(|pk| (pk, Timestamp::from((*at).max(0) as u64)))
            })
            .collect())
    }

    pub fn add_relay_threads(&self, relay: &RelayUrl, ids: &[EventId]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO relay_threads (relay, thread_id) VALUES (?1, ?2)",
            )?;
            for id in ids {
                stmt.execute(params![relay.as_str(), id.to_hex()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn now() -> i64 {
    Timestamp::now().as_secs() as i64
}

fn time(secs: i64) -> Timestamp {
    Timestamp::from(secs.max(0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use crate::asked::CheckQuestion;

    fn event(keys: &Keys, text: &str) -> Event {
        EventBuilder::new(Kind::TextNote, text)
            .finalize(keys)
            .unwrap()
    }

    #[test]
    fn subscriptions() {
        let s = State::open_in_memory().unwrap();
        let lisp = GroupName::parse("comp.lang.lisp").unwrap();
        let rec = GroupName::parse("rec.music").unwrap();
        assert!(s.subscribe(&rec).unwrap());
        assert!(s.subscribe(&lisp).unwrap());
        assert!(!s.subscribe(&lisp).unwrap());
        assert_eq!(s.subscriptions().unwrap(), vec![lisp.clone(), rec.clone()]);
        assert!(s.unsubscribe(&rec).unwrap());
        assert!(!s.unsubscribe(&rec).unwrap());
        assert_eq!(s.subscriptions().unwrap(), vec![lisp]);
    }

    #[test]
    fn read_marks() {
        let s = State::open_in_memory().unwrap();
        let k = Keys::generate();
        let (a, b) = (event(&k, "a"), event(&k, "b"));
        assert_eq!(s.mark_read(&[a.id]).unwrap(), 1);
        assert_eq!(s.mark_read(&[a.id]).unwrap(), 0, "already read");
        let read = s.read_among(&[a.id, b.id]).unwrap();
        assert!(read.contains(&a.id));
        assert!(!read.contains(&b.id));
    }

    #[test]
    fn outbox_keeps_failed_posts_until_sent() {
        let s = State::open_in_memory().unwrap();
        let k = Keys::generate();
        let e = event(&k, "hello");
        s.queue(&e).unwrap();
        s.queue(&e).unwrap();
        s.send_failed(&e.id, "relay said no").unwrap();
        let out = s.outbox().unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].event, e);
        assert_eq!(out[0].attempts, 1);
        assert_eq!(out[0].last_error.as_deref(), Some("relay said no"));
        assert!(s.outbox_ids().unwrap().contains(&e.id));
        s.sent(&e.id, &[]).unwrap();
        assert!(s.outbox().unwrap().is_empty());
        assert!(s.missed().unwrap().is_empty());
    }

    #[test]
    fn missed_posts_are_kept_per_relay() {
        let s = State::open_in_memory().unwrap();
        let a = RelayUrl::parse("wss://a.example").unwrap();
        let b = RelayUrl::parse("wss://b.example").unwrap();
        let k = Keys::generate();
        let (one, two) = (event(&k, "one"), event(&k, "two"));
        for e in [&one, &two] {
            s.queue(e).unwrap();
        }
        s.sent(&one.id, &[(a.clone(), None), (b.clone(), None)])
            .unwrap();
        s.sent(&two.id, &[(a.clone(), Some("blocked".into()))])
            .unwrap();
        assert!(s.outbox().unwrap().is_empty());

        let what = || -> Vec<(RelayUrl, EventId)> {
            let missed = s.missed().unwrap();
            missed.into_iter().map(|m| (m.relay, m.id)).collect()
        };
        assert_eq!(
            what(),
            [
                (a.clone(), one.id),
                (b.clone(), one.id),
                (a.clone(), two.id)
            ]
        );
        let missed = s.missed().unwrap();
        assert_eq!((missed[0].tried_at, &missed[0].last_error), (None, &None));
        assert!(missed[2].tried_at.is_some());
        assert_eq!(missed[2].last_error.as_deref(), Some("blocked"));

        s.missed_again(&b, &one.id, "no answer").unwrap();
        let missed = s.missed().unwrap();
        assert!(missed[0].tried_at.is_none(), "relay a wasn't asked");
        assert!(missed[1].tried_at.is_some());
        assert_eq!(missed[1].last_error.as_deref(), Some("no answer"));

        s.forget_missed(&a, &one.id).unwrap();
        assert_eq!(what(), [(b.clone(), one.id), (a.clone(), two.id)]);
        s.forget_missed_by(&a).unwrap();
        assert_eq!(what(), [(b, one.id)]);
        s.forget_missed_before(Timestamp::from(Timestamp::now().as_secs() - 60))
            .unwrap();
        assert_eq!(what().len(), 1, "noted since");
        s.forget_missed_before(Timestamp::from(Timestamp::now().as_secs() + 60))
            .unwrap();
        assert!(what().is_empty());
    }

    /// The table came without a new schema version, so that an older
    /// Kremvax still opens the database.
    #[test]
    fn a_database_without_the_missed_table_gets_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        State::open(&path)
            .unwrap()
            .conn()
            .execute_batch("DROP TABLE missed")
            .unwrap();
        assert!(State::open(&path).unwrap().missed().unwrap().is_empty());
    }

    /// Nor did this one.
    #[test]
    fn a_database_without_the_reached_table_gets_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let r = RelayUrl::parse("wss://relay.example").unwrap();
        let f = "threads #comp.lang.lisp";
        let s = State::open(&path).unwrap();
        s.advance_position(&r, f, Timestamp::from(100)).unwrap();
        s.conn().execute_batch("DROP TABLE reached").unwrap();
        drop(s);
        let s = State::open(&path).unwrap();
        assert_eq!(s.position(&r, f).unwrap(), Some(Timestamp::from(100)));
        assert_eq!(s.reached(&r, f).unwrap(), None);
        let version: i64 = s
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, 5, "what alpha.26 and before can open");
    }

    /// Nor did `asked`. An older Kremvax syncs on without it, so the times
    /// in it stay what they were.
    #[test]
    fn a_database_without_the_asked_table_gets_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let s = State::open(&path).unwrap();
        s.conn().execute_batch("DROP TABLE asked").unwrap();
        drop(s);
        let s = State::open(&path).unwrap();
        let r = RelayUrl::parse("wss://relay.example").unwrap();
        assert_eq!(s.asked(&r, &What::You).unwrap(), Times::default());
        let version: i64 = s
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, 5, "what alpha.27 and before can open");
    }

    /// Everything a relay can be asked about.
    fn every_what() -> Vec<What> {
        let group = |name| What::Group(GroupName::parse(name).unwrap());
        let pk = Keys::generate().public_key();
        let mut all = vec![group("comp.lang"), group("you"), group("people")];
        all.extend([What::You, What::People, What::List(pk), What::Profile(pk)]);
        all.extend(CheckQuestion::ALL.map(What::Question));
        all
    }

    #[test]
    fn times_are_kept_per_relay_and_thing_asked_about() {
        let s = State::open_in_memory().unwrap();
        let a = RelayUrl::parse("wss://a.example").unwrap();
        let b = RelayUrl::parse("wss://b.example").unwrap();
        let t = |secs: u64| Timestamp::from(secs);
        let all = every_what();
        for (n, what) in (1_000..).zip(&all) {
            let what = std::slice::from_ref(what);
            s.tried(&a, what, t(n)).unwrap();
            s.answered(&a, what, t(n - 500), t(n)).unwrap();
        }
        let times = s.asked_each(&a, &all).unwrap();
        for (n, times) in (1_000..).zip(times) {
            let (at, tried) = (Some(t(n - 500)), Some(t(n)));
            assert_eq!(times, Times { at, tried });
        }
        assert_eq!(s.asked(&b, &all[0]).unwrap(), Times::default());
    }

    #[test]
    fn times_move_forward_but_not_past_now() {
        let s = State::open_in_memory().unwrap();
        let r = RelayUrl::parse("wss://relay.example").unwrap();
        let t = |secs: u64| Timestamp::from(secs);
        let at = || s.asked(&r, &What::You).unwrap().at;
        let answered = |at, now| s.answered(&r, &[What::You], t(at), t(now)).unwrap();

        s.tried(&r, &[What::You], t(90)).unwrap();
        assert_eq!(at(), None, "asked, and no answer yet");
        answered(100, 200);
        answered(50, 200);
        assert_eq!(at(), Some(t(100)), "another program was quicker");
        answered(150, 200);
        assert_eq!(at(), Some(t(150)));
        // The clock was fast, and then set right.
        answered(9_000, 9_000);
        answered(210, 220);
        assert_eq!(at(), Some(t(210)));
        // A flood. What was never answered stays as it was.
        s.ask_again(&r, &[What::You, What::People]).unwrap();
        assert_eq!(at(), Some(t(0)));
        assert_eq!(s.asked(&r, &What::People).unwrap(), Times::default());
        answered(230, 240);
        assert_eq!(at(), Some(t(230)));
    }

    /// The window and a terminal, with the same database open.
    #[test]
    fn two_programs_share_the_times() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let (one, two) = (State::open(&path).unwrap(), State::open(&path).unwrap());
        let r = RelayUrl::parse("wss://relay.example").unwrap();
        let t = |secs: u64| Timestamp::from(secs);
        one.tried(&r, &[What::People], t(100)).unwrap();
        assert_eq!(two.asked(&r, &What::People).unwrap().tried, Some(t(100)));
        std::thread::scope(|scope| {
            for (state, from) in [(&one, 1), (&two, 2)] {
                let r = &r;
                scope.spawn(move || {
                    for n in (from..400).step_by(2) {
                        let (at, now) = (Timestamp::from(n), Timestamp::from(1_000));
                        state.answered(r, &every_what(), at, now).unwrap();
                        state.answered(r, &[What::People], at, now).unwrap();
                    }
                });
            }
        });
        let times = one.asked(&r, &What::People).unwrap();
        assert_eq!((times.at, times.tried), (Some(t(399)), Some(t(100))));
    }

    #[test]
    fn what_is_known_of_people_can_be_found_and_forgotten() {
        let s = State::open_in_memory().unwrap();
        let a = RelayUrl::parse("wss://a.example").unwrap();
        let b = RelayUrl::parse("wss://b.example").unwrap();
        let [one, two, three] = [(); 3].map(|()| Keys::generate().public_key());
        let t = |secs: u64| Timestamp::from(secs);
        let (at, now) = (t(100), t(200));

        let profiles = [one, two].map(What::Profile);
        s.tried(&a, &profiles, now).unwrap();
        s.tried(&b, &[What::Profile(three)], now).unwrap();
        s.answered(&a, &profiles[..1], at, now).unwrap();
        let unanswered = s.profiles_unanswered(&a).unwrap();
        let times = Times {
            at: None,
            tried: Some(now),
        };
        assert_eq!(unanswered, [(two, times)]);
        // To be asked for, and not asked for yet.
        s.to_ask(&b, &[one, three].map(What::Profile)).unwrap();
        s.to_ask(&a, &profiles).unwrap();
        let unanswered = s.profiles_unanswered(&b).unwrap();
        assert_eq!(
            HashMap::from_iter(unanswered),
            HashMap::from([(one, Times::default()), (three, times),])
        );
        assert_eq!(s.asked(&a, &profiles[0]).unwrap().at, Some(at), "as it was");

        for relay in [&a, &b] {
            s.answered(relay, &[one, two].map(What::List), at, now)
                .unwrap();
        }
        s.forget_lists_but(&HashSet::from([two, three])).unwrap();
        for relay in [&a, &b] {
            let times = s.asked_each(relay, &[one, two].map(What::List)).unwrap();
            assert_eq!(
                times.iter().map(|t| t.at).collect::<Vec<_>>(),
                [None, Some(at)]
            );
        }
        assert_eq!(s.asked(&a, &profiles[0]).unwrap().at, Some(at), "kept");
    }

    #[test]
    fn the_last_check_is_that_of_any_relay() {
        let s = State::open_in_memory().unwrap();
        let [a, b, other] = ["a", "b", "other"]
            .map(|name| RelayUrl::parse(&format!("wss://{name}.example")).unwrap());
        let relays = [a.clone(), b.clone()];
        let t = |secs: u64| Timestamp::from(secs);
        assert_eq!(s.last_checked(&relays).unwrap(), None);
        s.tried(&a, &[What::You, What::People], t(900)).unwrap();
        assert_eq!(s.last_checked(&relays).unwrap(), None, "not a check");
        let posts = What::Question(CheckQuestion::Posts);
        let likes = What::Question(CheckQuestion::Likes);
        s.tried(&a, &[posts.clone(), likes], t(100)).unwrap();
        s.tried(&b, std::slice::from_ref(&posts), t(200)).unwrap();
        s.tried(&other, &[posts], t(300)).unwrap();
        assert_eq!(s.last_checked(&relays).unwrap(), Some(t(200)));
        assert_eq!(s.last_checked(&relays[..1]).unwrap(), Some(t(100)));
        assert_eq!(s.last_checked(&[]).unwrap(), None);
    }

    #[test]
    fn groups_come_with_when_they_were_followed() {
        let s = State::open_in_memory().unwrap();
        let before = Timestamp::now();
        let g = GroupName::parse("comp.lang.lisp").unwrap();
        s.subscribe(&g).unwrap();
        let followed = s.subscribed().unwrap();
        assert_eq!(followed[0].0, g);
        assert!(followed[0].1 >= before && followed[0].1 <= Timestamp::now());
    }

    #[test]
    fn how_far_back_is_kept_per_relay_and_filter() {
        let s = State::open_in_memory().unwrap();
        let a = RelayUrl::parse("wss://a.example").unwrap();
        let b = RelayUrl::parse("wss://b.example").unwrap();
        let f = "threads #comp.lang.lisp";
        s.set_reached(&a, f, Timestamp::from(100)).unwrap();
        assert_eq!(s.reached(&a, f).unwrap(), Some(Timestamp::from(100)));
        assert_eq!(s.reached(&b, f).unwrap(), None);
        assert_eq!(s.reached(&a, "K:#").unwrap(), None);
        s.set_reached(&a, f, FROM_THE_START).unwrap();
        assert_eq!(s.reached(&a, f).unwrap(), Some(FROM_THE_START));
    }

    #[test]
    fn positions_only_move_forward() {
        let s = State::open_in_memory().unwrap();
        let r = RelayUrl::parse("wss://relay.example").unwrap();
        let f = "threads #comp";
        assert_eq!(s.position(&r, f).unwrap(), None);
        s.advance_position(&r, f, Timestamp::from(100)).unwrap();
        s.advance_position(&r, f, Timestamp::from(50)).unwrap();
        assert_eq!(s.position(&r, f).unwrap(), Some(Timestamp::from(100)));
        s.advance_position(&r, f, Timestamp::from(150)).unwrap();
        assert_eq!(s.position(&r, f).unwrap(), Some(Timestamp::from(150)));
        assert_eq!(s.positions().unwrap().len(), 1);
    }

    #[test]
    fn relay_threads_are_per_relay() {
        let s = State::open_in_memory().unwrap();
        let a = RelayUrl::parse("wss://a.example").unwrap();
        let b = RelayUrl::parse("wss://b.example").unwrap();
        let e = event(&Keys::generate(), "t");
        s.add_relay_threads(&a, &[e.id]).unwrap();
        assert!(s.relay_threads(&a).unwrap().contains(&e.id));
        assert!(s.relay_threads(&b).unwrap().is_empty());
    }

    #[test]
    fn mutes() {
        let s = State::open_in_memory().unwrap();
        let k = Keys::generate();
        let author = Mute::Author(k.public_key());
        let thread = Mute::Thread(event(&k, "t").id);
        assert!(s.mute(&author).unwrap());
        assert!(!s.mute(&author).unwrap());
        assert!(s.mute(&thread).unwrap());
        let all: Vec<Mute> = s.mutes().unwrap().into_iter().map(|(m, _)| m).collect();
        assert_eq!(all.len(), 2);
        assert!(all.contains(&author) && all.contains(&thread));
        assert!(s.unmute(&author).unwrap());
        assert!(!s.unmute(&author).unwrap());
        assert_eq!(s.mutes().unwrap()[0].0, thread);
    }

    #[test]
    fn trusts() {
        let s = State::open_in_memory().unwrap();
        let (a, b) = (Keys::generate().public_key(), Keys::generate().public_key());
        assert!(s.trust(&a).unwrap());
        assert!(!s.trust(&a).unwrap());
        assert!(s.trust(&b).unwrap());
        let all: Vec<PublicKey> = s.trusts().unwrap().into_iter().map(|(pk, _)| pk).collect();
        assert_eq!(all.len(), 2);
        assert!(all.contains(&a) && all.contains(&b));
        assert!(s.untrust(&a).unwrap());
        assert!(!s.untrust(&a).unwrap());
        assert_eq!(s.trusts().unwrap()[0].0, b);
    }

    #[test]
    fn distrusts() {
        let s = State::open_in_memory().unwrap();
        let (a, b) = (Keys::generate().public_key(), Keys::generate().public_key());
        assert!(s.distrust(&a).unwrap());
        assert!(!s.distrust(&a).unwrap());
        assert!(s.distrust(&b).unwrap());
        assert_eq!(s.distrusts().unwrap().len(), 2);
        assert!(s.undistrust(&a).unwrap());
        assert!(!s.undistrust(&a).unwrap());
        assert_eq!(s.distrusts().unwrap()[0].0, b);
        // Kept apart from trust.
        assert!(s.trusts().unwrap().is_empty());
    }

    #[test]
    fn own_events_are_fetched_unless_marked() {
        let s = State::open_in_memory().unwrap();
        assert!(!s.own_events_unfetched().unwrap());
        s.set_own_events_unfetched(true).unwrap();
        s.set_own_events_unfetched(true).unwrap();
        assert!(s.own_events_unfetched().unwrap());
        s.set_own_events_unfetched(false).unwrap();
        assert!(!s.own_events_unfetched().unwrap());
    }

    #[test]
    fn likes_are_news_from_the_first_time_a_home_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let before = Timestamp::now();
        let since = State::open(&path).unwrap().likes_since().unwrap();
        assert!(since >= before && since <= Timestamp::now());

        // It stays what it was.
        let set = |value: &str| {
            let conn = Connection::open(&path).unwrap();
            conn.execute("UPDATE meta SET value = ?1", params![value])
                .unwrap();
        };
        set("1000");
        let s = State::open(&path).unwrap();
        assert_eq!(s.likes_since().unwrap(), Timestamp::from(1_000));
        drop(s);

        // A home from before this has no such entry, and the same schema.
        let conn = Connection::open(&path).unwrap();
        conn.execute("DELETE FROM meta", []).unwrap();
        drop(conn);
        assert!(State::open(&path).unwrap().likes_since().unwrap() >= before);
    }

    #[test]
    fn positions_can_move_together() {
        let s = State::open_in_memory().unwrap();
        let r = RelayUrl::parse("wss://relay.example").unwrap();
        s.advance_position(&r, "b", Timestamp::from(200)).unwrap();
        let filters = ["a".to_string(), "b".to_string()];
        s.advance_positions(&r, &filters, Timestamp::from(100))
            .unwrap();
        assert_eq!(s.position(&r, "a").unwrap(), Some(Timestamp::from(100)));
        assert_eq!(s.position(&r, "b").unwrap(), Some(Timestamp::from(200)));
    }

    #[test]
    fn trust_all_keeps_the_order_given() {
        let s = State::open_in_memory().unwrap();
        let people: Vec<PublicKey> = (0..20).map(|_| Keys::generate().public_key()).collect();
        assert!(s.trust(&people[3]).unwrap());
        s.trust_all(&people, Timestamp::from(1_000)).unwrap();
        let trusts = s.trusts().unwrap();
        assert_eq!(trusts.len(), 20);
        // Someone already trusted keeps their own date, later than 1000,
        // so they come last.
        let order: Vec<PublicKey> = trusts.iter().map(|(pk, _)| *pk).collect();
        let mut expected: Vec<PublicKey> = people.clone();
        expected.remove(3);
        expected.push(people[3]);
        assert_eq!(order, expected);
        assert_eq!(trusts[0].1, Timestamp::from(1_000));
    }

    #[test]
    fn a_version_4_database_is_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let k = Keys::generate();
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            for migration in &MIGRATIONS[..3] {
                conn.execute_batch(migration).unwrap();
            }
            conn.pragma_update(None, "user_version", 4).unwrap();
            conn.execute(
                "INSERT INTO distrusts (pubkey, distrusted_at) VALUES (?1, 1)",
                params![k.public_key().to_hex()],
            )
            .unwrap();
        }
        let s = State::open(&path).unwrap();
        assert_eq!(s.distrusts().unwrap()[0].0, k.public_key());
        // A key made before imports existed has nothing to fetch.
        assert!(!s.own_events_unfetched().unwrap());
        let version: i64 = s
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn a_version_3_database_is_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let k = Keys::generate();
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.execute_batch(MIGRATIONS[1]).unwrap();
            conn.pragma_update(None, "user_version", 3).unwrap();
            conn.execute(
                "INSERT INTO trusts (pubkey, trusted_at) VALUES (?1, 1)",
                params![k.public_key().to_hex()],
            )
            .unwrap();
        }
        let s = State::open(&path).unwrap();
        assert_eq!(s.trusts().unwrap()[0].0, k.public_key());
        assert!(s.distrust(&Keys::generate().public_key()).unwrap());
        let version: i64 = s
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn unqueue_drops_a_post_unsent() {
        let s = State::open_in_memory().unwrap();
        let e = event(&Keys::generate(), "old list");
        s.queue(&e).unwrap();
        s.unqueue(&e.id).unwrap();
        assert!(s.outbox().unwrap().is_empty());
    }

    #[test]
    fn a_version_2_database_is_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let k = Keys::generate();
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 2).unwrap();
            conn.execute(
                "INSERT INTO mutes (kind, value, muted_at) VALUES ('author', ?1, 1)",
                params![k.public_key().to_hex()],
            )
            .unwrap();
        }
        let s = State::open(&path).unwrap();
        assert_eq!(s.mutes().unwrap()[0].0, Mute::Author(k.public_key()));
        assert!(s.trust(&k.public_key()).unwrap());
        let version: i64 = s
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn a_version_1_database_is_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
            conn.execute(
                "INSERT INTO subscriptions (group_name, subscribed_at) VALUES ('comp', 1)",
                [],
            )
            .unwrap();
        }
        let s = State::open(&path).unwrap();
        assert_eq!(
            s.subscriptions().unwrap(),
            vec![GroupName::parse("comp").unwrap()]
        );
        let k = Keys::generate();
        assert!(s.mute(&Mute::Author(k.public_key())).unwrap());
        assert!(s.trust(&k.public_key()).unwrap());
        assert!(s.distrust(&k.public_key()).unwrap());
        let version: i64 = s
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn a_newer_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        drop(conn);
        assert!(matches!(State::open(&path), Err(Error::Store(_))));
    }

    #[test]
    fn reopening_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let g = GroupName::parse("comp").unwrap();
        State::open(&path).unwrap().subscribe(&g).unwrap();
        assert_eq!(
            State::open(&path).unwrap().subscriptions().unwrap(),
            vec![g]
        );
    }
}
