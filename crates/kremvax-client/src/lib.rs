//! The Kremvax client library.
//!
//! Everything a Kremvax client does, apart from drawing: the identity, the
//! local stores, reading threads offline, writing posts, and syncing with
//! relays. The command-line tool and the GUI are thin layers over
//! [`Kremvax`].
//!
//! Protocol rules (groups, threads, replies, trees) live in `kremvax-core`;
//! this crate adds storage and networking around them.

pub mod compose;
pub mod config;
mod error;
pub mod identity;
pub mod paths;
pub mod state;
pub mod store;
mod sync;
pub mod view;

use std::collections::{HashMap, HashSet};

use kremvax_core::tree::MAX_DEPTH;
use kremvax_core::{Post, ThreadTree, classify, display_subject, subject_tag};
use nostr_sdk::prelude::*;

pub use kremvax_core::{self, GroupName};
pub use nostr_sdk;
pub use nostr_sdk::prelude::{Event, EventId, Metadata, PublicKey, RelayUrl, Timestamp};

pub use crate::compose::{Draft, DraftError};
pub use crate::config::Config;
pub use crate::error::{Error, Result};
pub use crate::paths::Paths;
pub use crate::state::{OutboxEntry, SyncPosition};
pub use crate::sync::{RelayReport, SyncOptions, SyncReport};
pub use crate::view::{Author, GroupSummary, PostView, ThreadSummary, ThreadView};

use crate::state::State;
use crate::store::Store;

/// Shortest id prefix accepted when looking up a post.
pub const MIN_ID_PREFIX: usize = 4;

/// The relays a new identity starts with when none are given. Both passed
/// every test in `docs/relay-testing.md`. They are public: anyone can read
/// what is posted to them.
pub const DEFAULT_RELAYS: [&str; 2] = ["wss://nos.lol", "wss://relay.primal.net"];

/// [`DEFAULT_RELAYS`], parsed.
pub fn default_relays() -> Vec<RelayUrl> {
    DEFAULT_RELAYS
        .iter()
        .map(|r| RelayUrl::parse(r).expect("default relay URLs are valid"))
        .collect()
}

/// Changes to the user's profile. `None` leaves a field as it is; an empty
/// string removes it.
#[derive(Debug, Clone, Default)]
pub struct ProfileUpdate {
    pub name: Option<String>,
    pub display_name: Option<String>,
    pub about: Option<String>,
    pub picture: Option<String>,
}

/// One identity with its config and local stores.
#[derive(Debug)]
pub struct Kremvax {
    paths: Paths,
    config: Config,
    relays: Vec<RelayUrl>,
    keys: Keys,
    pub(crate) store: Store,
    pub(crate) state: State,
}

impl Kremvax {
    // --- Opening -----------------------------------------------------------

    /// Create a new identity: a keypair, the config file (adding `relays`
    /// to any already listed there), and empty stores. When `relays` is
    /// empty and the config lists none, the identity starts with
    /// [`DEFAULT_RELAYS`].
    pub async fn init(paths: Paths, relays: &[RelayUrl]) -> Result<Self> {
        let key_file = paths.secret_key_file();
        if key_file.exists() {
            return Err(Error::AlreadyInitialized(key_file));
        }
        identity::create_private_dir(&paths.data_dir)?;
        let mut config = Config::load(&paths.config_file)?;
        let defaults = default_relays();
        let relays = if relays.is_empty() && config.relays.is_empty() {
            &defaults
        } else {
            relays
        };
        for url in relays {
            if !config.relay_urls()?.contains(url) {
                config.relays.push(url.to_string());
            }
        }
        config.save(&paths.config_file)?;
        let keys = identity::create(&key_file)?;
        Self::open_with(paths, keys, config).await
    }

    /// Open an existing identity.
    pub async fn open(paths: Paths) -> Result<Self> {
        let keys = identity::load(&paths.secret_key_file())?;
        let config = Config::load(&paths.config_file)?;
        Self::open_with(paths, keys, config).await
    }

    async fn open_with(paths: Paths, keys: Keys, config: Config) -> Result<Self> {
        identity::create_private_dir(&paths.data_dir)?;
        let store = Store::open(&paths.events_db()).await?;
        let state = State::open(&paths.state_db())?;
        let relays = config.relay_urls()?;
        Ok(Self {
            paths,
            config,
            relays,
            keys,
            store,
            state,
        })
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    // --- Identity and relays -----------------------------------------------

    pub fn public_key(&self) -> PublicKey {
        self.keys.public_key()
    }

    pub fn npub(&self) -> String {
        self.public_key()
            .to_bech32()
            .unwrap_or_else(|_| self.public_key().to_hex())
    }

    pub fn relays(&self) -> &[RelayUrl] {
        &self.relays
    }

    /// Add a relay to the config. Returns false if it was already there.
    pub fn add_relay(&mut self, url: &RelayUrl) -> Result<bool> {
        if self.relays.contains(url) {
            return Ok(false);
        }
        self.relays.push(url.clone());
        self.save_relays()?;
        Ok(true)
    }

    /// Remove a relay from the config. Returns false if it was not there.
    pub fn remove_relay(&mut self, url: &RelayUrl) -> Result<bool> {
        let before = self.relays.len();
        self.relays.retain(|r| r != url);
        if self.relays.len() == before {
            return Ok(false);
        }
        self.save_relays()?;
        Ok(true)
    }

    fn save_relays(&mut self) -> Result<()> {
        self.config.relays = self.relays.iter().map(|r| r.to_string()).collect();
        self.config.save(&self.paths.config_file)
    }

    // --- Subscriptions -----------------------------------------------------

    /// Returns false if already subscribed.
    pub fn subscribe(&self, group: &GroupName) -> Result<bool> {
        self.state.subscribe(group)
    }

    /// Returns false if not subscribed.
    pub fn unsubscribe(&self, group: &GroupName) -> Result<bool> {
        self.state.unsubscribe(group)
    }

    pub fn subscriptions(&self) -> Result<Vec<GroupName>> {
        self.state.subscriptions()
    }

    /// Subscribed groups with what is stored locally for each.
    pub async fn groups(&self) -> Result<Vec<GroupSummary>> {
        let mut out = Vec::new();
        for group in self.subscriptions()? {
            let threads = self.threads(&group).await?;
            out.push(GroupSummary {
                threads: threads.len(),
                posts: threads.iter().map(|t| t.replies + 1).sum(),
                unread: threads.iter().map(|t| t.unread).sum(),
                group,
            });
        }
        Ok(out)
    }

    // --- Reading -----------------------------------------------------------

    /// Every thread in `group` that is stored locally, as trees.
    async fn load_group(&self, group: &GroupName) -> Result<Vec<ThreadTree>> {
        let mut roots = Vec::new();
        let mut loose = Vec::new();
        for event in self.store.group_events(group).await? {
            match classify(&event) {
                Some(Post::Thread { group: g }) if &g == group => roots.push(event),
                Some(Post::LooseReply { group: g, .. }) if &g == group => loose.push(event),
                _ => {}
            }
        }
        let ids: Vec<EventId> = roots.iter().map(|e| e.id).collect();
        let mut by_thread: HashMap<EventId, Vec<Event>> = HashMap::new();
        for event in self.store.replies_to(&ids).await? {
            if let Some(Post::Reply { thread, .. }) = classify(&event) {
                by_thread.entry(thread).or_default().push(event);
            }
        }
        Ok(roots
            .iter()
            .map(|root| {
                let replies = by_thread.get(&root.id).into_iter().flatten();
                ThreadTree::build(root, replies.chain(loose.iter()))
            })
            .collect())
    }

    /// The threads in `group`, most recently active first. Reads only the
    /// local store.
    pub async fn threads(&self, group: &GroupName) -> Result<Vec<ThreadSummary>> {
        let trees = self.load_group(group).await?;
        let events: Vec<&Event> = trees
            .iter()
            .flat_map(|t| t.lines().into_iter().map(|l| &l.node.event))
            .collect();
        let ids: Vec<EventId> = events.iter().map(|e| e.id).collect();
        let read = self.state.read_among(&ids)?;
        let deleted = self.deleted_among(&events).await?;
        let roots: Vec<&Event> = trees
            .iter()
            .filter_map(|t| t.get(&t.root).map(|n| &n.event))
            .collect();
        let names = self.authors(roots.iter().map(|e| e.pubkey)).await?;

        let mut out: Vec<ThreadSummary> = trees
            .iter()
            .map(|tree| {
                let lines = tree.lines();
                let root = &lines[0].node.event;
                ThreadSummary {
                    id: root.id,
                    group: group.clone(),
                    author: names[&root.pubkey].clone(),
                    created_at: root.created_at,
                    last_post_at: lines
                        .iter()
                        .map(|l| l.node.event.created_at)
                        .max()
                        .unwrap_or(root.created_at),
                    subject: if deleted.contains(&root.id) {
                        "(deleted)".to_string()
                    } else {
                        display_subject(root)
                    },
                    replies: tree.len() - 1,
                    unread: lines
                        .iter()
                        .filter(|l| !read.contains(&l.node.event.id))
                        .count(),
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.last_post_at
                .cmp(&a.last_post_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(out)
    }

    /// The whole thread that `id` belongs to. `id` may be the thread's
    /// first post or any reply in it. Reads only the local store; call
    /// [`Kremvax::mark_read`] once the posts have been shown.
    pub async fn thread(&self, id: &EventId) -> Result<ThreadView> {
        let root = self.find_root(id).await?;
        let Some(Post::Thread { group }) = classify(&root) else {
            return Err(Error::NotAPost(view::short_id(&root.id)));
        };
        let replies = self.store.replies_to(&[root.id]).await?;
        let loose: Vec<Event> = self
            .store
            .group_events(&group)
            .await?
            .into_iter()
            .filter(|e| matches!(classify(e), Some(Post::LooseReply { .. })))
            .collect();
        let tree = ThreadTree::build(&root, replies.iter().chain(loose.iter()));
        let lines = tree.lines();

        let events: Vec<&Event> = lines.iter().map(|l| &l.node.event).collect();
        let ids: Vec<EventId> = events.iter().map(|e| e.id).collect();
        let read = self.state.read_among(&ids)?;
        let pending = self.state.outbox_ids()?;
        let deleted = self.deleted_among(&events).await?;
        let names = self.authors(events.iter().map(|e| e.pubkey)).await?;
        let me = self.public_key();
        let subject = if deleted.contains(&root.id) {
            "(deleted)".to_string()
        } else {
            display_subject(&root)
        };

        let posts = lines
            .iter()
            .map(|line| {
                let event = &line.node.event;
                let is_deleted = deleted.contains(&event.id);
                let changed_subject = match subject_tag(event) {
                    Some(s) if line.depth > 0 && !is_deleted && s != subject => Some(s.to_string()),
                    _ => None,
                };
                PostView {
                    id: event.id,
                    author: names[&event.pubkey].clone(),
                    created_at: event.created_at,
                    depth: line.depth,
                    prefix: line.prefix.clone(),
                    continuation: line.continuation.clone(),
                    changed_subject,
                    body: (!is_deleted).then(|| event.content.clone()),
                    missing_parent: line.node.missing_parent,
                    unread: !read.contains(&event.id),
                    mine: event.pubkey == me,
                    pending: pending.contains(&event.id),
                }
            })
            .collect();

        Ok(ThreadView {
            id: root.id,
            group,
            subject,
            posts,
        })
    }

    pub fn mark_read(&self, ids: &[EventId]) -> Result<()> {
        self.state.mark_read(ids)
    }

    /// Find the first post of the thread that `id` belongs to.
    async fn find_root(&self, id: &EventId) -> Result<Event> {
        let short = view::short_id(id);
        let mut current = self
            .store
            .event(id)
            .await?
            .ok_or_else(|| Error::NotFound(short.clone()))?;
        for _ in 0..MAX_DEPTH {
            let next = match classify(&current) {
                Some(Post::Thread { .. }) => return Ok(current),
                Some(Post::Reply { thread, .. }) => thread,
                Some(Post::LooseReply { parent, .. }) => parent,
                None => return Err(Error::NotAPost(short)),
            };
            current = self
                .store
                .event(&next)
                .await?
                .ok_or_else(|| Error::ThreadMissing(short.clone()))?;
        }
        Err(Error::ThreadMissing(short))
    }

    /// Posts among `events` whose author asked to delete them (spec 5.6).
    async fn deleted_among(&self, events: &[&Event]) -> Result<HashSet<EventId>> {
        let authors: HashMap<EventId, PublicKey> =
            events.iter().map(|e| (e.id, e.pubkey)).collect();
        let ids: Vec<EventId> = authors.keys().copied().collect();
        let mut out = HashSet::new();
        for request in self.store.deletions_for(&ids).await? {
            for id in request.tags.event_ids() {
                if authors.get(&id) == Some(&request.pubkey) {
                    out.insert(id);
                }
            }
        }
        Ok(out)
    }

    /// Display names for people, from stored profiles.
    async fn authors(
        &self,
        pubkeys: impl IntoIterator<Item = PublicKey>,
    ) -> Result<HashMap<PublicKey, Author>> {
        let pubkeys: Vec<PublicKey> = pubkeys
            .into_iter()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let profiles = self.store.profiles(&pubkeys).await?;
        Ok(pubkeys
            .into_iter()
            .map(|pk| (pk, Author::new(pk, profiles.get(&pk))))
            .collect())
    }

    /// A stored profile.
    pub async fn profile(&self, pubkey: &PublicKey) -> Result<Option<Metadata>> {
        Ok(self.store.profiles(&[*pubkey]).await?.remove(pubkey))
    }

    /// Turn what a person typed into a post id: a full hex id, a `note1`
    /// or `nevent1` id, or the first few hex digits of a stored post's id.
    pub async fn resolve(&self, input: &str) -> Result<EventId> {
        let input = input.trim();
        let text = input.strip_prefix("nostr:").unwrap_or(input);
        if let Ok(id) = EventId::parse(text) {
            return Ok(id);
        }
        let prefix = text.to_ascii_lowercase();
        if prefix.len() < MIN_ID_PREFIX || !prefix.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::NotFound(input.to_string()));
        }
        let matches: Vec<EventId> = self
            .store
            .comments()
            .await?
            .iter()
            .map(|e| e.id)
            .filter(|id| id.to_hex().starts_with(&prefix))
            .collect();
        match matches.as_slice() {
            [id] => Ok(*id),
            [] => Err(Error::NotFound(input.to_string())),
            many => Err(Error::Ambiguous(input.to_string(), many.len())),
        }
    }

    // --- Writing -----------------------------------------------------------

    /// A draft template for a new thread.
    pub fn thread_draft(&self, group: Option<&GroupName>) -> String {
        compose::thread_template(group.map(|g| g.as_str()))
    }

    /// A draft template for a reply to `parent`, quoting it.
    pub async fn reply_draft(&self, parent: &EventId) -> Result<String> {
        let parent_event = self
            .store
            .event(parent)
            .await?
            .ok_or_else(|| Error::NotFound(view::short_id(parent)))?;
        let root = self.find_root(parent).await?;
        let subject = subject_tag(&parent_event)
            .map(str::to_string)
            .unwrap_or_else(|| display_subject(&root));
        let names = self.authors([parent_event.pubkey]).await?;
        Ok(compose::reply_template(
            &subject,
            &names[&parent_event.pubkey].name,
            &parent_event.content,
        ))
    }

    /// Start a new thread. It is signed, stored locally (so it shows at
    /// once), marked read, and queued for the next sync.
    pub async fn post_thread(&self, group: &GroupName, subject: &str, body: &str) -> Result<Event> {
        let subject = subject.trim();
        if subject.is_empty() {
            return Err(DraftError::EmptySubject.into());
        }
        compose::check_subject(subject)?;
        let body = check_body(body)?;
        let event = kremvax_core::thread(group, subject, body).finalize(&self.keys)?;
        self.publish_locally(&event).await?;
        Ok(event)
    }

    /// Reply to `parent`. `subject` changes the subject; `None`, an empty
    /// subject or the parent's own subject keeps the parent's.
    pub async fn post_reply(
        &self,
        parent: &EventId,
        subject: Option<&str>,
        body: &str,
    ) -> Result<Event> {
        let body = check_body(body)?;
        let parent_event = self
            .store
            .event(parent)
            .await?
            .ok_or_else(|| Error::NotFound(view::short_id(parent)))?;
        let root = self.find_root(parent).await?;
        let current = subject_tag(&parent_event)
            .map(str::to_string)
            .unwrap_or_else(|| display_subject(&root));
        let subject = subject
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != current);
        if let Some(s) = subject {
            compose::check_subject(s)?;
        }
        // No relay hint: the store does not record where events were seen.
        let event = kremvax_core::reply(&root, &parent_event, body, subject, None)
            .map_err(|e| Error::Nostr(e.to_string()))?
            .finalize(&self.keys)?;
        self.publish_locally(&event).await?;
        Ok(event)
    }

    /// Post a parsed draft: a new thread if it has a `Group:` header and
    /// `reply_to` is `None`, otherwise a reply.
    pub async fn post_draft(&self, draft: &Draft, reply_to: Option<&EventId>) -> Result<Event> {
        match reply_to {
            Some(parent) => {
                if draft.group.as_deref().is_some_and(|g| !g.is_empty()) {
                    return Err(DraftError::GroupInReply.into());
                }
                self.post_reply(parent, draft.subject.as_deref(), &draft.body)
                    .await
            }
            None => {
                let group = draft
                    .group
                    .as_deref()
                    .filter(|g| !g.trim().is_empty())
                    .ok_or(DraftError::MissingGroup)?;
                let group = GroupName::parse(group)?;
                self.post_thread(&group, draft.subject.as_deref().unwrap_or(""), &draft.body)
                    .await
            }
        }
    }

    /// Ask relays to delete one of the user's posts (spec section 4.5).
    pub async fn delete(&self, id: &EventId) -> Result<Event> {
        let event = self
            .store
            .event(id)
            .await?
            .ok_or_else(|| Error::NotFound(view::short_id(id)))?;
        if event.pubkey != self.public_key() {
            return Err(Error::NotYourPost);
        }
        let kind = event.kind.as_u16().to_string();
        let request = EventBuilder::new(Kind::EventDeletion, "")
            .tags([tag(["e", &id.to_hex()])?, tag(["k", &kind])?])
            .finalize(&self.keys)?;
        self.publish_locally(&request).await?;
        Ok(request)
    }

    /// Change the user's profile (kind 0, spec section 4.6).
    pub async fn set_profile(&self, update: &ProfileUpdate) -> Result<Event> {
        let mut profile = self.profile(&self.public_key()).await?.unwrap_or_default();
        let set = |field: &mut Option<String>, value: &Option<String>| {
            if let Some(v) = value {
                let v = v.trim();
                *field = (!v.is_empty()).then(|| v.to_string());
            }
        };
        set(&mut profile.name, &update.name);
        set(&mut profile.display_name, &update.display_name);
        set(&mut profile.about, &update.about);
        if let Some(p) = &update.picture {
            let p = p.trim();
            profile.picture = if p.is_empty() {
                None
            } else {
                Some(
                    Url::parse(p)
                        .map_err(|_| Error::Nostr(format!("{p:?} is not a URL")))?
                        .to_string(),
                )
            };
        }
        let event = EventBuilder::new(Kind::Metadata, profile.as_json()).finalize(&self.keys)?;
        self.publish_locally(&event).await?;
        Ok(event)
    }

    /// Store a new event of the user's, mark it read, and queue it.
    async fn publish_locally(&self, event: &Event) -> Result<()> {
        self.store.save(event).await?;
        self.state.mark_read(&[event.id])?;
        self.state.queue(event)?;
        Ok(())
    }

    /// Posts waiting to be accepted by a relay.
    pub fn outbox(&self) -> Result<Vec<OutboxEntry>> {
        self.state.outbox()
    }

    /// The remembered sync positions.
    pub fn sync_positions(&self) -> Result<Vec<SyncPosition>> {
        self.state.positions()
    }
}

fn check_body(body: &str) -> Result<&str> {
    let body = body.trim_end();
    if body.trim().is_empty() {
        return Err(DraftError::EmptyBody.into());
    }
    Ok(body)
}

fn tag<const N: usize>(values: [&str; N]) -> Result<Tag> {
    Tag::parse(values).map_err(|e| Error::Nostr(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn init_uses_default_relays_only_when_none_are_given() {
        let dir = tempfile::tempdir().unwrap();
        let k = Kremvax::init(Paths::in_dir(dir.path().join("a")), &[])
            .await
            .unwrap();
        assert_eq!(k.relays(), default_relays().as_slice());

        let local = RelayUrl::parse("ws://127.0.0.1:7777").unwrap();
        let k = Kremvax::init(
            Paths::in_dir(dir.path().join("b")),
            std::slice::from_ref(&local),
        )
        .await
        .unwrap();
        assert_eq!(k.relays(), std::slice::from_ref(&local));

        // A config that already lists relays is kept as it is.
        let paths = Paths::in_dir(dir.path().join("c"));
        let config = Config {
            relays: vec![local.to_string()],
        };
        config.save(&paths.config_file).unwrap();
        let k = Kremvax::init(paths, &[]).await.unwrap();
        assert_eq!(k.relays(), std::slice::from_ref(&local));
    }
}
