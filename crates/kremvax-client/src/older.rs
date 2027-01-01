//! Older threads: going further back in a group.
//!
//! The first sync of a group takes all recent threads each relay has, and at
//! least a number of them ([`SyncOptions::threads_at_once`]), however old
//! they are. Here the user asks for the ones before those, as many again
//! each time, until the relays have no more.
//!
//! How far back each relay has been asked is remembered per relay and group
//! ([`State::reached`](crate::state::State::reached)), and moves only when a
//! relay answered in full. So a relay that refuses, hangs up or is away is
//! asked for the same threads the next time, and never taken for one that
//! has nothing older.

use std::collections::HashSet;

use kremvax_core::{GroupName, Post, classify};
use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::error::Result;
use crate::state::FROM_THE_START;
use crate::sync::{Found, RelayPass, RelayReport, SyncOptions, threads_key};
use crate::traffic::{Errand, Took};

/// What [`Kremvax::older_threads`] did.
#[derive(Debug, Clone)]
pub struct OlderReport {
    pub group: GroupName,
    /// Threads in the group stored for the first time.
    pub threads: usize,
    /// Whether there may be older ones still
    /// ([`Kremvax::may_have_older`]).
    pub more: bool,
    /// One entry per configured relay, in config order.
    pub relays: Vec<RelayReport>,
    pub took: Took,
}

impl OlderReport {
    /// The relays that could not be reached or didn't answer in full, so
    /// that what they have isn't known.
    pub fn unanswered(&self) -> impl Iterator<Item = &RelayUrl> {
        self.relays
            .iter()
            .filter(|r| !r.connected || !r.problems.is_empty())
            .map(|r| &r.url)
    }
}

impl Kremvax {
    /// Whether a relay may have threads in `group` that are older than those
    /// it was asked for. False for a group no relay was asked about yet, such
    /// as one only seen in Browse.
    pub fn may_have_older(&self, group: &GroupName) -> Result<bool> {
        let key = threads_key(group);
        for relay in self.relays() {
            let reached = self.state.reached(&relay, &key)?;
            if reached.is_some_and(|t| t > FROM_THE_START) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Fetch older threads with the default options.
    pub async fn older_threads(&self, group: &GroupName) -> Result<OlderReport> {
        self.older_threads_with(group, &SyncOptions::default())
            .await
    }

    /// Ask each relay for the threads in `group` before those it was asked
    /// for already, and for the replies, likes and deletion requests that go
    /// with them. A relay that has no more isn't asked again, and one never
    /// asked about the group is asked for its newest. Sends nothing: the
    /// outbox waits for the next sync.
    pub async fn older_threads_with(
        &self,
        group: &GroupName,
        opts: &SyncOptions,
    ) -> Result<OlderReport> {
        let (line, relays) = self.connect(opts).await?;
        let mut report = OlderReport {
            group: group.clone(),
            threads: 0,
            more: false,
            relays,
            took: Took::default(),
        };
        let result = self.older_inner(&line.client, opts, &mut report).await;
        report.took = self
            .hang_up(line, Errand::Download, &mut report.relays)
            .await;
        result?;
        report.more = self.may_have_older(group)?;
        Ok(report)
    }

    async fn older_inner(
        &self,
        client: &Client,
        opts: &SyncOptions,
        report: &mut OlderReport,
    ) -> Result<()> {
        let group = &report.group;
        let key = threads_key(group);
        // Threads stored before this don't count towards the number wanted,
        // so that asking for more brings some. Those another relay has just
        // sent do, so that all relays go back about as far.
        let known = self.stored_threads(group).await?;
        let mut found = Found::default();
        // First the threads from every relay, and then what goes with them,
        // since each may have a part of it.
        for step in [Step::Threads, Step::About] {
            for relay in report.relays.iter_mut().filter(|r| r.connected) {
                let url = relay.url.clone();
                let mut pass = RelayPass {
                    kremvax: self,
                    client,
                    url: &url,
                    opts,
                    report: relay,
                    found: &mut found,
                    followed: None,
                    group: None,
                };
                match step {
                    Step::Threads => {
                        // Without a position, nothing was found yet.
                        let from = match self.state.position(&url, &key)? {
                            Some(_) => self.state.reached(&url, &key)?,
                            None => None,
                        };
                        if from != Some(FROM_THE_START) {
                            let new = pass.look_back(group, from, None, &known).await?;
                            pass.fetch_missing(new).await?;
                        }
                    }
                    Step::About => {
                        let asked = self.state.relay_threads(&url)?;
                        pass.fetch_about(group, &asked, true).await?;
                    }
                }
            }
        }
        self.fetch_profiles(client, opts, &mut report.relays, found.people)
            .await?;
        let now = self.stored_threads(group).await?;
        report.threads = now.difference(&known).count();
        Ok(())
    }

    /// The threads in `group` stored here.
    async fn stored_threads(&self, group: &GroupName) -> Result<HashSet<EventId>> {
        let events = self.store.group_events(group).await?;
        Ok(events
            .iter()
            .filter(|e| matches!(classify(e), Some(Post::Thread { .. })))
            .map(|e| e.id)
            .collect())
    }
}

/// The two rounds of asking for older threads.
#[derive(Clone, Copy)]
enum Step {
    Threads,
    About,
}
