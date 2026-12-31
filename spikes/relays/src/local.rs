//! What Kremvax holds on this computer, read without changing it.
//!
//! This opens Kremvax's two SQLite files read-only, rather than using
//! [`kremvax_client::Kremvax`], which may write to them and needs the
//! secret key. The table layout is not promised to anyone (`events.db` is
//! `nostr-sqlite`'s), so this belongs in the same workspace.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use kremvax_client::view::utc_date;
use kremvax_client::{Config, Paths};
use kremvax_core::{GroupName, Post, classify, display_subject};
use nostr_sdk::prelude::*;
use rusqlite::{Connection, OpenFlags};
use serde_json::json;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The posts to ask relays about, and what is needed to describe them.
#[derive(Debug, Default)]
pub struct Local {
    /// The relays in Kremvax's settings, in that order.
    pub relays: Vec<RelayUrl>,
    /// The groups followed, in name order. One-word groups are left out:
    /// most of what relays have under those isn't from Kremvax.
    pub groups: Vec<GroupName>,
    /// The threads and replies in those groups or under them, oldest
    /// first, without the ones deleted by their author or muted.
    pub posts: Vec<Event>,
    /// Every post that [`Local::filter`] matches, with those left out of
    /// [`Local::posts`]. A comparison needs them all, or the relay's copies
    /// of the others would look like posts the user lacks.
    pub everything: Vec<(EventId, Timestamp)>,
    /// The user, once someone has replied to them. Kremvax's files name
    /// them only then, and this doesn't read the secret key to find out.
    pub me: Option<PublicKey>,
    names: HashMap<PublicKey, String>,
    subjects: HashMap<EventId, String>,
}

impl Local {
    /// Read Kremvax's files.
    pub fn load(paths: &Paths) -> Result<Self> {
        if !paths.events_db().exists() || !paths.state_db().exists() {
            return Err(format!(
                "no Kremvax data in {}. Run Kremvax first, or name its folder with --home.",
                paths.data_dir.display()
            )
            .into());
        }
        let relays = Config::load(&paths.config_file)?.relay_urls()?;
        let state = open(&paths.state_db())?;
        let events = open(&paths.events_db())?;

        let mut groups: Vec<GroupName> = strings(&state, "SELECT group_name FROM subscriptions")?
            .iter()
            .filter_map(|g| GroupName::parse(g).ok())
            .filter(|g| !g.is_top_level())
            .collect();
        groups.sort();
        // Sync keeps its place in the replies to the user under this name,
        // from the first reply on.
        let me = strings(
            &state,
            "SELECT DISTINCT filter FROM sync_positions WHERE filter GLOB 'p:*'",
        )?
        .iter()
        .find_map(|f| PublicKey::from_hex(f.strip_prefix("p:")?).ok());
        let muted: HashSet<String> = strings(&state, "SELECT value FROM mutes")?
            .into_iter()
            .collect();

        let mut names = HashMap::new();
        for event in kind(&events, 0)? {
            // Oldest first, so the newest profile stays.
            if let Ok(profile) = Metadata::from_json(&event.content)
                && let Some(name) = profile.name.filter(|n| !n.trim().is_empty())
            {
                names.insert(event.pubkey, name);
            }
        }
        let deleted: HashSet<(PublicKey, EventId)> = kind(&events, 5)?
            .iter()
            .flat_map(|d| d.tags.event_ids().map(|id| (d.pubkey, id)))
            .collect();

        let all = kind(&events, 1111)?;
        let subjects = all
            .iter()
            .filter(|e| matches!(classify(e), Some(Post::Thread { .. })))
            .map(|e| (e.id, display_subject(e)))
            .collect();
        let filter = filter(&groups);
        let matching: Vec<Event> = all
            .into_iter()
            .filter(|e| !groups.is_empty() && filter.match_event(e, MatchEventOptions::new()))
            .collect();
        let everything = matching.iter().map(|e| (e.id, e.created_at)).collect();
        let posts = matching
            .into_iter()
            .filter(|e| {
                let thread = match classify(e) {
                    Some(Post::Reply { thread, .. }) => thread,
                    Some(_) => e.id,
                    None => return false,
                };
                !deleted.contains(&(e.pubkey, e.id))
                    && !muted.contains(&e.pubkey.to_hex())
                    && !muted.contains(&thread.to_hex())
            })
            .collect();
        Ok(Self {
            relays,
            groups,
            posts,
            everything,
            me,
            names,
            subjects,
        })
    }

    /// What a relay is asked to compare with: posts tagged with the groups.
    /// Kremvax tags a post with its group and every name above it, so this
    /// takes in the groups under them too.
    pub fn filter(&self) -> Filter {
        filter(&self.groups)
    }

    /// Whether the user wrote this post.
    pub fn mine(&self, event: &Event) -> bool {
        self.me == Some(event.pubkey)
    }

    /// A post in a few words: its subject, author, group and date.
    pub fn describe(&self, event: &Event) -> String {
        let subject = match classify(event) {
            Some(Post::Reply { thread, .. }) => match self.subjects.get(&thread) {
                Some(subject) => format!("Re: {subject}"),
                None => "a reply".to_string(),
            },
            _ => display_subject(event),
        };
        let author = match self.names.get(&event.pubkey) {
            Some(name) => name.clone(),
            None => event.pubkey.to_bech32().map_or_else(
                |_| "someone".to_string(),
                |npub| format!("{}…", &npub[..12]),
            ),
        };
        let group = event
            .tags
            .iter()
            .filter(|t| t.kind() == "t")
            .filter_map(|t| t.content())
            .max_by_key(|g| g.matches('.').count())
            .unwrap_or("");
        let date = utc_date(event.created_at);
        clean(&format!("{subject} · {author}, {group}, {date}"))
    }
}

fn filter(groups: &[GroupName]) -> Filter {
    Filter::new()
        .kind(Kind::Comment)
        .hashtags(groups.iter().map(|g| g.as_str().to_string()))
}

fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    // Kremvax may be writing.
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(conn)
}

fn strings(conn: &Connection, sql: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The stored events of one kind, oldest first.
fn kind(conn: &Connection, kind: u16) -> Result<Vec<Event>> {
    let mut stmt = conn.prepare(
        "SELECT lower(hex(id)), lower(hex(pubkey)), created_at, content, json(tags), lower(hex(sig))
         FROM events WHERE kind = ?1 ORDER BY created_at, id",
    )?;
    let rows = stmt.query_map([kind], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, pubkey, created_at, content, tags, sig) = row?;
        let tags: serde_json::Value = serde_json::from_str(&tags)?;
        let event = json!({
            "id": id, "pubkey": pubkey, "created_at": created_at, "kind": kind,
            "content": content, "tags": tags, "sig": sig,
        });
        out.push(Event::from_json(event.to_string())?);
    }
    Ok(out)
}

/// Other people's text on one line, without what could move the cursor or
/// reorder what the terminal shows. As in `kremvax-cli`.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| {
            !(c.is_control()
                || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        })
        .collect()
}
