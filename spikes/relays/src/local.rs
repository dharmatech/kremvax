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
use kremvax_core::{GroupName, Post, classify, display_subject, index_group};
use nostr_sdk::prelude::*;
use rusqlite::{Connection, OpenFlags};
use serde_json::json;

use crate::ask::Question;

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
    /// Those in the same groups that their author deleted, each with the
    /// request to delete it.
    pub deleted: Vec<(Event, Event)>,
    /// All posts in those groups, with the deleted and muted ones.
    all: Vec<Event>,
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
        let mut deletions: HashMap<(PublicKey, EventId), Event> = HashMap::new();
        for request in kind(&events, 5)? {
            for id in request.tags.event_ids() {
                deletions.insert((request.pubkey, id), request.clone());
            }
        }
        let comments = kind(&events, 1111)?;
        let subjects = comments
            .iter()
            .filter(|e| matches!(classify(e), Some(Post::Thread { .. })))
            .map(|e| (e.id, display_subject(e)))
            .collect();
        let filter = filter(&groups);
        let all: Vec<Event> = comments
            .into_iter()
            .filter(|e| !groups.is_empty() && filter.match_event(e, MatchEventOptions::new()))
            .collect();
        let (mut posts, mut deleted) = (Vec::new(), Vec::new());
        for event in &all {
            let thread = match classify(event) {
                Some(Post::Reply { thread, .. }) => thread,
                Some(_) => event.id,
                None => continue,
            };
            if let Some(request) = deletions.get(&(event.pubkey, event.id)) {
                deleted.push((event.clone(), request.clone()));
            } else if !muted.contains(&event.pubkey.to_hex()) && !muted.contains(&thread.to_hex()) {
                posts.push(event.clone());
            }
        }
        Ok(Self {
            relays,
            groups,
            posts,
            deleted,
            all,
            me,
            names,
            subjects,
        })
    }

    /// Ask about every post in [`Local::posts`].
    pub fn question(&self) -> Question {
        self.ask_about(
            self.posts.iter().map(|e| e.id).collect(),
            filter(&self.groups),
        )
    }

    /// `filter` is one that a relay can compare with: by the groups in a
    /// post's tags. Kremvax tags a post with its group and every name above
    /// it, so this takes in the groups under them too.
    fn ask_about(&self, ids: Vec<EventId>, filter: Filter) -> Question {
        let everything = self
            .all
            .iter()
            .filter(|e| filter.match_event(e, MatchEventOptions::new()))
            .map(|e| (e.id, e.created_at))
            .collect();
        Question {
            ids,
            filter,
            everything,
        }
    }

    /// What could be sent on from one group, without the groups under it:
    /// the user's own posts, or `everyone`'s.
    pub fn parcel(&self, group: &GroupName, everyone: bool) -> Parcel<'_> {
        let ours = |e: &Event| index_group(e).as_ref() == Some(group) && (everyone || self.mine(e));
        let (posts, kept_back) = self
            .posts
            .iter()
            .filter(|e| ours(e))
            .partition(|e| !e.is_protected() && !e.is_expired());
        Parcel {
            posts,
            kept_back,
            deleted: self.deleted.iter().filter(|(e, _)| ours(e)).collect(),
            filter: match self.me {
                Some(me) if !everyone => filter(std::slice::from_ref(group)).author(me),
                _ => filter(std::slice::from_ref(group)),
            },
        }
    }

    /// Ask which of a parcel's posts a relay has, and whether it still has
    /// deleted ones.
    pub fn question_about(&self, parcel: &Parcel) -> Question {
        let ids = parcel.events().map(|e| e.id).collect();
        self.ask_about(ids, parcel.filter.clone())
    }

    /// Whether the user wrote this post.
    pub fn mine(&self, event: &Event) -> bool {
        self.me == Some(event.pubkey)
    }

    /// A post in a few words: its subject, author, group and date.
    pub fn describe(&self, event: &Event) -> String {
        if event.kind == Kind::EventDeletion {
            let deleted = self.deleted.iter().find(|(_, r)| r.id == event.id);
            return match deleted {
                Some((post, _)) => format!("request to delete {}", self.describe(post)),
                None => "request to delete a post".to_string(),
            };
        }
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

/// Posts to send on. See [`Local::parcel`].
#[derive(Debug)]
pub struct Parcel<'a> {
    /// Oldest first, so that a thread arrives before its replies.
    pub posts: Vec<&'a Event>,
    /// Not to be sent: only their author may (NIP-70), or they expired.
    pub kept_back: Vec<&'a Event>,
    /// Deleted posts, each with the request to delete it. A relay that
    /// still has the post is sent the request.
    pub deleted: Vec<&'a (Event, Event)>,
    filter: Filter,
}

impl Parcel<'_> {
    /// The posts to ask a relay about.
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        let deleted = self.deleted.iter().map(|(post, _)| post);
        self.posts.iter().copied().chain(deleted)
    }

    /// What to send to a relay that lacks `lacks`.
    pub fn to_send(&self, lacks: &HashSet<EventId>) -> Vec<Event> {
        let posts = self.posts.iter().filter(|e| lacks.contains(&e.id));
        let mut out: Vec<Event> = posts.map(|e| (*e).clone()).collect();
        for (post, request) in &self.deleted {
            // One request can name several posts.
            if !lacks.contains(&post.id) && !out.iter().any(|e| e.id == request.id) {
                out.push(request.clone());
            }
        }
        out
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
