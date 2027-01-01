//! Sync: send the outbox, and what a relay missed earlier, then fetch
//! what is new (spec sections 6 and 7).
//!
//! For each configured relay and each subscribed group, sync asks for:
//!
//! 1. new threads: `{"kinds":[1111], "#I":["#group"], "since": T}`;
//! 2. replies to every known thread in the group:
//!    `{"kinds":[1111], "#E":[...], "since": T}`, 200 ids per filter;
//! 3. reactions to the group's posts, likes among them:
//!    `{"kinds":[7], "#e":[...], "since": T}`, 200 ids per filter, and at
//!    most [`MAX_REACTIONS`] for each: anyone can like a post with a
//!    thousand keys. When there are more, the newest are kept, and sync
//!    asks again for those of the people the user trusts
//!    (`"authors":[...]`), so a flood can't crowd them out;
//! 4. deletion requests for the group's posts, and for the reactions to
//!    them: `{"kinds":[5], "#e":[...], "since": T}`, 200 ids per filter.
//!
//! Then, whatever the user subscribes to, it asks each relay for replies
//! to them: Kremvax replies tag the author of the post they answer (`p`)
//! and the author of the thread (`P`), so
//! `{"kinds":[1111], "#p":[me], "since": T}` and
//! `{"kinds":[1111], "#P":[me], "since": T}` bring replies to the user's
//! posts, and every new post in a thread they started, in any group. Two
//! queries per relay, however many groups there are. The posts they answer
//! are fetched too, where not stored (a post the user wrote elsewhere).
//!
//! Then it asks for reactions to the user's own posts in groups they don't
//! subscribe to, by the ids of the posts, as in 3, and for deletion
//! requests for those reactions. (By the `p` tag, reactions to the user's
//! notes in other clients would come too.) Someone who only posts in
//! groups they subscribe to costs no query here.
//!
//! `T` is the newest `created_at` seen from that relay for that filter,
//! minus 10 minutes for clock drift. The first ask for replies to the user
//! looks back 30 days.
//!
//! The first sync of a group has no `T`. It asks for everything from the
//! last 30 days, so that a flood of new threads doesn't hide the others, and
//! for at least the newest [`THREADS_AT_ONCE`] threads, however old, so that
//! a quiet group isn't empty. Kremvax remembers how far back each relay has
//! been asked ([`State::reached`](crate::state::State::reached)), so the
//! user can ask for the next ones ([`Kremvax::older_threads`]). A group
//! followed with a Kremvax that didn't, and looked back 30 days instead, is
//! asked about in the same way, once.
//!
//! A thread the relay has never been asked about (for example, one first
//! seen on another relay) is asked about from its own `created_at`, so older
//! replies on this relay are not missed.
//!
//! Positions only move when the relay answered completely (sent EOSE before
//! the timeout), so a slow relay is asked again next time. So is one that
//! refuses a question or hangs up in the middle of an answer. A relay that
//! hung up, or asked Kremvax to slow down, is asked nothing more until the
//! next sync.
//!
//! Relays cap how many events one request returns, at sizes they choose
//! and do not always announce; some answer a `limit` above their cap with
//! far fewer events (khatru's stores send a quarter of their cap). Each
//! request asks for at most 500 events. A response of 20 or more may have
//! been cut short, so sync asks again for events at or before the oldest
//! one received, until a response comes back smaller.
//!
//! Afterwards, sync fetches threads and parents that new replies point to
//! but that are not stored. Then it fetches the user's own profile and
//! trust list, which may have changed elsewhere: after a key is imported,
//! the first relay to answer both lets the user change them (see
//! [`Kremvax::import`]), and the trust list found is taken on. Then it
//! fetches the trust lists that trust
//! spreads through (Phase 3 design, section 8, step 3), a hop at a time:
//! the lists of everyone within the trust depth minus one hop, so at
//! depth 2 the lists of the people the user trusts. Last, it fetches the
//! profiles of people who wrote new posts or are mentioned in them, of
//! everyone trusted, and of the people the user chose not to trust.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures::future::join_all;
use kremvax_core::{GroupName, Post, classify, liked, reaction_target};
use nostr_sdk::prelude::*;

use crate::asked::{CheckQuestion, DAY_SECS, Rule, Turn, What};
use crate::error::{Error, Result};
use crate::explore::keeps;
use crate::progress::{Asked, InGroup, Listener, Step};
use crate::replies::root_of;
use crate::state::FROM_THE_START;
use crate::store::{
    CHUNK, deletions_filter, group_filter, profiles_filter, reactions_filter, replies_filter,
    tagged_filter,
};
use crate::traffic::{Errand, Line, Question, Took, Traffic};
use crate::trust;
use crate::view::LikedPost;
use crate::{Kremvax, text};

/// Margin for authors' clocks (spec section 7).
pub const DRIFT_SECS: u64 = 10 * 60;
/// How long [`Kremvax::send`] waits for a relay to connect, and to take a
/// post: long enough for most, and short enough to wait for.
pub const SEND_WAIT: Duration = Duration::from_secs(3);
/// Events dated further ahead than this are ignored (spec section 5.1).
pub const MAX_FUTURE_SECS: u64 = 15 * 60;
/// How many times to follow missing threads and parents.
const MISSING_ROUNDS: usize = 5;
/// The `limit` Kremvax puts on every request.
pub const PAGE_LIMIT: usize = 500;
/// A response this large may have been cut short by the relay's own cap,
/// so sync asks for the events before it. Small enough to catch the caps
/// relays use in practice; large enough that an ordinary sync, which gets
/// a few new events per filter, needs no extra request.
pub const PAGE_CHECK: usize = 20;
/// [`SyncOptions::max_reactions`], unless set: more than people make
/// between syncs, and little enough to fetch when it is a flood.
pub const MAX_REACTIONS: usize = 2_000;
/// [`SyncOptions::max_checked`], unless set: a page, and far more than is
/// written between two checks, unless it is a flood.
pub const MAX_CHECKED: usize = PAGE_LIMIT;
/// [`SyncOptions::threads_at_once`], unless set.
pub const THREADS_AT_ONCE: usize = 100;
/// Most posts taken from one relay while looking for that many threads.
/// Replies in strict NIP-22 style come with them, and in places other
/// clients use there may be many.
const POSTS_AT_ONCE: usize = 500;
/// Most events taken in answer to one request, whatever its `limit`:
/// nostr-sdk's own default.
const MAX_ANSWER: usize = 10_000;
/// How many messages of a relay can wait to be read. If more do, nostr-sdk ends
/// the answers as if they were complete. An item is two messages, so the
/// eight pages a check may bring at once are 8,000.
const ROOM: usize = 16_384;
/// Most pages fetched for one filter in one sync.
const MAX_PAGES: usize = 200;

/// How sync behaves.
#[derive(Debug, Clone)]
pub struct SyncOptions {
    /// How long to wait for relays to connect, answer a query, or accept
    /// a post.
    pub timeout: Duration,
    /// How many threads of a group to take from one relay when it is first
    /// asked about the group, and each time the user asks for older ones.
    /// The newest come first. The first time, all of those within
    /// `first_window` come, however many.
    pub threads_at_once: usize,
    /// How far back the first ask for replies to the user looks, and the
    /// first ask about a group at the least.
    pub first_window: Duration,
    /// The most reactions to take from one relay for up to 200 posts, not
    /// counting those of the user and the people they trust.
    pub max_reactions: usize,
    /// The most items a short check takes from one relay for one of its
    /// questions: the newest.
    pub max_checked: usize,
    /// How long to leave a relay alone with a post it refused, or didn't
    /// answer about, when another relay has it.
    pub ask_again_after: Duration,
    /// How long to go on offering a post to a relay that hasn't taken it,
    /// from when another relay did.
    pub give_up_after: Duration,
    /// How long ago a relay may have answered about a group in full before
    /// [`Kremvax::catch_up_with`] asks it again. Not more than a day, which is
    /// how far short checks look back. Zero asks every relay about
    /// everything.
    pub whole_after: Duration,
    /// Whether the user didn't ask for the sync: a timer started it, or it
    /// follows something they did, such as a like. Then a relay that didn't
    /// answer something in full is left alone with that for an hour.
    pub by_timer: bool,
    /// Who hears of each step while the sync runs.
    pub progress: Listener,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            threads_at_once: THREADS_AT_ONCE,
            first_window: Duration::from_secs(30 * 24 * 60 * 60),
            max_reactions: MAX_REACTIONS,
            max_checked: MAX_CHECKED,
            ask_again_after: Duration::from_secs(24 * 60 * 60),
            give_up_after: Duration::from_secs(7 * 24 * 60 * 60),
            whole_after: Duration::from_secs(DAY_SECS),
            by_timer: false,
            progress: Listener::default(),
        }
    }
}

/// What a sync did.
#[derive(Debug, Clone, Default)]
pub struct SyncReport {
    /// Outbox posts accepted by at least one relay.
    pub sent: Vec<EventId>,
    /// Outbox posts no relay accepted, with the reason. They stay queued.
    pub unsent: Vec<(EventId, String)>,
    /// The groups asked about: those subscribed to when the sync started,
    /// in name order. Empty when there are none, so only replies to the
    /// user were fetched.
    pub groups: Vec<GroupName>,
    /// Replies to the user stored for the first time, newest first: those
    /// [`Kremvax::replies_to_you`] lists, so not the user's own posts, nor
    /// those muted or hidden by the reading mode, and not those that only
    /// mention the user.
    pub replies: Vec<EventId>,
    /// Posts stored for the first time that only mention the user
    /// ([`ReplyToYou::only_mentions`](crate::ReplyToYou::only_mentions)),
    /// newest first. A reply to the user that also mentions them is in
    /// `replies`.
    pub mentions: Vec<EventId>,
    /// How many posts this sync brought that there are to read: those
    /// [`Kremvax::groups`] counts as unread, and those in `replies` and
    /// `mentions`, which may be in other groups. Unlike
    /// [`SyncReport::new_events`], likes, profiles and deletion requests
    /// don't count.
    pub new_posts: usize,
    /// The user's posts that likes this sync stored are news of, the one
    /// with the latest like first, as [`Kremvax::likes_of_you`] lists
    /// them. [`LikedPost::new`] and [`LikedPost::new_people`] go by those
    /// likes alone.
    pub likes: Vec<LikedPost>,
    /// One entry per configured relay, in config order.
    pub relays: Vec<RelayReport>,
    pub took: Took,
}

impl SyncReport {
    /// Events stored for the first time.
    pub fn new_events(&self) -> usize {
        self.relays.iter().map(|r| r.new).sum()
    }

    /// The new likes of the user's posts in a sentence, if there are any:
    /// `nooga and 2 others liked your post.`
    pub fn news_of_likes(&self) -> Option<String> {
        match self.likes.as_slice() {
            [] => None,
            [post] => {
                let who = post.who_new();
                let who = match who.as_str() {
                    "someone" => "Someone",
                    who => who,
                };
                Some(format!("{who} liked your post."))
            }
            posts => Some(format!("{} of your posts have new likes.", posts.len())),
        }
    }
}

/// What a sync did with one relay.
#[derive(Debug, Clone)]
pub struct RelayReport {
    pub url: RelayUrl,
    pub connected: bool,
    /// The user's posts this relay accepted, from the outbox or because it
    /// had missed them.
    pub accepted: usize,
    /// Valid events received (signature checked, not dated in the future).
    pub received: usize,
    /// Events stored for the first time.
    pub new: usize,
    /// Kremvax events already stored (from an earlier sync or another relay).
    pub duplicates: usize,
    /// Events dropped: a bad signature, a date too far ahead, or not what
    /// was asked for.
    pub invalid: usize,
    /// Queries that failed, were refused or did not finish in time.
    pub problems: Vec<String>,
    /// The relay hung up or asked Kremvax to slow down, so it was asked
    /// nothing more. The reason is in `problems`.
    pub cut_short: bool,
    /// Questions whose answer was cut off, or didn't come in time, so that
    /// asking again may bring it. Not those the relay refused.
    pub interrupted: usize,
    /// Questions not answered in full, for whatever reason: those, the ones
    /// the relay refused, and the ones left out after that.
    pub incomplete: usize,
    /// A scan of every group stopped at its limit, leaving older posts out.
    pub capped: bool,
    /// How many groups it was asked about in full.
    pub whole: usize,
    /// Of the items stored for the first time, those that only came by asking
    /// in full: what the short checks since the last time had missed. Not
    /// those that came the first time it was asked about a group.
    pub only_whole: usize,
    /// What it is still to be asked about in full, if anything, because it
    /// refused, hung up or was too slow.
    pub waiting: Option<Waiting>,
    /// What went by: questions, answers and posts sent, in bytes and time.
    pub traffic: Traffic,
}

impl RelayReport {
    pub(crate) fn new(url: RelayUrl, connected: bool) -> Self {
        Self {
            url,
            connected,
            accepted: 0,
            received: 0,
            new: 0,
            duplicates: 0,
            invalid: 0,
            problems: Vec::new(),
            cut_short: false,
            interrupted: 0,
            incomplete: 0,
            capped: false,
            whole: 0,
            only_whole: 0,
            waiting: None,
            traffic: Traffic::default(),
        }
    }

    /// Add what one of several questions asked at once has noted. Returns the
    /// traffic it noted, which is counted for all of them together.
    pub(crate) fn take_in(&mut self, notes: RelayReport) -> Traffic {
        self.invalid += notes.invalid;
        self.cut_short |= notes.cut_short;
        self.interrupted += notes.interrupted;
        self.incomplete += notes.incomplete;
        for problem in notes.problems {
            if !self.problems.contains(&problem) {
                self.problems.push(problem);
            }
        }
        notes.traffic
    }
}

/// What a relay is still to be asked about in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// How many groups.
    pub groups: usize,
    /// Replies to the user, their profile and trust list, and likes of their
    /// posts in groups they don't follow.
    pub you: bool,
    /// The profiles and trust lists of the people the user trusts.
    pub people: bool,
    /// Until when syncs that a timer starts leave the relay alone with all
    /// of that. `None` if the next one asks. One that the user starts always
    /// does.
    pub until: Option<Timestamp>,
}

/// What a sync asks for.
#[derive(Debug, Clone, Copy)]
enum Scope {
    /// Everything in full.
    Whole,
    /// What is new since the last check.
    Check,
    /// That, and then in full what is due.
    CatchUp,
}

/// How a relay's answer to a question ended.
enum End {
    /// The relay said that this was all.
    Complete,
    TimedOut,
    /// The relay refused to answer, for this reason.
    Refused(String),
    /// The connection was lost, perhaps before the question was `asked`.
    HungUp {
        asked: bool,
    },
}

/// Ask one relay for what `filter` matches: the events it sent, and whether
/// they are all it has.
///
/// `Client::fetch_events` doesn't tell. It returns the events that came, and
/// only logs that the relay refused, so a refusal, and a relay that hangs up
/// after the first few events, look like complete answers.
async fn ask(
    client: &Client,
    url: &RelayUrl,
    filter: &Filter,
    timeout: Duration,
) -> Result<(BTreeSet<Event>, End), nostr_sdk::error::Error> {
    let mut events = BTreeSet::new();
    let relay = client.relay(url).await?;
    let connected = || relay.as_ref().is_some_and(|r| r.status().is_connected());
    // nostr-sdk would connect again after a while, and ask then.
    if !connected() {
        return Ok((events, End::HungUp { asked: false }));
    }
    let started = Instant::now();
    let mut answer = client
        .stream_events(ReqTarget::single(url, [filter.clone()]))
        .timeout(timeout)
        .await?;
    let mut failure = None;
    while let Some((_, item)) = answer.next().await {
        match item {
            Ok(event) => {
                if events.len() >= MAX_ANSWER && !events.contains(&event) {
                    return Err(nostr_sdk::error::Error::other("too many fetched events"));
                }
                events.insert(event);
            }
            Err(e) => failure = Some(e),
        }
    }
    let end = match failure {
        Some(e) if e.kind() == ErrorKind::Rejected => End::Refused(e.to_string()),
        _ if !connected() => End::HungUp { asked: true },
        Some(e) => return Err(e),
        // A timeout ends the answer without an error.
        None if started.elapsed() >= timeout => End::TimedOut,
        None => End::Complete,
    };
    Ok((events, end))
}

/// The newest profile `relays` have for `pubkey`, without an identity or
/// a store: to show whose key the user is about to import. `Ok(None)` if
/// a relay answered that it has none; an error if no relay could be reached
/// or none answered.
pub async fn lookup_profile(
    relays: &[RelayUrl],
    pubkey: PublicKey,
    timeout: Duration,
) -> Result<Option<Metadata>> {
    if relays.is_empty() {
        return Err(Error::NoRelays);
    }
    let client = Client::default();
    for url in relays {
        client.add_relay(url.clone()).await?;
    }
    let attempt = client.try_connect().timeout(timeout).await;
    if attempt.success.is_empty() {
        client.shutdown().await;
        return Err(Error::Relay("could not reach any of the relays".into()));
    }
    // Each relay that connected on its own, as sync does, so one that
    // didn't can't hold up or fail the others.
    let filter = profiles_filter(&[pubkey]);
    let mut events = Vec::new();
    let mut last_error = None;
    let mut answered = false;
    for url in attempt.success.keys() {
        match ask(&client, url, &filter, timeout).await {
            Ok((found, end)) => {
                events.extend(found);
                let why = match end {
                    End::Complete => {
                        answered = true;
                        continue;
                    }
                    End::TimedOut => "no answer in time".to_string(),
                    End::Refused(why) => why,
                    End::HungUp { .. } => "the connection was lost".to_string(),
                };
                last_error = Some(Error::Relay(why));
            }
            Err(e) => last_error = Some(e.into()),
        }
    }
    client.shutdown().await;
    if let (false, true, Some(e)) = (answered, events.is_empty(), last_error) {
        return Err(e);
    }
    Ok(events
        .into_iter()
        .filter(|e| e.verify().is_ok() && filter.match_event(e, MatchEventOptions::new()))
        .max_by_key(|e| e.created_at)
        .and_then(|e| Metadata::from_json(&e.content).ok()))
}

impl Kremvax {
    /// Sync with the default options.
    pub async fn sync(&self) -> Result<SyncReport> {
        self.sync_with(&SyncOptions::default()).await
    }

    /// Send the outbox to every configured relay, then ask each of them about
    /// every subscribed group in full, and for replies to the user in any
    /// group: a whole sync. [`Kremvax::catch_up`] finds what is new in much
    /// less time.
    pub async fn sync_with(&self, opts: &SyncOptions) -> Result<SyncReport> {
        self.sync_for(Scope::Whole, opts).await
    }

    /// [`Kremvax::catch_up_with`] the default options.
    pub async fn catch_up(&self) -> Result<SyncReport> {
        self.catch_up_with(&SyncOptions::default()).await
    }

    /// Send the outbox, then ask every relay what is new since the last time
    /// (a short check), and then in full about whatever it wasn't asked about
    /// in full for [`SyncOptions::whole_after`]. With nothing new and nothing
    /// due, that is eight small questions, however much is stored here
    /// (`docs/design/short-check.md`).
    pub async fn catch_up_with(&self, opts: &SyncOptions) -> Result<SyncReport> {
        self.sync_for(Scope::CatchUp, opts).await
    }

    /// The short check alone: what is due stays due. It is quick, and doesn't
    /// find everything.
    pub async fn short_check_with(&self, opts: &SyncOptions) -> Result<SyncReport> {
        self.sync_for(Scope::Check, opts).await
    }

    async fn sync_for(&self, scope: Scope, opts: &SyncOptions) -> Result<SyncReport> {
        let (line, relays) = self.connect(opts).await?;
        let mut report = SyncReport {
            relays,
            ..SyncReport::default()
        };
        let result = self
            .sync_inner(scope, &line.client, opts, &mut report)
            .await;
        report.took = self.hang_up(line, Errand::Sync, &mut report.relays).await;
        result.map(|()| report)
    }

    /// Send what waits in the outbox, to every relay that can be reached within
    /// [`SEND_WAIT`], and ask nothing. For a program that is run for each
    /// post: one that waits for the next sync reaches the relays late, when
    /// the checks of others have gone past its date.
    pub async fn send(&self) -> Result<SyncReport> {
        let opts = SyncOptions {
            timeout: SEND_WAIT,
            ..SyncOptions::default()
        };
        self.send_with(&opts).await
    }

    /// [`Kremvax::send`] with other options. The report is that of a sync that
    /// fetched nothing. What no relay took stays in the outbox, and a relay
    /// that missed something is offered it at later syncs.
    pub async fn send_with(&self, opts: &SyncOptions) -> Result<SyncReport> {
        let (line, relays) = self.connect(opts).await?;
        let mut report = SyncReport {
            relays,
            ..SyncReport::default()
        };
        let result = self.send_outbox(&line.client, opts, &mut report).await;
        report.took = self.hang_up(line, Errand::Send, &mut report.relays).await;
        result.map(|()| report)
    }

    /// Connect to every configured relay, with one report per relay in
    /// config order saying whether it worked. [`Kremvax::hang_up`] ends it.
    pub(crate) async fn connect(&self, opts: &SyncOptions) -> Result<(Line, Vec<RelayReport>)> {
        let relays = self.relays();
        if relays.is_empty() {
            return Err(Error::NoRelays);
        }
        let started = Instant::now();
        let client = Client::default();
        for url in &relays {
            client
                .add_relay(url.clone())
                .notification_channel_size(ROOM)
                .await?;
        }
        // One attempt per relay, side by side: an unreachable relay fails at
        // once instead of holding everything up. A relay listed twice has
        // one connection.
        let distinct: HashSet<&RelayUrl> = relays.iter().collect();
        let attempts = distinct.into_iter().map(async |url| {
            opts.progress.tell(url, || Step::Connecting);
            let outcome = client.try_connect_relay(url, opts.timeout).await;
            let problem = outcome.err().map(|why| format!("could not connect: {why}"));
            opts.progress.tell(url, || Step::Connected {
                took: started.elapsed(),
                problem: problem.clone(),
            });
            (url, problem)
        });
        let problems: HashMap<_, _> = join_all(attempts).await.into_iter().collect();
        let connecting = started.elapsed();
        let mut reports = Vec::with_capacity(relays.len());
        for url in &relays {
            let problem = &problems[url];
            let mut report = RelayReport::new(url.clone(), problem.is_none());
            report.problems.extend(problem.clone());
            if let Some(relay) = client.relay(url).await? {
                report.traffic.watch(relay.stats().clone());
            }
            reports.push(report);
        }
        let line = Line {
            client,
            started,
            connecting,
        };
        Ok((line, reports))
    }

    async fn sync_inner(
        &self,
        scope: Scope,
        client: &Client,
        opts: &SyncOptions,
        report: &mut SyncReport,
    ) -> Result<()> {
        // What a relay missed is older than what is in the outbox, so it
        // goes first: a thread before the replies to it.
        self.send_missed(client, opts, report).await?;
        self.send_outbox(client, opts, report).await?;

        report.groups = self.state.subscriptions()?;
        let mut found = Found::default();
        let now = Timestamp::now();
        let rule = Rule {
            now,
            after_secs: match scope {
                Scope::Whole => 0,
                _ => opts.whole_after.as_secs(),
            },
            by_timer: opts.by_timer && !matches!(scope, Scope::Whole),
        };
        let checked = match scope {
            Scope::Whole => {
                // The next check goes on from here.
                for relay in report.relays.iter().filter(|r| r.connected) {
                    self.begin_checks(&relay.url, &CheckQuestion::ALL, now)?;
                }
                HashMap::new()
            }
            Scope::Check | Scope::CatchUp => {
                let (groups, relays) = (&report.groups, &mut report.relays);
                let next = matches!(scope, Scope::CatchUp).then_some(rule);
                self.check(client, opts, groups, relays, &mut found, next)
                    .await?
            }
        };
        if !matches!(scope, Scope::Check) {
            self.ask_in_full(client, opts, report, &mut found, rule)
                .await?;
        }
        let everyone = !matches!(scope, Scope::Check);
        let authors = std::mem::take(&mut found.people);
        self.fetch_people(
            client,
            opts,
            &mut report.relays,
            rule,
            everyone,
            &checked,
            authors,
        )
        .await?;
        self.note_waiting(&mut report.relays, rule)?;
        // Last, once the trust lists that decide what the reading mode
        // shows are in.
        let (mentions, replies): (Vec<_>, Vec<_>) = self
            .replies_to_you()
            .await?
            .replies
            .into_iter()
            .filter(|r| found.posts.contains(&r.id))
            .partition(|r| r.only_mentions());
        if !found.posts.is_empty() {
            let mut to_read = self.to_read(&found.posts).await?;
            let to_you = replies.iter().chain(&mentions).filter(|r| r.unread);
            to_read.extend(to_you.map(|r| r.id));
            report.new_posts = to_read.len();
        }
        report.replies = replies.iter().map(|r| r.id).collect();
        report.mentions = mentions.iter().map(|r| r.id).collect();
        report.likes = self.news_of_likes(&found.likes).await?;
        Ok(())
    }

    /// The user's posts that are not in any of `groups`, with when they
    /// were written, but for those the user deleted.
    async fn own_posts_outside(&self, groups: &[GroupName]) -> Result<Vec<(EventId, Timestamp)>> {
        let me = self.public_key();
        let comments = self.store.comments().await?;
        let by_id: HashMap<EventId, &Event> = comments.iter().map(|e| (e.id, e)).collect();
        let inside = |post: &Event| {
            let group = match classify(post) {
                Some(Post::LooseReply { group, .. }) => Some(group),
                _ => root_of(post, &by_id).and_then(|root| match classify(root) {
                    Some(Post::Thread { group }) => Some(group),
                    _ => None,
                }),
            };
            group.is_some_and(|g| groups.contains(&g))
        };
        let mut posts: Vec<(EventId, Timestamp)> = comments
            .iter()
            .filter(|e| e.pubkey == me && !inside(e))
            .map(|e| (e.id, e.created_at))
            .collect();
        if !posts.is_empty() {
            let deleted = self.store.deletion_requests().await?;
            posts.retain(|(id, _)| !deleted.contains(&(me, *id)));
        }
        Ok(posts)
    }

    /// Fetch the user's own profile and trust list from the connected relays
    /// that `which` picks. If they were still to be fetched (after an import)
    /// and a relay answered both queries in full, take on the trust list
    /// found and allow changes from now on. Returns the relays that did.
    pub(crate) async fn fetch_own_events(
        &self,
        client: &Client,
        opts: &SyncOptions,
        relays: &mut [RelayReport],
        which: impl Fn(&RelayUrl) -> bool,
    ) -> Result<HashSet<RelayUrl>> {
        let me = [self.public_key()];
        let filters = [profiles_filter(&me), trust::trust_list_filter(&me)];
        let mut answered = HashSet::new();
        let mut ignored = Found::default();
        let asked = relays.iter_mut().filter(|r| r.connected && which(&r.url));
        for relay_report in asked {
            let url = relay_report.url.clone();
            let mut pass = RelayPass::new(self, client, &url, opts, relay_report, &mut ignored);
            let mut complete = true;
            for filter in &filters {
                let (events, finished) = pass.fetch(filter.clone()).await;
                complete &= finished;
                pass.accept(events).await?;
            }
            if complete {
                answered.insert(url);
            }
        }
        if !answered.is_empty() && self.state.own_events_unfetched()? {
            self.take_on_own_trust_list().await?;
            self.state.set_own_events_unfetched(false)?;
        }
        Ok(answered)
    }

    /// Fetch the profiles of `authors` from every connected relay.
    pub(crate) async fn fetch_profiles(
        &self,
        client: &Client,
        opts: &SyncOptions,
        relays: &mut [RelayReport],
        authors: HashSet<PublicKey>,
    ) -> Result<()> {
        let authors: Vec<PublicKey> = authors.into_iter().collect();
        let filters = authors.chunks(CHUNK).map(profiles_filter).collect();
        self.fetch_everywhere(client, opts, relays, filters).await
    }

    /// Fetch what `filters` match from every connected relay, and store it.
    async fn fetch_everywhere(
        &self,
        client: &Client,
        opts: &SyncOptions,
        relays: &mut [RelayReport],
        filters: Vec<Filter>,
    ) -> Result<()> {
        self.fetch_all(client, opts, relays, filters, &mut Found::default())
            .await
    }

    /// [`Kremvax::fetch_everywhere`], adding what is new to `found`.
    pub(crate) async fn fetch_all(
        &self,
        client: &Client,
        opts: &SyncOptions,
        relays: &mut [RelayReport],
        filters: Vec<Filter>,
        found: &mut Found,
    ) -> Result<()> {
        if filters.is_empty() {
            return Ok(());
        }
        for relay_report in relays.iter_mut().filter(|r| r.connected) {
            let url = relay_report.url.clone();
            let mut pass = RelayPass::new(self, client, &url, opts, relay_report, &mut *found);
            for filter in &filters {
                let (events, _) = pass.fetch(filter.clone()).await;
                pass.accept(events).await?;
            }
        }
        Ok(())
    }

    /// Offer each connected relay the posts it missed: those another relay
    /// accepted at an earlier sync and it didn't, because it couldn't be
    /// reached or refused them.
    ///
    /// Relays are asked gently. One that fails to take a post is left
    /// alone until the next sync, and not offered that post again until
    /// [`SyncOptions::ask_again_after`] has passed.
    async fn send_missed(
        &self,
        client: &Client,
        opts: &SyncOptions,
        report: &mut SyncReport,
    ) -> Result<()> {
        let missed = self.state.missed()?;
        if missed.is_empty() {
            return Ok(());
        }
        // Not what the user has deleted since, here or in another client.
        // The store has only the newest profile and trust list.
        let mut events: HashMap<EventId, Event> = HashMap::new();
        for post in &missed {
            if !events.contains_key(&post.id)
                && let Some(event) = self.store.event(&post.id).await?
            {
                events.insert(post.id, event);
            }
        }
        let deleted = self
            .deleted_among(&events.values().collect::<Vec<_>>())
            .await?;
        events.retain(|id, _| !deleted.contains(id));

        let now = Timestamp::now();
        let asked_before = back(now, opts.ask_again_after.as_secs());
        let mut failed: HashSet<RelayUrl> = HashSet::new();
        for post in missed {
            let relay = report.relays.iter_mut().find(|r| r.url == post.relay);
            let (Some(relay), Some(event)) = (relay, events.get(&post.id)) else {
                self.state.forget_missed(&post.relay, &post.id)?;
                continue;
            };
            if !relay.connected
                || failed.contains(&relay.url)
                || post.tried_at.is_some_and(|at| at > asked_before)
            {
                continue;
            }
            opts.progress.tell(&relay.url, || Step::Offering);
            let started = Instant::now();
            let outcome = client
                .send_event(event)
                .to([&relay.url])
                .ok_timeout(opts.timeout)
                .await;
            let accepted = matches!(&outcome, Ok(o) if o.success.contains_key(&relay.url));
            let took = started.elapsed();
            relay.traffic.offered(accepted, took, false);
            let why = match outcome {
                Ok(_) if accepted => None,
                Ok(output) => Some(why_not(&output.failed, &relay.url)),
                Err(e) => Some(e.to_string()),
            };
            opts.progress.tell(&relay.url, || Step::Offered {
                took,
                problem: why.clone(),
            });
            let Some(why) = why else {
                relay.accepted += 1;
                self.state.forget_missed(&relay.url, &post.id)?;
                continue;
            };
            self.state.missed_again(&relay.url, &post.id, &why)?;
            failed.insert(relay.url.clone());
        }
        // Last, so that after a long time without a sync, each relay is
        // offered what it missed once more.
        self.state
            .forget_missed_before(back(now, opts.give_up_after.as_secs()))
    }

    /// Send every queued post to every configured relay. A post counts as
    /// sent once one relay accepts it; otherwise it stays queued. The
    /// relays that didn't accept it are noted, for
    /// [`Kremvax::send_missed`] at later syncs.
    async fn send_outbox(
        &self,
        client: &Client,
        opts: &SyncOptions,
        report: &mut SyncReport,
    ) -> Result<()> {
        let connected: Vec<RelayUrl> = report
            .relays
            .iter()
            .filter(|r| r.connected)
            .map(|r| r.url.clone())
            .collect();
        for entry in self.state.outbox()? {
            let id = entry.event.id;
            for url in &connected {
                opts.progress.tell(url, || Step::Offering);
            }
            let started = Instant::now();
            let outcome = if connected.is_empty() {
                Ok(Output::new(id))
            } else {
                client
                    .send_event(&entry.event)
                    .to(connected.iter())
                    .ok_timeout(opts.timeout)
                    .await
            };
            // All of them were offered it at once, so each has the time the
            // slowest took.
            let waited = started.elapsed();
            let offered = report.relays.iter_mut().filter(|r| r.connected);
            for (ix, relay) in offered.enumerate() {
                let accepted = matches!(&outcome, Ok(o) if o.success.contains_key(&relay.url));
                relay.traffic.offered(accepted, waited, ix > 0);
                opts.progress.tell(&relay.url, || Step::Offered {
                    took: waited,
                    problem: match &outcome {
                        Ok(_) if accepted => None,
                        Ok(output) => Some(why_not(&output.failed, &relay.url)),
                        Err(e) => Some(e.to_string()),
                    },
                });
            }
            let reason = match outcome {
                Ok(output) if !output.success.is_empty() => {
                    let mut missed = Vec::new();
                    for relay in &mut report.relays {
                        if output.success.contains_key(&relay.url) {
                            relay.accepted += 1;
                        } else {
                            let why = relay.connected.then(|| why_not(&output.failed, &relay.url));
                            missed.push((relay.url.clone(), why));
                        }
                    }
                    self.state.sent(&id, &missed)?;
                    report.sent.push(id);
                    continue;
                }
                Ok(output) => describe_failures(&output.failed),
                Err(e) => e.to_string(),
            };
            self.state.send_failed(&id, &reason)?;
            report.unsent.push((id, reason));
        }
        Ok(())
    }
}

/// Why `relay`, which was asked, didn't accept a post.
fn why_not(failed: &HashMap<RelayUrl, String>, relay: &RelayUrl) -> String {
    failed
        .get(relay)
        .cloned()
        .unwrap_or_else(|| "no answer in time".to_string())
}

fn describe_failures(failed: &HashMap<RelayUrl, String>) -> String {
    if failed.is_empty() {
        return "no relay is connected".to_string();
    }
    let mut parts: Vec<String> = failed
        .iter()
        .map(|(url, why)| format!("{url}: {why}"))
        .collect();
    parts.sort();
    parts.join("; ")
}

/// `t` minus `secs`, not going below zero.
pub(crate) fn back(t: Timestamp, secs: u64) -> Timestamp {
    Timestamp::from(t.as_secs().saturating_sub(secs))
}

/// The latest `created_at` Kremvax takes (spec section 5.1).
pub(crate) fn latest_allowed() -> Timestamp {
    Timestamp::from(Timestamp::now().as_secs() + MAX_FUTURE_SECS)
}

/// The position key for the threads in `group`.
pub(crate) fn threads_key(group: &GroupName) -> String {
    format!("threads {}", group.identifier())
}

/// Split `(id, since)` pairs into filters of at most `size` ids. Ids with
/// similar `since` values go together, and each chunk asks from the
/// earliest `since` in it. An id listed twice keeps its earliest `since`.
pub(crate) fn plan_chunks<Id: Copy + Ord + Hash>(
    items: impl IntoIterator<Item = (Id, Timestamp)>,
    size: usize,
) -> Vec<(Vec<Id>, Timestamp)> {
    let mut earliest: HashMap<Id, Timestamp> = HashMap::new();
    for (id, since) in items {
        earliest
            .entry(id)
            .and_modify(|s| *s = (*s).min(since))
            .or_insert(since);
    }
    let mut sorted: Vec<(Id, Timestamp)> = earliest.into_iter().collect();
    sorted.sort_by_key(|(id, since)| (*since, *id));
    sorted
        .chunks(size.max(1))
        .map(|chunk| (chunk.iter().map(|(id, _)| *id).collect(), chunk[0].1))
        .collect()
}

/// What passes over the relays stored for the first time, for what comes
/// after them.
#[derive(Default)]
pub(crate) struct Found {
    /// Authors of new posts and the people they mention, whose profiles
    /// are fetched afterwards.
    pub people: HashSet<PublicKey>,
    /// New posts.
    pub posts: HashSet<EventId>,
    /// New likes, of anyone's posts.
    pub likes: HashSet<EventId>,
    /// Posts a scan or a check received and dropped (see [`Keep`]).
    pub dropped: HashSet<EventId>,
}

impl Found {
    /// Have the profiles fetched of those who made the likes among `events`,
    /// so that they can be named: enough for any thread that isn't flooded.
    /// The people trusted have theirs fetched anyway.
    pub(crate) fn name_likers(&mut self, events: &[Event]) {
        let likers = events.iter().filter(|e| liked(e).is_some());
        self.people.extend(likers.map(|e| e.pubkey).take(CHUNK));
    }
}

/// What [`RelayPass::accept`] kept.
#[derive(Default)]
pub(crate) struct Accepted {
    /// Newest `created_at` among valid events.
    pub newest: Option<Timestamp>,
    /// Events stored for the first time.
    pub new_events: Vec<Event>,
}

/// What a pass keeps of what a relay sends. The rest is dropped, and doesn't
/// count as new or as already here.
#[derive(Clone, Copy)]
pub(crate) enum Keep<'a> {
    /// Everything: it was asked for because the user wants it.
    Everything,
    /// In a scan, every post but those in groups with a top-level name that
    /// aren't among these, which the user follows (see [`keeps`]).
    Scan(&'a HashSet<GroupName>),
    /// In a short check, what a whole sync would have brought: posts in these
    /// groups, which the user follows, and those that are to the user, likes
    /// of what is stored here, and requests to delete it.
    Check(&'a HashSet<GroupName>),
}

/// Which of a group's threads [`RelayPass::fetch_about`] asks about.
#[derive(Clone, Copy)]
pub(crate) enum About<'a> {
    /// All of them.
    Every,
    /// Those this relay was never asked about.
    Unasked,
    /// These alone, which have just arrived.
    Only(&'a HashSet<EventId>),
}

/// Fetching from one relay.
pub(crate) struct RelayPass<'a> {
    pub kremvax: &'a Kremvax,
    pub client: &'a Client,
    pub url: &'a RelayUrl,
    pub opts: &'a SyncOptions,
    pub report: &'a mut RelayReport,
    /// What this pass and the others store for the first time.
    pub found: &'a mut Found,
    /// What to keep of what the relay sends.
    pub keep: Keep<'a>,
    /// The group being asked about, in a sync that goes through them.
    pub group: Option<InGroup>,
    /// The question of a short check being asked, which its filter alone
    /// doesn't say.
    pub check: Option<CheckQuestion>,
    /// Set once the relay is to be asked nothing more, for the passes that
    /// ask it something at the same time.
    pub stop: Option<&'a AtomicBool>,
}

impl<'a> RelayPass<'a> {
    /// A pass that keeps everything it asks for.
    pub(crate) fn new(
        kremvax: &'a Kremvax,
        client: &'a Client,
        url: &'a RelayUrl,
        opts: &'a SyncOptions,
        report: &'a mut RelayReport,
        found: &'a mut Found,
    ) -> Self {
        Self {
            kremvax,
            client,
            url,
            opts,
            report,
            found,
            keep: Keep::Everything,
            group: None,
            check: None,
            stop: None,
        }
    }

    /// Ask about `groups` in full, in this order, each with when the user
    /// followed it, and note when each was asked about and whether the relay
    /// answered in full. Once the relay hangs up or asks Kremvax to slow
    /// down, the rest stay due.
    pub(crate) async fn fetch_groups(
        &mut self,
        groups: &[(GroupName, Timestamp)],
        rule: Rule,
    ) -> Result<()> {
        let state = &self.kremvax.state;
        // Threads this relay had been asked about before this sync.
        let asked = state.relay_threads(self.url)?;
        for (ix, (group, since)) in groups.iter().enumerate() {
            if self.report.cut_short {
                break;
            }
            // Another program may have asked since this sync began.
            let what = [What::Group(group.clone())];
            let now = Timestamp::now();
            let turn = Rule { now, ..rule }.turn(state.asked(self.url, &what[0])?, Some(*since));
            let Turn::Now { first } = turn else {
                continue;
            };
            self.group = Some(InGroup {
                name: group.clone(),
                number: ix + 1,
                of: groups.len(),
            });
            state.tried(self.url, &what, now)?;
            let (new, incomplete) = (self.report.new, self.report.incomplete);
            self.sync_group(group, &asked).await?;
            self.report.whole += 1;
            if !first {
                self.report.only_whole += self.report.new - new;
            }
            if self.report.incomplete == incomplete {
                state.answered(self.url, &what, now, Timestamp::now())?;
            }
        }
        self.group = None;
        Ok(())
    }

    async fn sync_group(&mut self, group: &GroupName, asked: &HashSet<EventId>) -> Result<()> {
        let state = &self.kremvax.state;
        let key = threads_key(group);

        // 1. New threads, and the first time, those from before.
        let mut new = Vec::new();
        let first = state.position(self.url, &key)?.is_none();
        if !first {
            new.extend(self.fetch_new(&key, group_filter(group)).await?);
        }
        if first || state.reached(self.url, &key)?.is_none() {
            // An older version, which has asked before, took the recent ones.
            let recent = first.then(|| self.recent());
            new.extend(self.look_back(group, None, recent, &HashSet::new()).await?);
        }
        self.fetch_missing(new).await?;
        self.fetch_about(group, asked, About::Every).await
    }

    /// From when on the first look at a group takes every thread.
    pub(crate) fn recent(&self) -> Timestamp {
        back(Timestamp::now(), self.opts.first_window.as_secs())
    }

    /// Ask for the newest threads in `group`, or for the newest up to
    /// `from`, where this relay was left off the last time: as many as
    /// [`SyncOptions::threads_at_once`], not counting those in `known`, and
    /// all of those since `recent`, however many: a flood of new threads
    /// can't take the places of the others from that time. Note
    /// how far back that is, if the relay answered in full. Returns the
    /// events stored for the first time.
    pub(crate) async fn look_back(
        &mut self,
        group: &GroupName,
        from: Option<Timestamp>,
        recent: Option<Timestamp>,
        known: &HashSet<EventId>,
    ) -> Result<Vec<Event>> {
        let state = &self.kremvax.state;
        let key = threads_key(group);
        // With `until`, so that posts dated far ahead, which are dropped,
        // can't take the places of the others.
        let filter = group_filter(group).until(from.unwrap_or_else(latest_allowed));
        let counts =
            |e: &Event| matches!(classify(e), Some(Post::Thread { .. })) && !known.contains(&e.id);
        let (events, complete, capped) = self
            .fetch_counting(
                filter,
                self.opts.threads_at_once,
                POSTS_AT_ONCE,
                recent,
                counts,
            )
            .await;
        let oldest = events.iter().map(|e| e.created_at).min();
        let got = self.accept(events).await?;
        if complete {
            // Only the first time: later, there may be newer posts than
            // these that weren't asked for yet.
            if let (None, Some(newest)) = (state.position(self.url, &key)?, got.newest) {
                state.advance_position(self.url, &key, newest)?;
            }
            let reached = match oldest.filter(|_| capped) {
                None => FROM_THE_START,
                // All of them from one second, asked for before: step past
                // it, as `fetch_counting` does.
                Some(t) if from == Some(t) => back(t, 1),
                Some(t) => t,
            };
            state.set_reached(self.url, &key, reached)?;
        }
        Ok(got.new_events)
    }

    /// Ask for replies to the threads in `group` stored locally, and for
    /// reactions to and deletion requests for all its posts. `asked` are the
    /// threads this relay was asked about before.
    ///
    /// For some of the threads only, as when older ones have just arrived,
    /// positions don't move, since what else is new in the group wasn't asked
    /// for.
    pub(crate) async fn fetch_about(
        &mut self,
        group: &GroupName,
        asked: &HashSet<EventId>,
        about: About<'_>,
    ) -> Result<()> {
        let state = &self.kremvax.state;
        let store = &self.kremvax.store;
        let id = group.identifier();
        let (interrupted, incomplete) = (self.report.interrupted, self.report.incomplete);
        let every = matches!(about, About::Every);

        // 2. Replies to every thread in the group stored locally.
        let threads: Vec<Event> = store
            .group_events(group)
            .await?
            .into_iter()
            .filter(|e| matches!(classify(e), Some(Post::Thread { group: g }) if &g == group))
            .filter(|e| match about {
                About::Every => true,
                About::Unasked => !asked.contains(&e.id),
                About::Only(these) => these.contains(&e.id),
            })
            .collect();
        let thread_ids: Vec<EventId> = threads.iter().map(|t| t.id).collect();
        let key = format!("replies {id}");
        let position = state.position(self.url, &key)?;
        let since_for = |thread: &EventId, created_at: Timestamp| match position {
            Some(newest) if asked.contains(thread) => back(newest, DRIFT_SECS),
            _ => back(created_at, DRIFT_SECS),
        };
        let items = threads
            .iter()
            .map(|t| (t.id, since_for(&t.id, t.created_at)));
        let (replies_complete, newest, new_events) =
            self.fetch_chunks(items, replies_filter).await?;
        if let (true, true, Some(newest)) = (replies_complete, every, newest) {
            state.advance_position(self.url, &key, newest)?;
        }
        self.fetch_missing(new_events).await?;

        // The group's posts, for what follows. The replies are picked out
        // of every stored comment in one pass, as
        // `Kremvax::load_groups` does: asking the store for the replies to
        // a list of threads goes through every comment's tags once for each
        // thread, which made a sync of a group flooded with 700 threads
        // take seconds even when nothing was new.
        let wanted: HashSet<EventId> = thread_ids.iter().copied().collect();
        let mut posts = threads;
        posts.extend(store.comments().await?.into_iter().filter(
            |e| matches!(classify(e), Some(Post::Reply { thread, .. }) if wanted.contains(&thread)),
        ));
        posts.extend(
            store
                .group_events(group)
                .await?
                .into_iter()
                .filter(|e| matches!(classify(e), Some(Post::LooseReply { .. })))
                .filter(|e| every || self.found.posts.contains(&e.id)),
        );
        // Ask about posts in threads this relay was asked about before from
        // the position on, and about the rest from when they were written.
        let since_position = |position: Option<Timestamp>| {
            posts.iter().map(move |p| {
                let thread = match classify(p) {
                    Some(Post::Thread { .. }) => Some(p.id),
                    Some(Post::Reply { thread, .. }) => Some(thread),
                    _ => None,
                };
                let since = match (position, thread) {
                    (Some(newest), Some(t)) if asked.contains(&t) => back(newest, DRIFT_SECS),
                    _ => back(p.created_at, DRIFT_SECS),
                };
                (p.id, since)
            })
        };

        // 3. Reactions to the group's posts.
        let key = format!("reactions {id}");
        let items = since_position(state.position(self.url, &key)?);
        let place = format!("in {group}");
        let (complete, newest) = self.fetch_reactions(&place, items).await?;
        if let (true, true, Some(newest)) = (complete, every, newest) {
            state.advance_position(self.url, &key, newest)?;
        }

        // 4. Deletion requests for the group's posts, and for reactions to
        // them, which is how a like is taken back. A relay may have had the
        // request long before Kremvax saw the reaction, so those are always
        // asked about from when they were made.
        let key = format!("deletions {id}");
        let wanted: HashSet<EventId> = posts.iter().map(|p| p.id).collect();
        let reactions = self.reactions_to_check(&wanted).await?;
        let items = since_position(state.position(self.url, &key)?).chain(reactions);
        let (complete, newest, _) = self.fetch_chunks(items, deletions_filter).await?;
        if let (true, true, Some(newest)) = (complete, every, newest) {
            state.advance_position(self.url, &key, newest)?;
        }

        // From now on, only what is new in these threads is asked for. Not
        // if any answer was cut off: a thread may have older likes that
        // didn't arrive, and the group's position for likes is past them.
        // And a check leaves the thread to the next whole sync unless every
        // question was answered: that one asks from the thread's own date,
        // as long as it isn't noted here.
        let answered = match about {
            About::Only(_) => self.report.incomplete == incomplete,
            _ => replies_complete && self.report.interrupted == interrupted,
        };
        if answered {
            state.add_relay_threads(self.url, &thread_ids)?;
        }
        Ok(())
    }

    /// The stored reactions to `posts` that may have been taken back since,
    /// each with the time to ask for deletion requests from: the newest,
    /// as many as one request for reactions may bring.
    async fn reactions_to_check(
        &self,
        posts: &HashSet<EventId>,
    ) -> Result<Vec<(EventId, Timestamp)>> {
        let mut reactions = self
            .kremvax
            .standing_reactions(|post| posts.contains(post))
            .await?;
        reactions.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        Ok(reactions
            .iter()
            .take(self.opts.max_reactions)
            .map(|r| (r.id, back(r.created_at, DRIFT_SECS)))
            .collect())
    }

    /// Fetch the reactions to some posts, each from the time given with it,
    /// and at most [`SyncOptions::max_reactions`] for each request, but for
    /// those of the user and the people they trust. `place` says which
    /// posts, for the report: `in comp.lang.lisp`.
    /// Returns whether the relay answered in full, up to that limit, and
    /// the position for the next sync: the newest `created_at` seen, or
    /// now, when there were more than the limit.
    async fn fetch_reactions(
        &mut self,
        place: &str,
        items: impl IntoIterator<Item = (EventId, Timestamp)>,
    ) -> Result<(bool, Option<Timestamp>)> {
        let mut complete = true;
        let mut newest: Option<Timestamp> = None;
        let mut cut_short: Vec<Filter> = Vec::new();
        let most = self.opts.max_reactions;
        for (ids, since) in plan_chunks(items, CHUNK) {
            let filter = reactions_filter(&ids).since(since);
            let (events, done, capped) = self.fetch_up_to(filter.clone(), most).await;
            if capped {
                cut_short.push(filter);
            }
            complete &= done;
            let got = self.accept(events).await?;
            newest = newest.max(got.newest);
            self.found.name_likers(&got.new_events);
        }
        if !cut_short.is_empty() {
            let mut people = self.kremvax.trust_web().await?.people().to_vec();
            people.push(self.kremvax.public_key());
            for filter in cut_short {
                for people in people.chunks(CHUNK) {
                    let theirs = filter.clone().authors(people.iter().copied());
                    let (events, done) = self.fetch(theirs).await;
                    complete &= done;
                    self.accept(events).await?;
                }
            }
            // Done with the flood: from its newest like, less the margin for
            // clocks, all of a quick one would be asked for at every sync.
            newest = Some(Timestamp::now());
            self.report.problems.push(format!(
                "more than {most} likes and other reactions {place} at once: took \
                 the newest, and those of the people you trust"
            ));
        }
        Ok((complete, newest))
    }

    /// Replies to the user in any group: posts that tag them as the author
    /// of the post answered (`p`) or of the thread (`P`), each query with
    /// a position of its own. Then the threads, and the posts answered,
    /// that are not stored.
    pub(crate) async fn fetch_replies_to_me(&mut self) -> Result<()> {
        let me = self.kremvax.public_key();
        for tag in [SingleLetterTag::LOWERCASE_P, SingleLetterTag::UPPERCASE_P] {
            let key = format!("{tag}:{}", me.to_hex());
            let new = self.fetch_new(&key, tagged_filter(tag, &me)).await?;
            self.fetch_parents(&new).await?;
            self.fetch_missing(new).await?;
        }
        Ok(())
    }

    /// Reactions to the user's own posts outside `groups`, whose posts
    /// [`Self::sync_group`] asks about, and deletion requests for those
    /// reactions. Each post has a position of its own, so that one that
    /// turns up later, or whose group the user stops following, is asked
    /// about from when it was written.
    pub(crate) async fn fetch_likes_of_mine(&mut self, groups: &[GroupName]) -> Result<()> {
        let state = &self.kremvax.state;
        let posts = self.kremvax.own_posts_outside(groups).await?;
        if posts.is_empty() {
            return Ok(());
        }
        let key = |post: &EventId| format!("reactions to {}", post.to_hex());
        let mut items = Vec::with_capacity(posts.len());
        for (id, created_at) in &posts {
            let position = state.position(self.url, &key(id))?;
            items.push((*id, back(position.unwrap_or(*created_at), DRIFT_SECS)));
        }
        let place = "to your posts in groups you don't subscribe to";
        let (complete, newest) = self.fetch_reactions(place, items).await?;
        if let (true, Some(newest)) = (complete, newest) {
            let keys: Vec<String> = posts.iter().map(|(id, _)| key(id)).collect();
            state.advance_positions(self.url, &keys, newest)?;
        }
        let wanted: HashSet<EventId> = posts.iter().map(|(id, _)| *id).collect();
        let reactions = self.reactions_to_check(&wanted).await?;
        self.fetch_chunks(reactions, deletions_filter).await?;
        Ok(())
    }

    /// Ask for what `filter` matches since this relay's position for `key`
    /// (minus the drift margin), or over the first window if there is
    /// none, store it, and move the position if the relay answered in
    /// full. Returns the events stored for the first time.
    async fn fetch_new(&mut self, key: &str, filter: Filter) -> Result<Vec<Event>> {
        let state = &self.kremvax.state;
        let since = match state.position(self.url, key)? {
            Some(newest) => back(newest, DRIFT_SECS),
            None => back(Timestamp::now(), self.opts.first_window.as_secs()),
        };
        let (events, complete) = self.fetch(filter.since(since)).await;
        let got = self.accept(events).await?;
        if let (true, Some(newest)) = (complete, got.newest) {
            state.advance_position(self.url, key, newest)?;
        }
        Ok(got.new_events)
    }

    /// Fetch the posts that `replies` answer, where not stored, such as a
    /// post the user wrote in another client: the reply then hangs under
    /// it rather than under the thread's first post. ([`Self::fetch_missing`]
    /// fetches a reply's thread, not its parent.)
    pub(crate) async fn fetch_parents(&mut self, replies: &[Event]) -> Result<()> {
        let mut want: Vec<EventId> = Vec::new();
        for event in replies {
            if let Some(Post::Reply { parent, .. }) = classify(event)
                && !want.contains(&parent)
                && !self.kremvax.store.has(&parent).await?
            {
                want.push(parent);
            }
        }
        for chunk in want.chunks(CHUNK) {
            let (events, _) = self.fetch(Filter::new().ids(chunk.iter().copied())).await;
            self.accept(events).await?;
        }
        Ok(())
    }

    /// Run an id-list filter in chunks. Returns whether every chunk
    /// finished, the newest `created_at` seen, and the new events.
    async fn fetch_chunks(
        &mut self,
        items: impl IntoIterator<Item = (EventId, Timestamp)>,
        make: fn(&[EventId]) -> Filter,
    ) -> Result<(bool, Option<Timestamp>, Vec<Event>)> {
        let mut complete = true;
        let mut newest: Option<Timestamp> = None;
        let mut new_events = Vec::new();
        for (ids, since) in plan_chunks(items, CHUNK) {
            let (events, done) = self.fetch(make(&ids).since(since)).await;
            complete &= done;
            let got = self.accept(events).await?;
            newest = newest.max(got.newest);
            new_events.extend(got.new_events);
        }
        Ok((complete, newest, new_events))
    }

    /// Fetch threads and parents that new posts point to but that are not
    /// stored (spec section 5.3). Returns those stored now.
    pub(crate) async fn fetch_missing(&mut self, mut pending: Vec<Event>) -> Result<Vec<Event>> {
        let mut fetched = Vec::new();
        for _ in 0..MISSING_ROUNDS {
            let mut want: Vec<EventId> = Vec::new();
            for event in &pending {
                let target = match classify(event) {
                    Some(Post::Reply { thread, .. }) => thread,
                    Some(Post::LooseReply { parent, .. }) => parent,
                    _ => continue,
                };
                if !want.contains(&target)
                    && !self.found.dropped.contains(&target)
                    && !self.kremvax.store.has(&target).await?
                {
                    want.push(target);
                }
            }
            if want.is_empty() {
                break;
            }
            pending.clear();
            for chunk in want.chunks(CHUNK) {
                let (events, _) = self.fetch(Filter::new().ids(chunk.iter().copied())).await;
                pending.extend(self.accept(events).await?.new_events);
            }
            fetched.extend(pending.iter().cloned());
        }
        Ok(fetched)
    }

    /// Ask this relay for everything matching one filter, a page at a
    /// time. Returns the events and whether the relay answered completely.
    pub(crate) async fn fetch(&mut self, filter: Filter) -> (Vec<Event>, bool) {
        let (events, complete, _) = self.fetch_up_to(filter, usize::MAX).await;
        (events, complete)
    }

    /// [`RelayPass::fetch`], stopping once `max` events have arrived and
    /// keeping the newest `max`. Also returns whether it stopped there.
    pub(crate) async fn fetch_up_to(
        &mut self,
        filter: Filter,
        max: usize,
    ) -> (Vec<Event>, bool, bool) {
        self.fetch_counting(filter, max, max, None, |_| true).await
    }

    /// [`RelayPass::fetch`], stopping once `max` events that count have
    /// arrived, or `most` in all, and keeping the newest up to there. Also
    /// returns whether it stopped there.
    async fn fetch_counting(
        &mut self,
        filter: Filter,
        max: usize,
        most: usize,
        recent: Option<Timestamp>,
        counts: impl Fn(&Event) -> bool,
    ) -> (Vec<Event>, bool, bool) {
        let is_recent = |e: &Event| recent.is_some_and(|r| e.created_at >= r);
        let mut seen: HashSet<EventId> = HashSet::new();
        let mut out: Vec<Event> = Vec::new();
        let limit = PAGE_LIMIT.min(max.max(1));
        let mut page = filter.limit(limit);
        for _ in 0..MAX_PAGES {
            let (returned, events, finished) = self.request(&page).await;
            let oldest = events.iter().map(|e| e.created_at).min();
            let before = out.len();
            out.extend(events.into_iter().filter(|e| seen.insert(e.id)));
            if !finished {
                self.report.incomplete += 1;
                return (out, false, false);
            }
            let past_recent = recent.is_none_or(|r| oldest.is_some_and(|t| t < r));
            if past_recent && (out.len() >= most || out.iter().filter(|e| counts(e)).count() >= max)
            {
                out.sort_by_key(|e| std::cmp::Reverse(e.created_at));
                let mut counted = 0;
                let enough = out.iter().position(|e| {
                    counted += usize::from(counts(e));
                    counted >= max
                });
                let kept = enough.map_or(most, |ix| most.min(ix + 1));
                let recent = out.iter().filter(|e| is_recent(e)).count();
                out.truncate(kept.max(recent));
                return (out, true, true);
            }
            if returned < PAGE_CHECK.min(limit) {
                return (out, true, false);
            }
            if let Some(ids) = &mut page.ids {
                // Some relays look at the ids alone, so asking for what is
                // older than these would bring the same again, and again. Ask
                // for those that didn't come.
                ids.retain(|id| !seen.contains(id));
                if ids.is_empty() || out.len() == before {
                    return (out, true, false);
                }
                continue;
            }
            if !past_recent {
                // A busy group: there is more to come than `max`.
                page = page.limit(PAGE_LIMIT);
            }
            let until = match (oldest, page.until) {
                // `until` includes its second, since the page may have been
                // cut in the middle of it.
                (Some(t), _) if out.len() > before => t,
                // Nothing new: the page held only events from the second at
                // `until`, already seen. Step past that second. (If a single
                // second holds more events than the relay sends per page,
                // the rest of that second is skipped.)
                (_, Some(t)) if t.as_secs() > 0 => Timestamp::from(t.as_secs() - 1),
                _ => return (out, true, false),
            };
            page = page.until(until);
        }
        self.report.incomplete += 1;
        self.report.problems.push(format!(
            "stopped after {MAX_PAGES} pages; the rest will be asked for next time"
        ));
        (out, false, false)
    }

    /// Send one request, unless the relay hung up or asked Kremvax to slow
    /// down before. Returns how many events the relay sent, those that match
    /// the filter, and whether the relay finished answering.
    ///
    /// Events that do not match the filter are dropped, so a relay cannot
    /// push sync positions with events nobody asked for.
    async fn request(&mut self, filter: &Filter) -> (usize, Vec<Event>, bool) {
        let stopped = self.stop.is_some_and(|stop| stop.load(Ordering::Relaxed));
        if self.report.cut_short || stopped {
            self.report.interrupted += 1;
            return (0, Vec::new(), false);
        }
        let question = match self.check {
            Some(_) => Question::ShortCheck,
            None => Question::of(filter),
        };
        let asked = || Asked {
            question,
            check: self.check,
            group: self.group.clone(),
        };
        let progress = &self.opts.progress;
        progress.tell(self.url, || Step::Asking(asked()));
        let started = Instant::now();
        let answer = ask(self.client, self.url, filter, self.opts.timeout).await;
        let took = started.elapsed();
        let (events, end) = match answer {
            Ok(answer) => answer,
            Err(e) => {
                let problem = e.to_string();
                progress.tell(self.url, || Step::Answered {
                    asked: asked(),
                    items: 0,
                    took,
                    problem: Some(problem.clone()),
                });
                self.report.interrupted += 1;
                self.report.traffic.asked(question, 0, false, took);
                self.problem(problem);
                return (0, Vec::new(), false);
            }
        };
        let finished = matches!(end, End::Complete);
        if !matches!(end, End::HungUp { asked: false }) {
            self.report
                .traffic
                .asked(question, events.len(), finished, took);
        }
        let problem = match end {
            End::Complete => None,
            End::TimedOut => {
                self.report.interrupted += 1;
                Some("a query did not finish in time; it will be asked again".to_string())
            }
            End::Refused(why) => match why.strip_prefix("rate-limited:") {
                Some(why) => {
                    self.report.interrupted += 1;
                    self.report.cut_short = true;
                    Some(format!(
                        "asked Kremvax to slow down ({}); the rest will be asked for next time",
                        why.trim()
                    ))
                }
                // Perhaps only this kind of question, so the others are
                // still asked.
                None => Some(format!(
                    "refused a question ({why}); it will be asked again"
                )),
            },
            End::HungUp { .. } => {
                self.report.interrupted += 1;
                self.report.cut_short = true;
                Some("hung up before it was done; the rest will be asked for next time".to_string())
            }
        };
        if let (Some(stop), true) = (self.stop, self.report.cut_short) {
            stop.store(true, Ordering::Relaxed);
        }
        progress.tell(self.url, || Step::Answered {
            asked: asked(),
            items: events.len(),
            took,
            problem: problem.clone(),
        });
        if let Some(problem) = problem {
            self.problem(problem);
        }
        let returned = events.len();
        let (matching, other): (Vec<Event>, Vec<Event>) = events
            .into_iter()
            .partition(|e| filter.match_event(e, MatchEventOptions::new()));
        self.report.invalid += other.len();
        (returned, matching, finished)
    }

    /// Report a problem, once: a relay that refuses one question often
    /// refuses many.
    pub(crate) fn problem(&mut self, problem: String) {
        if !self.report.problems.contains(&problem) {
            self.report.problems.push(problem);
        }
    }

    /// Check, classify and store the events that answered the last question
    /// asked (spec sections 5.1, 5.2).
    pub(crate) async fn accept(&mut self, events: Vec<Event>) -> Result<Accepted> {
        let question = self.report.traffic.last_question();
        self.accept_from(question, events).await
    }

    /// [`Self::accept`], when other questions were asked since `question`.
    pub(crate) async fn accept_from(
        &mut self,
        question: Question,
        events: Vec<Event>,
    ) -> Result<Accepted> {
        let now = Timestamp::now();
        let latest_allowed = latest_allowed();
        let before = (self.report.new, self.report.duplicates);
        let mut got = Accepted::default();
        for event in events {
            if event.verify().is_err() || event.created_at > latest_allowed {
                self.report.invalid += 1;
                continue;
            }
            self.report.received += 1;
            // A position never moves past the time of this sync.
            got.newest = got.newest.max(Some(event.created_at.min(now)));
            let useful = match event.kind {
                Kind::Comment => classify(&event).is_some(),
                Kind::Reaction => reaction_target(&event).is_some(),
                Kind::EventDeletion | Kind::Metadata => true,
                _ if trust::is_trust_list(&event) => true,
                _ => false,
            };
            if !useful {
                continue;
            }
            if self.drops(&event).await? {
                self.found.dropped.insert(event.id);
                continue;
            }
            if self.kremvax.store.save(&event).await? {
                self.report.new += 1;
                if event.kind == Kind::Comment {
                    self.found.people.insert(event.pubkey);
                    self.found
                        .people
                        .extend(text::mentions(&event.content).into_iter().map(|(_, pk)| pk));
                    self.found.posts.insert(event.id);
                }
                if liked(&event).is_some() {
                    self.found.likes.insert(event.id);
                }
                got.new_events.push(event);
            } else {
                self.report.duplicates += 1;
            }
        }
        self.report.traffic.stored(question, got.new_events.len());
        let new = self.report.new - before.0;
        let duplicates = self.report.duplicates - before.1;
        if new + duplicates > 0 {
            self.opts
                .progress
                .tell(self.url, || Step::Stored { new, duplicates });
        }
        Ok(got)
    }

    /// Whether `event` is something this pass doesn't keep ([`Keep`]). A
    /// reply is in the group of its thread (spec section 5.4) or, while its
    /// thread isn't stored, in the one its index tags name.
    async fn drops(&self, event: &Event) -> Result<bool> {
        let followed = match self.keep {
            Keep::Everything => return Ok(false),
            Keep::Scan(followed) => followed,
            Keep::Check(followed) => {
                let store = &self.kremvax.store;
                match event.kind {
                    Kind::Comment if self.kremvax.is_to_me(event) => return Ok(false),
                    Kind::Comment => followed,
                    Kind::Reaction => {
                        return Ok(match reaction_target(event) {
                            Some(post) => !store.has(&post).await?,
                            None => true,
                        });
                    }
                    Kind::EventDeletion => {
                        // Only its author's own events.
                        for id in event.tags.event_ids() {
                            let named = store.event(&id).await?;
                            if named.is_some_and(|e| e.pubkey == event.pubkey) {
                                return Ok(false);
                            }
                        }
                        return Ok(true);
                    }
                    _ => return Ok(false),
                }
            }
        };
        if let Some(Post::Reply { thread, .. }) = classify(event)
            && self.found.dropped.contains(&thread)
        {
            return Ok(true);
        }
        let group = self.kremvax.group_of(event).await?;
        Ok(match self.keep {
            Keep::Check(_) => group.is_none_or(|g| !followed.contains(&g)),
            _ => group.is_some_and(|g| !keeps(&g, followed)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<EventId> {
        let keys = Keys::generate();
        (0..n)
            .map(|i| {
                EventBuilder::new(Kind::TextNote, i.to_string())
                    .finalize(&keys)
                    .unwrap()
                    .id
            })
            .collect()
    }

    #[test]
    fn chunks_group_similar_since_values() {
        let ids = ids(450);
        let items = ids.iter().enumerate().map(|(i, id)| {
            // The first 50 are new to the relay and old; the rest are known.
            let since = if i < 50 { 1_000 + i as u64 } else { 9_000 };
            (*id, Timestamp::from(since))
        });
        let chunks = plan_chunks(items, 200);
        let sizes: Vec<usize> = chunks.iter().map(|(c, _)| c.len()).collect();
        assert_eq!(sizes, [200, 200, 50]);
        assert_eq!(chunks[0].1, Timestamp::from(1_000));
        assert_eq!(chunks[1].1, Timestamp::from(9_000));
        assert_eq!(chunks[2].1, Timestamp::from(9_000));
        let all: HashSet<EventId> = chunks.iter().flat_map(|(c, _)| c.clone()).collect();
        assert_eq!(all.len(), 450);
    }

    #[test]
    fn chunks_drop_repeated_ids_keeping_earliest_since() {
        let ids = ids(2);
        let chunks = plan_chunks(
            [
                (ids[0], Timestamp::from(50)),
                (ids[1], Timestamp::from(70)),
                (ids[0], Timestamp::from(30)),
            ],
            200,
        );
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].0, vec![ids[0], ids[1]]);
        assert_eq!(chunks[0].1, Timestamp::from(30));
        assert!(plan_chunks::<EventId>([], 200).is_empty());
    }

    #[test]
    fn back_saturates() {
        assert_eq!(back(Timestamp::from(5), 10), Timestamp::from(0));
        assert_eq!(back(Timestamp::from(700), 600), Timestamp::from(100));
    }
}
