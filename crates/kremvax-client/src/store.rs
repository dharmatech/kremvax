//! The local event store: Nostr events in a `nostr-sqlite` file.
//!
//! All reading happens here, so it works offline. The same filters used
//! with relays (spec section 6) work against the store.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use kremvax_core::GroupName;
use nostr_sdk::prelude::*;
use nostr_sqlite::store::NostrSqlite;

use crate::error::Result;

/// Ids per filter when a filter lists ids (spec section 6).
pub const CHUNK: usize = 200;

/// How long to wait to save an event while another program is writing: as long
/// as the state database does.
const WAIT_TO_SAVE: Duration = Duration::from_secs(5);

/// Large enough to mean "everything" for a local query.
const LOCAL_LIMIT: usize = 1_000_000;

#[derive(Debug, Clone)]
pub struct Store {
    db: NostrSqlite,
}

/// A `#I` filter: threads in a group, and replies written in strict
/// NIP-22 style.
pub fn group_filter(group: &GroupName) -> Filter {
    Filter::new()
        .kind(Kind::Comment)
        .custom_tag(SingleLetterTag::UPPERCASE_I, group.identifier())
}

/// An `#E` filter: replies to the given threads.
pub fn replies_filter(threads: &[EventId]) -> Filter {
    Filter::new().kind(Kind::Comment).custom_tags(
        SingleLetterTag::UPPERCASE_E,
        threads.iter().map(|id| id.to_hex()),
    )
}

/// Posts that tag `person` with `tag`: with `p`, replies to their posts,
/// and with `P`, posts in threads they started (NIP-22).
pub fn tagged_filter(tag: SingleLetterTag, person: &PublicKey) -> Filter {
    Filter::new()
        .kind(Kind::Comment)
        .custom_tag(tag, person.to_hex())
}

/// Deletion requests that name any of the given posts.
pub fn deletions_filter(ids: &[EventId]) -> Filter {
    Filter::new()
        .kind(Kind::EventDeletion)
        .events(ids.iter().copied())
}

/// Reactions (NIP-25) to any of the given posts.
pub fn reactions_filter(posts: &[EventId]) -> Filter {
    Filter::new()
        .kind(Kind::Reaction)
        .events(posts.iter().copied())
}

/// Profiles of the given people.
pub fn profiles_filter(authors: &[PublicKey]) -> Filter {
    Filter::new()
        .kind(Kind::Metadata)
        .authors(authors.iter().copied())
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self> {
        let db = NostrSqlite::builder()
            .in_file(path)
            // Kremvax applies deletion requests itself, keeping a deleted
            // post's place in the tree (spec section 5.6), so the store must
            // keep both the post and the request.
            .process_nip09(false)
            .process_nip62(false)
            .build()
            .await?;
        Ok(Self { db })
    }

    /// Save an event the caller has already verified. Returns true when it
    /// was new, false for a duplicate.
    ///
    /// The library reads before it writes, and then SQLite doesn't wait for
    /// another program that is writing, or has written in between, as when
    /// the window and a terminal sync at the same time. It fails at once. So
    /// the waiting is done here, a little longer each time.
    pub async fn save(&self, event: &Event) -> Result<bool> {
        let until = Instant::now() + WAIT_TO_SAVE;
        let mut pause = Duration::from_millis(1);
        loop {
            match self.db.save_event(event).await {
                Ok(status) => return Ok(matches!(status, SaveEventStatus::Success)),
                Err(e) if Instant::now() < until && e.to_string().contains("is locked") => {
                    tokio::time::sleep(pause).await;
                    pause = (pause * 2).min(Duration::from_millis(50));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    pub async fn event(&self, id: &EventId) -> Result<Option<Event>> {
        Ok(self.db.event_by_id(id).await?)
    }

    pub async fn has(&self, id: &EventId) -> Result<bool> {
        Ok(matches!(
            self.db.check_id(id).await?,
            DatabaseEventStatus::Saved
        ))
    }

    /// Run a filter against the store. Without a limit, returns everything.
    pub async fn query(&self, filter: Filter) -> Result<Vec<Event>> {
        let filter = if filter.limit.is_some() {
            filter
        } else {
            filter.limit(LOCAL_LIMIT)
        };
        Ok(self.db.query(filter).await?.into_iter().collect())
    }

    /// Run an id-list filter in chunks.
    async fn query_chunked<T: Copy>(
        &self,
        items: &[T],
        make: impl Fn(&[T]) -> Filter,
    ) -> Result<Vec<Event>> {
        let mut out = Vec::new();
        for chunk in items.chunks(CHUNK) {
            out.extend(self.query(make(chunk)).await?);
        }
        Ok(out)
    }

    /// Everything carrying the group's `I` tag.
    pub async fn group_events(&self, group: &GroupName) -> Result<Vec<Event>> {
        self.query(group_filter(group)).await
    }

    /// The replies to a few threads. The store goes through every stored
    /// comment's tags once for each thread, so for many threads, go
    /// through [`Store::comments`] once instead.
    pub async fn replies_to(&self, threads: &[EventId]) -> Result<Vec<Event>> {
        self.query_chunked(threads, replies_filter).await
    }

    pub async fn deletions_for(&self, ids: &[EventId]) -> Result<Vec<Event>> {
        self.query_chunked(ids, deletions_filter).await
    }

    /// The newest stored profile of each person, where one is stored.
    pub async fn profiles(&self, authors: &[PublicKey]) -> Result<HashMap<PublicKey, Metadata>> {
        Ok(newest_profiles(
            self.query_chunked(authors, profiles_filter).await?,
        ))
    }

    /// The newest stored profile of everyone who has one.
    pub async fn every_profile(&self) -> Result<HashMap<PublicKey, Metadata>> {
        Ok(newest_profiles(
            self.query(Filter::new().kind(Kind::Metadata)).await?,
        ))
    }

    /// The newest event of `kind` with the `d` tag `identifier` by
    /// `author`, if one is stored.
    pub async fn addressable(
        &self,
        kind: Kind,
        author: &PublicKey,
        identifier: &str,
    ) -> Result<Option<Event>> {
        let filter = Filter::new()
            .kind(kind)
            .author(*author)
            .identifier(identifier);
        Ok(self
            .query(filter)
            .await?
            .into_iter()
            .max_by_key(|e| e.created_at))
    }

    /// The newest stored trust list of each of `authors` who has one
    /// (Phase 3 design, section 8.5). Of two lists with the same date,
    /// the one with the lower id wins, as NIP-01 says for replaceable
    /// events.
    pub async fn trust_lists(&self, authors: &[PublicKey]) -> Result<HashMap<PublicKey, Event>> {
        let mut newest: HashMap<PublicKey, Event> = HashMap::new();
        for event in self
            .query_chunked(authors, crate::trust::trust_list_filter)
            .await?
        {
            match newest.get(&event.pubkey) {
                Some(old)
                    if (old.created_at, std::cmp::Reverse(old.id))
                        >= (event.created_at, std::cmp::Reverse(event.id)) => {}
                _ => {
                    newest.insert(event.pubkey, event);
                }
            }
        }
        Ok(newest)
    }

    /// Every stored reaction (kind 7). As with [`Store::comments`], going
    /// through them all once is quicker than asking for a thread's by the
    /// ids of its posts.
    pub async fn reactions(&self) -> Result<Vec<Event>> {
        self.query(Filter::new().kind(Kind::Reaction)).await
    }

    /// What each stored deletion request asks to delete, with who asks. A
    /// request counts only for its author's own events.
    pub async fn deletion_requests(&self) -> Result<HashSet<(PublicKey, EventId)>> {
        let requests = self.query(Filter::new().kind(Kind::EventDeletion)).await?;
        Ok(requests
            .iter()
            .flat_map(|r| r.tags.event_ids().map(|id| (r.pubkey, id)))
            .collect())
    }

    /// Every stored comment (kind 1111), to look up short ids, or to pick
    /// out the replies to many threads in one pass.
    pub async fn comments(&self) -> Result<Vec<Event>> {
        self.query(Filter::new().kind(Kind::Comment)).await
    }
}

/// The newest profile of each person among `events`, where it parses.
fn newest_profiles(events: Vec<Event>) -> HashMap<PublicKey, Metadata> {
    let mut newest: HashMap<PublicKey, Event> = HashMap::new();
    for event in events {
        match newest.get(&event.pubkey) {
            Some(old) if old.created_at >= event.created_at => {}
            _ => {
                newest.insert(event.pubkey, event);
            }
        }
    }
    newest
        .into_iter()
        .filter_map(|(pk, e)| Metadata::from_json(&e.content).ok().map(|m| (pk, m)))
        .collect()
}
