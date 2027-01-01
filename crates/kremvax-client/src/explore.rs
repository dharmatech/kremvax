//! Exploring the hierarchy: scan and browse (spec section 3.3).
//!
//! A group exists only through its posts, so to show which groups exist
//! a client must have their posts. A *scan* fetches posts from groups the
//! user doesn't subscribe to and stores them like synced posts; *browse*
//! reads the local store and says, for each group, how active it is.
//!
//! Scanning a prefix such as `comp` asks each relay for:
//!
//! 1. everything under it, by its index tag:
//!    `{"kinds":[1111], "#t":["comp"], "since": T}`;
//! 2. threads in the group `comp` itself, which also finds threads from
//!    clients that write no index tags:
//!    `{"kinds":[1111], "#I":["#comp"], "since": T}`.
//!
//! Scanning everything has no prefix to ask for. It asks for every group
//! rooted at a hashtag, `{"kinds":[1111], "#K":["#"], "since": T}`: every
//! thread, from any client, and replies written in strict NIP-22 style.
//! That has no natural bound, so it takes at most 2,000 posts from each
//! relay, the newest. Kremvax replies point at their thread
//! (`K` is `1111`), so they don't match; to count them, the scan then
//! asks for everything under each top-level name with Kremvax posts under
//! it.
//!
//! In Kremvax a top-level name, one word such as `nostr`, is only a
//! heading. In other Nostr clients it is a hashtag, with posts of its own.
//! No query leaves those out, so a scan receives them and drops them,
//! unless the user follows the group, and Browse never shows them
//! (`docs/design/dotted-groups.md` has why).
//!
//! Positions are kept per relay and filter, as for sync: `t:comp` for the
//! first query, `threads #comp` (shared with sync, since it is the same
//! query) for the second, and `K:#` for the scan of everything.
//!
//! The first time, there is no position. The scan then takes the newest
//! 2,000 posts for the first query and for the third, however old, so that
//! a group nobody has posted to for months is still found. The second goes
//! as far as the first sync of a group does. As sync does, the scan notes
//! how far back that was, and where an older Kremvax made the first scan,
//! which looked back 90 or 30 days, it does this once more.
//!
//! As in sync, threads and parents that new replies point to are fetched by
//! id, and the profiles of people who wrote new posts.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::Duration;

use kremvax_core::{GroupName, Post, classify, index_group};
use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::error::Result;
use crate::reading::Reading;
use crate::state::FROM_THE_START;
use crate::store::group_filter;
use crate::sync::{
    DRIFT_SECS, Found, RelayPass, RelayReport, SyncOptions, back, latest_allowed, threads_key,
};
use crate::traffic::{Errand, Question, Took};
use crate::view::BrowseList;

const DAY: u64 = 24 * 60 * 60;

/// How a scan behaves.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// How long to wait for relays to connect or answer a query.
    pub timeout: Duration,
    /// Most posts the first scan of a prefix takes from one relay, the
    /// newest. Later ones take all that is new.
    pub first_limit: usize,
    /// Most posts a scan of everything takes from one relay, every time.
    pub everything_limit: usize,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            first_limit: 2_000,
            everything_limit: 2_000,
        }
    }
}

impl ScanOptions {
    /// For what a scan does as a sync does.
    fn for_relays(&self) -> SyncOptions {
        SyncOptions {
            timeout: self.timeout,
            ..SyncOptions::default()
        }
    }
}

/// What a scan did.
#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    /// Whether every group rooted at a hashtag was asked for.
    pub everything: bool,
    /// Prefixes scanned by their index tag, in order.
    pub prefixes: Vec<GroupName>,
    /// One entry per configured relay, in config order.
    pub relays: Vec<RelayReport>,
    pub took: Took,
}

impl ScanReport {
    /// Events stored for the first time.
    pub fn new_events(&self) -> usize {
        self.relays.iter().map(|r| r.new).sum()
    }
}

/// Whether a scan keeps posts in `group`, given the groups the user
/// follows. A name with a dot is a group anyone can come across; a
/// top-level name is one only for those who follow it.
pub(crate) fn keeps(group: &GroupName, followed: &HashSet<GroupName>) -> bool {
    !group.is_top_level() || followed.contains(group)
}

/// One query of a scan, with its position key.
struct Query {
    key: String,
    filter: Filter,
    first: FirstTime,
    /// The most posts to take from one relay later on.
    limit: usize,
}

/// What a query takes from a relay the first time.
enum FirstTime {
    /// The newest posts, at most so many.
    Posts(usize),
    /// What the first sync of this group would.
    ThreadsIn(GroupName),
}

impl Query {
    fn under(prefix: &GroupName, opts: &ScanOptions) -> Self {
        Self {
            key: format!("t:{prefix}"),
            filter: Filter::new().kind(Kind::Comment).hashtag(prefix.as_str()),
            first: FirstTime::Posts(opts.first_limit),
            limit: usize::MAX,
        }
    }

    fn threads_in(group: &GroupName) -> Self {
        Self {
            key: threads_key(group),
            filter: group_filter(group),
            first: FirstTime::ThreadsIn(group.clone()),
            limit: usize::MAX,
        }
    }

    fn everything(opts: &ScanOptions) -> Self {
        Self {
            key: "K:#".to_string(),
            filter: Filter::new()
                .kind(Kind::Comment)
                .custom_tag(SingleLetterTag::UPPERCASE_K, "#"),
            first: FirstTime::Posts(opts.everything_limit),
            limit: opts.everything_limit,
        }
    }
}

impl Kremvax {
    /// Scan with the default options.
    pub async fn scan(&self, prefix: Option<&GroupName>) -> Result<ScanReport> {
        self.scan_with(prefix, &ScanOptions::default()).await
    }

    /// Fetch posts under `prefix`, or in every group when `prefix` is
    /// `None`, from every configured relay, and store them, but for those
    /// in a top-level name the user doesn't follow. Publishes nothing: the
    /// outbox waits for the next sync.
    pub async fn scan_with(
        &self,
        prefix: Option<&GroupName>,
        opts: &ScanOptions,
    ) -> Result<ScanReport> {
        let (line, relays) = self.connect(&opts.for_relays()).await?;
        let mut report = ScanReport {
            relays,
            ..ScanReport::default()
        };
        let result = self
            .scan_inner(&line.client, prefix, opts, &mut report)
            .await;
        report.took = self.hang_up(line, Errand::Scan, &mut report.relays).await;
        result.map(|()| report)
    }

    async fn scan_inner(
        &self,
        client: &Client,
        prefix: Option<&GroupName>,
        opts: &ScanOptions,
        report: &mut ScanReport,
    ) -> Result<()> {
        let sync_opts = opts.for_relays();
        let followed: HashSet<GroupName> = self.subscriptions()?.into_iter().collect();
        // Replies stored by earlier scans whose thread had not arrived.
        let orphans = self.orphans(prefix, &followed).await?;
        let mut found = Found::default();
        let mut run = Run {
            kremvax: self,
            client,
            opts: &sync_opts,
            relays: &mut report.relays,
            found: &mut found,
            followed: &followed,
        };
        let prefixes = match prefix {
            Some(p) => {
                let mut queries = vec![Query::under(p, opts)];
                // Not only a waste where the threads would be dropped: the
                // query shares its position with sync, so if the user
                // followed the group later, sync wouldn't ask for them.
                if keeps(p, &followed) {
                    queries.push(Query::threads_in(p));
                }
                run.queries(&queries).await?;
                vec![p.clone()]
            }
            None => {
                report.everything = true;
                run.queries(&[Query::everything(opts)]).await?;
                // Kremvax replies don't match the query above: ask under
                // each top-level name with Kremvax posts under it.
                let tops = self.indexed_tops().await?;
                let queries: Vec<Query> = tops.iter().map(|t| Query::under(t, opts)).collect();
                run.queries(&queries).await?;
                tops
            }
        };
        if !orphans.is_empty() {
            run.missing(&orphans).await?;
        }
        report.prefixes = prefixes;
        self.fetch_profiles(client, &sync_opts, &mut report.relays, found.people)
            .await
    }

    /// Stored replies under `prefix` (or anywhere) whose thread, or for a
    /// strict NIP-22 reply whose parent, is not stored. Not those in a
    /// group whose posts the scan would drop.
    async fn orphans(
        &self,
        prefix: Option<&GroupName>,
        followed: &HashSet<GroupName>,
    ) -> Result<Vec<Event>> {
        let events = self.store.comments().await?;
        let stored: HashSet<EventId> = events.iter().map(|e| e.id).collect();
        Ok(events
            .iter()
            .filter(|e| {
                let (target, group) = match classify(e) {
                    Some(Post::Reply { thread, .. }) => (thread, index_group(e)),
                    Some(Post::LooseReply { parent, group }) => (parent, Some(group)),
                    _ => return false,
                };
                !stored.contains(&target)
                    && match group {
                        Some(g) => keeps(&g, followed) && prefix.is_none_or(|p| g.is_within(p)),
                        None => prefix.is_none(),
                    }
            })
            .cloned()
            .collect())
    }

    /// The top-level names above the groups with Kremvax posts stored.
    async fn indexed_tops(&self) -> Result<Vec<GroupName>> {
        let events = self.store.comments().await?;
        let tops: BTreeSet<GroupName> = kremvax_core::activity(&events, Timestamp::now())
            .into_iter()
            .filter(|(_, a)| a.indexed)
            .map(|(g, _)| g.top())
            .collect();
        Ok(tops.into_iter().collect())
    }

    /// Groups under `prefix` (or every group) with posts stored locally,
    /// and subscribed groups, as trees of names with how active each is.
    /// Posts written in the last `recent_days` days count as recent. Reads
    /// only the local store.
    ///
    /// Muted posts are left out. Posts the reading mode hides are counted
    /// all the same, and also in [`BrowseList::unknown`]: Browse is for
    /// finding groups, and in a new group everyone is unknown.
    ///
    /// A top-level name is only ever a heading here, even one the user
    /// subscribes to: posts in the group of that name, which come from other
    /// Nostr clients, are neither shown nor counted. A group with a dot in
    /// its name is listed when any of its posts carries index tags, which
    /// Kremvax writes, when the user subscribes to it, and when it is a
    /// branch above a group that is listed. With a prefix, the tree is the
    /// prefix's branch, if it has one.
    pub async fn browse(&self, prefix: Option<&GroupName>, recent_days: u64) -> Result<BrowseList> {
        let recent = back(Timestamp::now(), recent_days.saturating_mul(DAY));
        let events = self.store.comments().await?;
        let mutes = self.mutes()?;
        let visible = mutes.visible(&events);
        let mode = self.reading_mode();
        let mut unknown = if mode.hides() {
            let web = self.trust_web().await?;
            Reading::new(mode, self.public_key(), &web, &mutes).hidden_by_group(&visible)
        } else {
            BTreeMap::new()
        };
        let mut activity = kremvax_core::activity(visible, recent);
        let subscribed: BTreeSet<GroupName> = self.subscriptions()?.into_iter().collect();
        for group in &subscribed {
            activity.entry(group.clone()).or_default();
        }
        let listed: BTreeSet<GroupName> = activity
            .iter()
            .filter(|(group, a)| a.indexed || subscribed.contains(group))
            .flat_map(|(group, _)| group.lineage())
            .collect();
        activity.retain(|group, _| {
            !group.is_top_level()
                && listed.contains(group)
                && prefix.is_none_or(|p| group.is_within(p))
        });
        unknown.retain(|group, _| activity.contains_key(group));

        let tree = kremvax_core::hierarchy(activity);
        let groups = match prefix {
            Some(p) => kremvax_core::hierarchy::find(&tree, p)
                .cloned()
                .into_iter()
                .collect(),
            None => tree,
        };
        Ok(BrowseList {
            recent_days,
            groups,
            subscribed,
            mode,
            unknown,
        })
    }
}

/// Running queries on every connected relay.
struct Run<'a> {
    kremvax: &'a Kremvax,
    client: &'a Client,
    opts: &'a SyncOptions,
    relays: &'a mut [RelayReport],
    found: &'a mut Found,
    /// The groups the user follows.
    followed: &'a HashSet<GroupName>,
}

impl Run<'_> {
    async fn queries(&mut self, queries: &[Query]) -> Result<()> {
        for relay_report in self.relays.iter_mut().filter(|r| r.connected) {
            let url = relay_report.url.clone();
            let mut pass = RelayPass {
                kremvax: self.kremvax,
                client: self.client,
                url: &url,
                opts: self.opts,
                report: relay_report,
                found: self.found,
                followed: Some(self.followed),
                group: None,
            };
            for query in queries {
                scan_query(&mut pass, query).await?;
            }
        }
        Ok(())
    }

    /// Ask every connected relay for the threads and parents `replies`
    /// point to, where not stored.
    async fn missing(&mut self, replies: &[Event]) -> Result<()> {
        for relay_report in self.relays.iter_mut().filter(|r| r.connected) {
            let url = relay_report.url.clone();
            let mut pass = RelayPass {
                kremvax: self.kremvax,
                client: self.client,
                url: &url,
                opts: self.opts,
                report: relay_report,
                found: self.found,
                followed: Some(self.followed),
                group: None,
            };
            pass.fetch_missing(replies.to_vec()).await?;
        }
        Ok(())
    }
}

/// Run one query against one relay, from its position, and store what is
/// new. The first time, from the newest back, as far as its limit.
async fn scan_query(pass: &mut RelayPass<'_>, query: &Query) -> Result<()> {
    let state = &pass.kremvax.state;
    let position = state.position(pass.url, &query.key)?;
    if let Some(newest) = position {
        let new = query.filter.clone().since(back(newest, DRIFT_SECS));
        if let Some((newest, _)) = scan_page(pass, new, query.limit).await? {
            state.advance_position(pass.url, &query.key, newest)?;
        }
    }
    if position.is_some() && state.reached(pass.url, &query.key)?.is_some() {
        return Ok(());
    }
    let first_limit = match &query.first {
        FirstTime::Posts(limit) => *limit,
        FirstTime::ThreadsIn(group) => {
            let recent = position.is_none().then(|| pass.recent());
            let new = pass.look_back(group, None, recent, &HashSet::new()).await?;
            return pass.fetch_missing(new).await;
        }
    };
    // Posts dated far ahead are dropped, and mustn't take the places of the
    // others.
    let all = query.filter.clone().until(latest_allowed());
    if let Some((newest, oldest)) = scan_page(pass, all, first_limit).await? {
        if position.is_none() {
            state.advance_position(pass.url, &query.key, newest)?;
        }
        state.set_reached(pass.url, &query.key, oldest)?;
    }
    Ok(())
}

/// Ask for at most `limit` posts, and store them. Returns the newest and the
/// oldest `created_at` that this covers, unless the relay sent nothing or
/// didn't finish: the oldest is [`FROM_THE_START`] when there was no more.
async fn scan_page(
    pass: &mut RelayPass<'_>,
    filter: Filter,
    limit: usize,
) -> Result<Option<(Timestamp, Timestamp)>> {
    let question = Question::of(&filter);
    let (events, complete, capped) = pass.fetch_up_to(filter, limit).await;
    pass.report.capped |= capped;
    let oldest = events.iter().map(|e| e.created_at).min();
    // Whether a reply is kept depends on the group of its thread, so its
    // thread comes first: from among these events, or fetched by id.
    let (replies, others): (Vec<Event>, Vec<Event>) = events
        .into_iter()
        .partition(|e| matches!(classify(e), Some(Post::Reply { .. })));
    let others = pass.accept(others).await?;
    pass.fetch_missing(others.new_events).await?;
    pass.fetch_missing(replies.clone()).await?;
    // Threads were asked for by id since.
    let replies = pass.accept_from(question, replies).await?;
    let newest = others.newest.max(replies.newest).filter(|_| complete);
    Ok(newest.map(|newest| {
        let oldest = oldest.filter(|_| capped).unwrap_or(FROM_THE_START);
        (newest, oldest)
    }))
}
