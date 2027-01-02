//! The Kremvax client library.
//!
//! Everything a Kremvax client does, apart from drawing: the identity, the
//! local stores, reading threads offline, writing posts, and syncing with
//! relays. The command-line tool and the GUI are thin layers over
//! [`Kremvax`].
//!
//! Protocol rules (groups, threads, replies, trees) live in `kremvax-core`;
//! this crate adds storage and networking around them.

pub mod archive;
pub mod asked;
mod check;
pub mod compose;
pub mod config;
mod due;
mod error;
mod explore;
mod export;
pub mod identity;
mod like;
mod likes_of_you;
mod links;
mod mention;
pub mod mute;
mod older;
pub mod paths;
mod people;
mod posts;
pub mod progress;
pub mod raw;
pub mod reading;
mod replies;
pub mod state;
pub mod store;
mod sync;
pub mod text;
pub mod traffic;
pub mod trust;
pub mod view;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Mutex, MutexGuard};

use kremvax_core::tree::MAX_DEPTH;
use kremvax_core::{
    Post, ThreadTree, classify, display_subject, group_index_tags, index_group, subject_tag,
};
use nostr_sdk::prelude::*;

pub use kremvax_core::{self, Activity, GroupName, GroupNode};
pub use nostr_sdk;
pub use nostr_sdk::prelude::{Event, EventId, Metadata, PublicKey, RelayUrl, Timestamp};

pub use crate::compose::{Draft, DraftError};
pub use crate::config::{Config, ThreadLayout};
pub use crate::error::{Error, Result};
pub use crate::explore::{ScanOptions, ScanReport};
pub use crate::export::{Export, ExportQuery, LeftOut};
pub use crate::like::LIKERS_NAMED;
pub use crate::links::{Downloaded, Fetched};
pub use crate::mention::{Mentionable, typing};
pub use crate::mute::{Mute, Muted, MutedEntry};
pub use crate::older::OlderReport;
pub use crate::paths::Paths;
pub use crate::people::PeopleQuery;
pub use crate::posts::PostQuery;
pub use crate::progress::{Listener, Progress};
pub use crate::reading::{ReadingMode, Shown, ThreadLine};
pub use crate::state::{OutboxEntry, SyncPosition};
pub use crate::sync::{RelayReport, SyncOptions, SyncReport, Waiting, lookup_profile};
pub use crate::traffic::{Took, Traffic};
pub use crate::trust::{DistrustedEntry, TrustedEntry};
pub use crate::view::{
    Author, BrowseList, GroupSummary, LikedPost, Likes, LikesOfYou, LinkedPost, ListedPerson,
    ListedPost, Mention, Missed, PeopleList, PostLink, PostList, PostView, Posted, RepliesToYou,
    ReplyToYou, ThreadSummary, ThreadView, Voucher,
};

use crate::like::Counted;
use crate::mute::Mutes;
use crate::reading::Reading;
use crate::state::State;
use crate::store::Store;
use crate::trust::TrustWeb;

/// Shortest id prefix accepted when looking up a post.
pub const MIN_ID_PREFIX: usize = 4;

/// The relays a new identity starts with when none are given;
/// `docs/relay-testing.md` has why these. They are public: anyone can read
/// what is posted to them.
pub const DEFAULT_RELAYS: [&str; 2] = ["wss://relay.primal.net", "wss://relay.ditto.pub"];

/// Relays that were in [`DEFAULT_RELAYS`] once. Identities made then still
/// use them, and they are just as public.
const FORMER_DEFAULT_RELAYS: [&str; 2] = ["wss://nos.lol", "wss://offchain.pub"];

/// [`DEFAULT_RELAYS`], parsed.
pub fn default_relays() -> Vec<RelayUrl> {
    DEFAULT_RELAYS
        .iter()
        .map(|r| RelayUrl::parse(r).expect("default relay URLs are valid"))
        .collect()
}

/// Whether `url` is a relay known to be public: one that new identities
/// start with, or once did. False says nothing about other relays.
pub fn is_known_public(url: &RelayUrl) -> bool {
    DEFAULT_RELAYS
        .iter()
        .chain(&FORMER_DEFAULT_RELAYS)
        .any(|r| RelayUrl::parse(r).is_ok_and(|r| r == *url))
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

/// What a reply starts with: the parent's subject, and the parent quoted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyDefaults {
    pub subject: String,
    /// `NAME wrote:` and the parent's body, each line starting with `>`,
    /// then a blank line.
    pub body: String,
}

/// One identity with its config and local stores.
///
/// Every method takes `&self`, so one `Kremvax` can be shared between
/// threads (for example in an `Arc`): a sync can run while screens read.
#[derive(Debug)]
pub struct Kremvax {
    paths: Paths,
    settings: Mutex<Settings>,
    keys: Keys,
    pub(crate) store: Store,
    pub(crate) state: State,
}

/// The config file's contents, with the relays already parsed.
#[derive(Debug)]
struct Settings {
    config: Config,
    relays: Vec<RelayUrl>,
}

impl Kremvax {
    // --- Opening -----------------------------------------------------------

    /// Create a new identity: a keypair, the config file (adding `relays`
    /// to any already listed there), and empty stores. When `relays` is
    /// empty and the config lists none, the identity starts with
    /// [`DEFAULT_RELAYS`].
    pub async fn init(paths: Paths, relays: &[RelayUrl]) -> Result<Self> {
        Self::start(paths, relays, Keys::generate(), false).await
    }

    /// Set up an identity with a key the user already has, from another
    /// Nostr client: `secret` is the key as they pasted it or read it from
    /// a file (see [`identity::parse_secret_key`]). Otherwise as
    /// [`Kremvax::init`]. Nothing is written if `secret` is not a key.
    ///
    /// The key may already have a profile and a trust list on relays, and
    /// publishing either replaces the whole event. So until a sync has
    /// fetched them ([`Kremvax::own_events_fetched`]), changing the profile
    /// or the trust list fails with [`Error::OwnEventsNotFetched`]. That
    /// sync takes on the trust list it finds.
    pub async fn import(paths: Paths, secret: &str, relays: &[RelayUrl]) -> Result<Self> {
        let keys = identity::parse_secret_key(secret)?;
        Self::start(paths, relays, keys, true).await
    }

    /// Write the config and the key file, then open the identity.
    /// `imported` marks the user's own events as still to be fetched,
    /// before the key file is written, so a key is never there unmarked.
    async fn start(paths: Paths, relays: &[RelayUrl], keys: Keys, imported: bool) -> Result<Self> {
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
        State::open(&paths.state_db())?.set_own_events_unfetched(imported)?;
        identity::save(&key_file, &keys)?;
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
            settings: Mutex::new(Settings { config, relays }),
            keys,
            store,
            state,
        })
    }

    fn settings(&self) -> MutexGuard<'_, Settings> {
        // The settings are only ever replaced whole, so a panic elsewhere
        // cannot leave them half changed.
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// The config as it stands.
    fn config(&self) -> Config {
        self.settings().config.clone()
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

    /// Whether the user's own profile and trust list can be changed: true
    /// for a key made here, and for an imported key once a sync has
    /// fetched them from at least one relay (see [`Kremvax::import`]).
    pub fn own_events_fetched(&self) -> Result<bool> {
        Ok(!self.state.own_events_unfetched()?)
    }

    /// Fail with [`Error::OwnEventsNotFetched`] unless
    /// [`Kremvax::own_events_fetched`].
    pub(crate) fn check_own_events_fetched(&self) -> Result<()> {
        if self.own_events_fetched()? {
            Ok(())
        } else {
            Err(Error::OwnEventsNotFetched)
        }
    }

    /// The configured relays, in config order.
    pub fn relays(&self) -> Vec<RelayUrl> {
        self.settings().relays.clone()
    }

    /// Add a relay to the config. Returns false if it was already there.
    pub fn add_relay(&self, url: &RelayUrl) -> Result<bool> {
        let mut relays = self.relays();
        if relays.contains(url) {
            return Ok(false);
        }
        relays.push(url.clone());
        self.save_relays(relays)?;
        Ok(true)
    }

    /// Remove a relay from the config. Returns false if it was not there.
    pub fn remove_relay(&self, url: &RelayUrl) -> Result<bool> {
        let mut relays = self.relays();
        let before = relays.len();
        relays.retain(|r| r != url);
        if relays.len() == before {
            return Ok(false);
        }
        self.save_relays(relays)?;
        self.state.forget_missed_by(url)?;
        Ok(true)
    }

    fn save_relays(&self, relays: Vec<RelayUrl>) -> Result<()> {
        self.update_config(|config| {
            config.relays = relays.iter().map(|r| r.to_string()).collect();
        })
    }

    /// Whether a graphical client should sync on its own every few
    /// minutes. On unless turned off.
    pub fn auto_sync(&self) -> bool {
        self.settings().config.auto_sync.unwrap_or(true)
    }

    pub fn set_auto_sync(&self, on: bool) -> Result<()> {
        self.update_config(|config| config.auto_sync = Some(on))
    }

    /// How a graphical client should show threads: the way last chosen.
    pub fn thread_layout(&self) -> ThreadLayout {
        self.settings().config.thread_layout.unwrap_or_default()
    }

    pub fn set_thread_layout(&self, layout: ThreadLayout) -> Result<()> {
        self.update_config(|config| config.thread_layout = Some(layout))
    }

    /// Whether a graphical client should list the user's own posts among
    /// the latest ones: as last chosen, and not at first.
    pub fn include_mine(&self) -> bool {
        self.settings().config.include_mine.unwrap_or(false)
    }

    pub fn set_include_mine(&self, on: bool) -> Result<()> {
        self.update_config(|config| config.include_mine = Some(on))
    }

    /// Change the config, save it, and use it from now on. Nothing changes
    /// if saving fails.
    pub(crate) fn update_config(&self, change: impl FnOnce(&mut Config)) -> Result<()> {
        let mut settings = self.settings();
        let mut config = settings.config.clone();
        change(&mut config);
        let relays = config.relay_urls()?;
        config.save(&self.paths.config_file)?;
        *settings = Settings { config, relays };
        Ok(())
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

    /// Subscribed groups with what is stored locally for each, muted
    /// threads and posts, and those the reading mode hides, left out.
    pub async fn groups(&self) -> Result<Vec<GroupSummary>> {
        let groups = self.subscriptions()?;
        let mut trees = self.load_groups(&groups).await?;
        let (web, mutes) = self.standings().await?;
        let mut out = Vec::new();
        for group in groups {
            let trees = trees.remove(&group).unwrap_or_default();
            let threads = self.summaries(&group, &trees, &web, &mutes).await?;
            let (listed, behind): (Vec<&ThreadSummary>, Vec<&ThreadSummary>) = threads
                .iter()
                .filter(|t| t.muted.is_none())
                .partition(|t| !t.unknown_starter);
            out.push(GroupSummary {
                threads: listed.len(),
                posts: listed.iter().map(|t| t.replies + 1).sum(),
                unread: listed.iter().map(|t| t.unread).sum(),
                unknown_threads: behind.len(),
                unknown_posts: listed.iter().map(|t| t.unknown).sum::<usize>()
                    + behind.iter().map(|t| t.unknown + 1).sum::<usize>(),
                group,
            });
        }
        Ok(out)
    }

    // --- Reading -----------------------------------------------------------

    /// Every thread stored locally in each of `groups`, as trees, from one
    /// read of the store.
    ///
    /// The store is read once, for every comment, rather than for the
    /// replies to the threads by their ids: in the store, a query for a
    /// list of thread ids goes through every comment's tags once for each
    /// id, which took over a second for a group flooded with 700 threads.
    async fn load_groups(
        &self,
        groups: &[GroupName],
    ) -> Result<HashMap<GroupName, Vec<ThreadTree>>> {
        let wanted: HashSet<&GroupName> = groups.iter().collect();
        let comments = self.store.comments().await?;
        Ok(build_trees(&comments, |_, group| wanted.contains(group)))
    }

    /// The threads in `group`, most recently active first. Reads only the
    /// local store. Muted threads are included, marked with why, and so
    /// are threads the reading mode moves to the end
    /// ([`ThreadSummary::unknown_starter`]); callers leave them out, or
    /// put them behind a line, unless asked to show them.
    pub async fn threads(&self, group: &GroupName) -> Result<Vec<ThreadSummary>> {
        let trees = self
            .load_groups(std::slice::from_ref(group))
            .await?
            .remove(group)
            .unwrap_or_default();
        let (web, mutes) = self.standings().await?;
        self.summaries(group, &trees, &web, &mutes).await
    }

    /// The trust web and the mutes, which decide how people are shown.
    async fn standings(&self) -> Result<(TrustWeb, Mutes)> {
        Ok((self.trust_web().await?, self.mutes()?))
    }

    /// A thread list line for each of `trees`, most recently active first.
    async fn summaries(
        &self,
        group: &GroupName,
        trees: &[ThreadTree],
        web: &TrustWeb,
        mutes: &Mutes,
    ) -> Result<Vec<ThreadSummary>> {
        let reading = Reading::new(self.reading_mode(), self.public_key(), web, mutes);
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
        let names = self
            .authors_with(web, roots.iter().map(|e| e.pubkey))
            .await?;

        let mut out: Vec<ThreadSummary> = trees
            .iter()
            .map(|tree| {
                let lines = tree.lines();
                let events: Vec<&Event> = lines.iter().map(|l| &l.node.event).collect();
                let root = events[0];
                let judged = reading.judge(root, &events[1..]);
                let shown: Vec<&Event> = judged.shown(&events, mutes).collect();
                let muted = mutes.thread(root);
                ThreadSummary {
                    id: root.id,
                    group: group.clone(),
                    author: names[&root.pubkey].clone(),
                    created_at: root.created_at,
                    last_post_at: shown
                        .iter()
                        .map(|e| e.created_at)
                        .max()
                        .unwrap_or(root.created_at),
                    subject: if deleted.contains(&root.id) {
                        "(deleted)".to_string()
                    } else {
                        display_subject(root)
                    },
                    replies: shown.iter().filter(|e| e.id != root.id).count(),
                    unread: shown.iter().filter(|e| !read.contains(&e.id)).count(),
                    hidden: judged.muted.len(),
                    unknown: judged.hidden.len(),
                    muted,
                    unknown_starter: muted.is_none() && judged.starter_hidden,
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
        let (web, mutes) = self.standings().await?;
        let mentions: HashMap<EventId, Vec<(Range<usize>, PublicKey)>> = events
            .iter()
            .filter(|e| !deleted.contains(&e.id))
            .map(|e| (e.id, text::mentions(&e.content)))
            .collect();
        let links: HashMap<EventId, Vec<(Range<usize>, EventId)>> = events
            .iter()
            .filter(|e| !deleted.contains(&e.id))
            .map(|e| (e.id, text::post_links(&e.content)))
            .collect();
        let linked = self
            .linked_among(&web, &mutes, links.values().flatten().map(|(_, id)| *id))
            .await?;
        let me = self.public_key();
        let reading = Reading::new(self.reading_mode(), me, &web, &mutes);
        let known = reading.known(&events);
        let mut likes: HashMap<EventId, Counted> = self
            .likers(&events)
            .await?
            .into_iter()
            .filter(|(post, _)| !deleted.contains(post))
            .map(|(post, likers)| {
                let counted = Counted::new(&likers, &me, &web, &mutes, &reading, &known);
                (post, counted)
            })
            .collect();
        let mentioned = mentions.values().flatten().map(|(_, pk)| *pk);
        let likers = likes.values().flat_map(|l| l.named.iter().copied());
        let people = events.iter().map(|e| e.pubkey).chain(mentioned);
        let names = self.authors_with(&web, people.chain(likers)).await?;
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
                let muted = mutes.author(&event.pubkey);
                // The first post is shown: it is what was opened.
                let hidden = line.depth > 0 && reading.hides(&event.pubkey, &known);
                let changed_subject = match subject_tag(event) {
                    Some(s) if line.depth > 0 && !is_deleted && s != subject => Some(s.to_string()),
                    _ => None,
                };
                PostView {
                    id: event.id,
                    author: names[&event.pubkey].clone(),
                    created_at: event.created_at,
                    parent: line.node.parent,
                    depth: line.depth,
                    prefix: line.prefix.clone(),
                    continuation: line.continuation.clone(),
                    changed_subject,
                    body: (!is_deleted).then(|| event.content.clone()),
                    missing_parent: line.node.missing_parent,
                    unread: !read.contains(&event.id) && !muted && !hidden,
                    mine: event.pubkey == me,
                    pending: pending.contains(&event.id),
                    muted,
                    hidden,
                    mentions: mentions
                        .get(&event.id)
                        .into_iter()
                        .flatten()
                        .map(|(range, pk)| Mention {
                            range: range.clone(),
                            person: names[pk].clone(),
                        })
                        .collect(),
                    links: links
                        .get(&event.id)
                        .into_iter()
                        .flatten()
                        .map(|(range, id)| PostLink {
                            range: range.clone(),
                            id: *id,
                            to: linked.get(id).cloned(),
                        })
                        .collect(),
                    likes: likes
                        .remove(&event.id)
                        .map(|counted| counted.named(&names))
                        .unwrap_or_default(),
                }
            })
            .collect();

        Ok(ThreadView {
            id: root.id,
            group,
            subject,
            posts,
            muted: mutes.thread(&root),
            mode: reading.mode,
        })
    }

    /// Mark posts read, once the user has been shown them. Returns how many
    /// weren't marked before.
    pub fn mark_read(&self, ids: &[EventId]) -> Result<usize> {
        self.state.mark_read(ids)
    }

    /// Which of `posts` there are to read: those [`Kremvax::groups`] counts
    /// as unread in the groups the user subscribes to.
    pub(crate) async fn to_read(&self, posts: &HashSet<EventId>) -> Result<HashSet<EventId>> {
        let trees = self.load_groups(&self.subscriptions()?).await?;
        let (web, mutes) = self.standings().await?;
        let reading = Reading::new(self.reading_mode(), self.public_key(), &web, &mutes);
        let mut shown: Vec<EventId> = Vec::new();
        for tree in trees.values().flatten() {
            let lines = tree.lines();
            if !lines.iter().any(|l| posts.contains(&l.node.event.id)) {
                continue;
            }
            let events: Vec<&Event> = lines.iter().map(|l| &l.node.event).collect();
            let judged = reading.judge(events[0], &events[1..]);
            if mutes.thread(events[0]).is_none() && !judged.starter_hidden {
                shown.extend(judged.shown(&events, &mutes).map(|e| e.id));
            }
        }
        shown.retain(|id| posts.contains(id));
        let read = self.state.read_among(&shown)?;
        Ok(shown.into_iter().filter(|id| !read.contains(id)).collect())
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

    /// The group `post` is in (spec section 5.4): that of its thread, or the
    /// one it names itself, as a strict NIP-22 reply does. While its thread
    /// isn't stored, the one its index tags name. `None` if nothing says,
    /// or if it isn't a post.
    async fn group_of(&self, post: &Event) -> Result<Option<GroupName>> {
        let thread = match classify(post) {
            Some(Post::Thread { group } | Post::LooseReply { group, .. }) => {
                return Ok(Some(group));
            }
            Some(Post::Reply { thread, .. }) => self.store.event(&thread).await?,
            None => return Ok(None),
        };
        Ok(match thread.as_ref().and_then(classify) {
            Some(Post::Thread { group }) => Some(group),
            _ => index_group(post),
        })
    }

    /// Whether `post` tags the user as the author of the post it answers or
    /// of its thread, or mentions them.
    pub(crate) fn is_to_me(&self, post: &Event) -> bool {
        let me = self.public_key().to_hex();
        post.tags
            .iter()
            .any(|t| matches!(t.kind(), "p" | "P") && t.content() == Some(me.as_str()))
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

    /// People as they are shown: named from stored profiles, marked if
    /// the user trusts them (with whom the trust came through) or chose
    /// not to, and flagged if they go by the name of someone the user
    /// trusts more closely.
    async fn authors(
        &self,
        pubkeys: impl IntoIterator<Item = PublicKey>,
    ) -> Result<HashMap<PublicKey, Author>> {
        let web = self.trust_web().await?;
        self.authors_with(&web, pubkeys).await
    }

    /// [`Kremvax::authors`], with the trust web already worked out.
    async fn authors_with(
        &self,
        web: &TrustWeb,
        pubkeys: impl IntoIterator<Item = PublicKey>,
    ) -> Result<HashMap<PublicKey, Author>> {
        let pubkeys: HashSet<PublicKey> = pubkeys.into_iter().collect();
        // Everyone trusted too, for their names: the people trust came
        // through are named, and copies of anyone trusted are flagged.
        let mut wanted = pubkeys.clone();
        wanted.extend(web.people().iter().copied());
        let wanted: Vec<PublicKey> = wanted.into_iter().collect();
        let profiles = self.store.profiles(&wanted).await?;
        // The fewest hops at which someone trusted goes by each name.
        let mut closest: HashMap<String, usize> = HashMap::new();
        for pk in web.people() {
            let (Some(profile), Some(hops)) = (profiles.get(pk), web.hops(pk)) else {
                continue;
            };
            for name in view::folded_names(profile) {
                let entry = closest.entry(name).or_insert(hops);
                *entry = (*entry).min(hops);
            }
        }
        let voucher = |pk: &PublicKey| Voucher {
            pubkey: *pk,
            name: Author::new(*pk, profiles.get(pk)).name,
        };
        Ok(pubkeys
            .into_iter()
            .map(|pk| {
                let profile = profiles.get(&pk);
                let hops = web.hops(&pk);
                // Someone nearer goes by one of this person's names. (This
                // person's own hops are never fewer than their own.)
                let copies_nearer = profile.is_some_and(|p| {
                    view::folded_names(p)
                        .iter()
                        .any(|n| closest.get(n).is_some_and(|&c| hops.is_none_or(|h| c < h)))
                });
                let author = Author {
                    trusted: hops.is_some(),
                    via: web
                        .path(&pk)
                        .map(|path| path.iter().map(voucher).collect())
                        .unwrap_or_default(),
                    distrusted: web.is_distrusted(&pk),
                    shares_trusted_name: copies_nearer,
                    ..Author::new(pk, profile)
                };
                (pk, author)
            })
            .collect())
    }

    /// Someone as they are shown: named from their stored profile, and
    /// marked as [`Kremvax::authors`] marks people.
    pub async fn author(&self, pubkey: &PublicKey) -> Result<Author> {
        Ok(self
            .authors([*pubkey])
            .await?
            .remove(pubkey)
            .expect("asked for"))
    }

    /// The user, named from their stored profile.
    pub async fn me(&self) -> Result<Author> {
        self.author(&self.public_key()).await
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

    /// As [`Kremvax::resolve`], for a post stored here: fails if the id is
    /// of something else, or of nothing.
    pub async fn resolve_post(&self, input: &str) -> Result<EventId> {
        let id = self.resolve(input).await?;
        match self.store.event(&id).await? {
            None => Err(Error::NotFound(view::short_id(&id))),
            Some(event) if classify(&event).is_none() => Err(Error::NotAPost(view::short_id(&id))),
            Some(_) => Ok(id),
        }
    }

    // --- Writing -----------------------------------------------------------

    /// A draft template for a new thread.
    pub fn thread_draft(&self, group: Option<&GroupName>) -> String {
        compose::thread_template(group.map(|g| g.as_str()))
    }

    /// A draft template for a reply to `parent`, quoting it.
    pub async fn reply_draft(&self, parent: &EventId) -> Result<String> {
        let start = self.reply_defaults(parent).await?;
        Ok(compose::reply_text(&start.subject, &start.body))
    }

    /// The subject and quoted body a reply to `parent` starts with.
    pub async fn reply_defaults(&self, parent: &EventId) -> Result<ReplyDefaults> {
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
        let deleted = self.deleted_among(&[&parent_event]).await?;
        let body = if deleted.contains(&parent_event.id) {
            String::new()
        } else {
            compose::quote(&names[&parent_event.pubkey].name, &parent_event.content)
        };
        Ok(ReplyDefaults { subject, body })
    }

    /// Start a new thread, in a group with a dot in its name (see
    /// [`compose::check_group`]). It is signed, stored locally (so it shows
    /// at once), marked read, and queued for the next sync. Its mentions are
    /// written as [`Kremvax::post_draft`] says.
    pub async fn post_thread(&self, group: &GroupName, subject: &str, body: &str) -> Result<Event> {
        Ok(self.write_thread(group, subject, body).await?.event)
    }

    async fn write_thread(&self, group: &GroupName, subject: &str, body: &str) -> Result<Posted> {
        compose::check_group(group)?;
        let subject = subject.trim();
        if subject.is_empty() {
            return Err(DraftError::EmptySubject.into());
        }
        compose::check_subject(subject)?;
        let written = self.write_mentions(check_body(body)?).await?;
        let event = kremvax_core::thread(group, subject, &written.body)
            .tags(written.tags(None)?)
            .finalize(&self.keys)?;
        self.publish_locally(&event).await?;
        self.posted(event, written).await
    }

    /// Reply to `parent`. `subject` changes the subject; `None`, an empty
    /// subject or the parent's own subject keeps the parent's. Its
    /// mentions are written as [`Kremvax::post_draft`] says.
    pub async fn post_reply(
        &self,
        parent: &EventId,
        subject: Option<&str>,
        body: &str,
    ) -> Result<Event> {
        Ok(self.write_reply(parent, subject, body).await?.event)
    }

    async fn write_reply(
        &self,
        parent: &EventId,
        subject: Option<&str>,
        body: &str,
    ) -> Result<Posted> {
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
        let written = self.write_mentions(body).await?;
        // The parent's author is tagged already, as the reply's `p`.
        let tags = written.tags(Some(&parent_event.pubkey))?;
        // No relay hint: the store does not record where events were seen.
        let event = kremvax_core::reply(&root, &parent_event, &written.body, subject, None)
            .map_err(|e| Error::Nostr(e.to_string()))?
            .tags(tags)
            .finalize(&self.keys)?;
        self.publish_locally(&event).await?;
        self.posted(event, written).await
    }

    /// What became of a post's mentions, for the caller to say.
    async fn posted(&self, event: Event, written: mention::Written) -> Result<Posted> {
        let names = self.authors(written.mentioned.iter().copied()).await?;
        Ok(Posted {
            event,
            mentioned: written
                .mentioned
                .iter()
                .map(|pk| names[pk].clone())
                .collect(),
            unmatched: written.unmatched,
        })
    }

    /// Post a parsed draft: a new thread if it has a `Group:` header and
    /// `reply_to` is `None`, otherwise a reply.
    ///
    /// Each `@word` outside code and quotes that names someone the user
    /// trusts becomes a mention, and so does a key typed or pasted; the
    /// people mentioned are tagged, so they can find the post (see the
    /// `mention` module). The posts it links to are cited. An `@word` that names nobody the user trusts is
    /// left as text, and one that names several of them, equally near,
    /// stops the post.
    pub async fn post_draft(&self, draft: &Draft, reply_to: Option<&EventId>) -> Result<Posted> {
        match reply_to {
            Some(parent) => {
                if draft.group.as_deref().is_some_and(|g| !g.is_empty()) {
                    return Err(DraftError::GroupInReply.into());
                }
                self.write_reply(parent, draft.subject.as_deref(), &draft.body)
                    .await
            }
            None => {
                let group = draft
                    .group
                    .as_deref()
                    .filter(|g| !g.trim().is_empty())
                    .ok_or(DraftError::MissingGroup)?;
                let group = GroupName::parse(group)?;
                self.write_thread(&group, draft.subject.as_deref().unwrap_or(""), &draft.body)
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
        let group = self.group_of(&event).await?;
        let request = EventBuilder::new(Kind::EventDeletion, "")
            .tags([tag(["e", &id.to_hex()])?, tag(["k", &kind])?])
            .tags(group.as_ref().map(group_index_tags).unwrap_or_default())
            .finalize(&self.keys)?;
        self.publish_locally(&request).await?;
        Ok(request)
    }

    /// Change the user's profile (kind 0, spec section 4.6), starting from
    /// the newest version stored here, so fields Kremvax doesn't edit,
    /// such as `nip05` or `lud16`, are kept.
    pub async fn set_profile(&self, update: &ProfileUpdate) -> Result<Event> {
        self.check_own_events_fetched()?;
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

    /// The configured relays that haven't taken everything another relay
    /// accepted, in config order. Each sync offers it to them again, for a
    /// week (see [`SyncOptions::give_up_after`]).
    pub fn missed(&self) -> Result<Vec<Missed>> {
        let missed = self.state.missed()?;
        Ok(self
            .relays()
            .into_iter()
            .filter_map(|relay| {
                let posts: Vec<_> = missed.iter().filter(|m| m.relay == relay).collect();
                let last = posts.iter().max_by_key(|m| m.tried_at)?;
                Some(Missed {
                    items: posts.len(),
                    last_error: last.last_error.clone(),
                    relay,
                })
            })
            .collect())
    }

    /// When a program with this home last asked any of its relays what is new,
    /// whether the relay answered or not: this one, or another, such as
    /// `kremvax sync` in a terminal.
    pub fn last_checked(&self) -> Result<Option<Timestamp>> {
        self.state.last_checked(&self.relays())
    }

    /// The remembered sync positions.
    pub fn sync_positions(&self) -> Result<Vec<SyncPosition>> {
        self.state.positions()
    }
}

/// The trees of the threads among `comments` that `keep` picks, given
/// each thread's first post and group, by group. Groups with no thread
/// picked are left out.
fn build_trees(
    comments: &[Event],
    keep: impl Fn(&Event, &GroupName) -> bool,
) -> HashMap<GroupName, Vec<ThreadTree>> {
    let mut roots: HashMap<GroupName, Vec<&Event>> = HashMap::new();
    let mut loose: HashMap<GroupName, Vec<&Event>> = HashMap::new();
    let mut replies: HashMap<EventId, Vec<&Event>> = HashMap::new();
    for event in comments {
        match classify(event) {
            Some(Post::Thread { group }) if keep(event, &group) => {
                roots.entry(group).or_default().push(event);
            }
            Some(Post::LooseReply { group, .. }) => loose.entry(group).or_default().push(event),
            Some(Post::Reply { thread, .. }) => replies.entry(thread).or_default().push(event),
            _ => {}
        }
    }
    roots
        .into_iter()
        .map(|(group, roots)| {
            let trees = roots
                .iter()
                .map(|root| {
                    let theirs = replies.get(&root.id).into_iter().flatten().copied();
                    let strict = loose.get(&group).into_iter().flatten().copied();
                    ThreadTree::build(root, theirs.chain(strict))
                })
                .collect();
            (group, trees)
        })
        .collect()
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

    #[test]
    fn default_relays_past_and_present_are_known_to_be_public() {
        assert!(default_relays().iter().all(is_known_public));
        let public = |url| is_known_public(&RelayUrl::parse(url).unwrap());
        assert!(public("wss://nos.lol"));
        assert!(public("wss://nos.lol/"));
        assert!(public("wss://offchain.pub"));
        assert!(!public("ws://127.0.0.1:7777"));
        assert!(!public("wss://relay.example"));
    }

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
            ..Config::default()
        };
        config.save(&paths.config_file).unwrap();
        let k = Kremvax::init(paths, &[]).await.unwrap();
        assert_eq!(k.relays(), std::slice::from_ref(&local));
    }

    #[tokio::test]
    async fn settings_change_through_a_shared_reference() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::resolve(Some(dir.path())).unwrap();
        assert!(!paths.has_identity());
        let local = RelayUrl::parse("ws://127.0.0.1:7777").unwrap();
        let k = std::sync::Arc::new(
            Kremvax::init(paths.clone(), std::slice::from_ref(&local))
                .await
                .unwrap(),
        );
        assert!(paths.has_identity());
        assert!(k.auto_sync());
        k.set_auto_sync(false).unwrap();
        assert_eq!(k.thread_layout(), ThreadLayout::All);
        k.set_thread_layout(ThreadLayout::Tree).unwrap();
        assert!(!k.include_mine());
        k.set_include_mine(true).unwrap();
        let other = RelayUrl::parse("ws://127.0.0.1:7778").unwrap();
        assert!(k.add_relay(&other).unwrap());
        assert!(!k.add_relay(&other).unwrap());
        assert!(k.remove_relay(&local).unwrap());
        assert!(!k.remove_relay(&local).unwrap());

        let reopened = Kremvax::open(paths).await.unwrap();
        assert!(!reopened.auto_sync());
        assert_eq!(reopened.thread_layout(), ThreadLayout::Tree);
        assert!(reopened.include_mine());
        assert_eq!(reopened.relays(), vec![other]);
    }

    #[tokio::test]
    async fn reply_defaults_quote_the_parent() {
        let dir = tempfile::tempdir().unwrap();
        let k = Kremvax::init(Paths::in_dir(dir.path()), &[]).await.unwrap();
        k.set_profile(&ProfileUpdate {
            name: Some("alice".into()),
            ..ProfileUpdate::default()
        })
        .await
        .unwrap();
        assert_eq!(k.me().await.unwrap().name, "alice");
        let group = GroupName::parse("comp.lang.lisp").unwrap();
        let t = k
            .post_thread(&group, "Macros", "First line\n\nSecond")
            .await
            .unwrap();
        let start = k.reply_defaults(&t.id).await.unwrap();
        assert_eq!(start.subject, "Macros");
        assert_eq!(start.body, "alice wrote:\n> First line\n>\n> Second\n\n");
        assert_eq!(
            k.reply_draft(&t.id).await.unwrap(),
            format!("Subject: Macros\n\n{}", start.body)
        );

        let r = k
            .post_reply(&t.id, Some("Macros, again"), "More")
            .await
            .unwrap();
        assert_eq!(
            k.reply_defaults(&r.id).await.unwrap().subject,
            "Macros, again"
        );

        // A deleted post is not quoted.
        k.delete(&r.id).await.unwrap();
        let start = k.reply_defaults(&r.id).await.unwrap();
        assert_eq!(start.body, "");
    }
}
