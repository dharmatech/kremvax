//! Asking in full about what is due: the second half of
//! [`Kremvax::catch_up`], and all of [`Kremvax::sync`], for which everything
//! is (`docs/design/short-check.md`, sections 1 and 5).
//!
//! What is due goes by relay, and by group: a relay that says "slow down"
//! part way is asked about the rest the next time, and not about the same
//! groups again. Those it was asked about longest ago go first, so one that it
//! never answers about can't hold up the others.

use std::collections::{HashMap, HashSet};

use kremvax_core::GroupName;
use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::asked::{DAY_SECS, Rule, Turn, What};
use crate::error::Result;
use crate::store::{CHUNK, profiles_filter};
use crate::sync::{
    DRIFT_SECS, Found, RelayPass, RelayReport, SyncOptions, SyncReport, Waiting, back, plan_chunks,
};
use crate::trust;

/// For the people a relay is asked about, from the start.
const IN_FULL: Timestamp = Timestamp::zero();

impl Kremvax {
    /// Ask each relay in full about the groups that are due, and about the
    /// user, if that is.
    pub(crate) async fn ask_in_full(
        &self,
        client: &Client,
        opts: &SyncOptions,
        report: &mut SyncReport,
        found: &mut Found,
        rule: Rule,
    ) -> Result<()> {
        let subscribed = self.state.subscribed()?;
        let followed: Vec<(GroupName, Timestamp)> = subscribed
            .into_iter()
            .filter(|(group, _)| report.groups.contains(group))
            .collect();
        let whats: Vec<What> = followed
            .iter()
            .map(|(group, _)| What::Group(group.clone()))
            .collect();

        // After a key is imported, the user can't change their profile and
        // trust list until these were fetched. They don't wait for anything.
        let unfetched = self.state.own_events_unfetched()?;
        let mut own = HashSet::new();
        if unfetched {
            own = self
                .fetch_own_events(client, opts, &mut report.relays, |_| true)
                .await?;
        }
        // The relays asked about the user: since when, and whether they have
        // answered in full so far.
        let mut about_user: HashMap<RelayUrl, (Timestamp, bool)> = HashMap::new();
        for relay in report.relays.iter_mut().filter(|r| r.connected) {
            let url = relay.url.clone();
            let times = self.state.asked_each(&url, &whats)?;
            let mut due: Vec<_> = followed
                .iter()
                .zip(times)
                .filter(|((_, since), times)| {
                    matches!(rule.turn(*times, Some(*since)), Turn::Now { .. })
                })
                .collect();
            due.sort_by_key(|(_, times)| times.tried);
            let due: Vec<_> = due.into_iter().map(|(group, _)| group.clone()).collect();

            let mut pass = RelayPass::new(self, client, &url, opts, relay, found);
            pass.fetch_groups(&due, rule).await?;

            let first = match rule.turn(self.state.asked(&url, &What::You)?, None) {
                Turn::Now { first } => first,
                _ if unfetched => false,
                _ => continue,
            };
            if pass.report.cut_short {
                continue;
            }
            let now = Timestamp::now();
            self.state.tried(&url, &[What::You], now)?;
            let (new, incomplete) = (pass.report.new, pass.report.incomplete);
            pass.fetch_replies_to_me().await?;
            pass.fetch_likes_of_mine(&report.groups).await?;
            if !first {
                pass.report.only_whole += pass.report.new - new;
            }
            about_user.insert(url.clone(), (now, pass.report.incomplete == incomplete));
        }
        if !unfetched {
            let which = |url: &RelayUrl| about_user.contains_key(url);
            own = self
                .fetch_own_events(client, opts, &mut report.relays, which)
                .await?;
        }
        for (url, (since, answered)) in &about_user {
            if *answered && own.contains(url) {
                self.state
                    .answered(url, &[What::You], *since, Timestamp::now())?;
            }
        }
        Ok(())
    }

    /// Ask each connected relay about people: about everyone the user trusts,
    /// or chose not to, in full, if `everyone` is asked about and that is
    /// due, which it is once a day. And otherwise about those it was never
    /// asked about: the trust lists that have begun to count, and then the
    /// profiles of those who are trusted now, and of `authors`, who wrote
    /// something that is new here. An author whose profile it was asked for
    /// before is asked about from then on, unless a check just did that:
    /// `checked` says whom each relay was asked about.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn fetch_people(
        &self,
        client: &Client,
        opts: &SyncOptions,
        relays: &mut [RelayReport],
        rule: Rule,
        everyone: bool,
        checked: &HashMap<RelayUrl, HashSet<PublicKey>>,
        authors: HashSet<PublicKey>,
    ) -> Result<()> {
        let now = Timestamp::now();
        let daily = people_rule(Rule { now, ..rule });
        // The relays asked about everyone, and how many answers were not
        // complete before.
        let mut whole: HashMap<RelayUrl, usize> = HashMap::new();
        for relay in relays.iter().filter(|r| r.connected && !r.cut_short) {
            let times = self.state.asked(&relay.url, &What::People)?;
            if everyone && matches!(daily.turn(times, None), Turn::Now { .. }) {
                self.state.tried(&relay.url, &[What::People], now)?;
                whole.insert(relay.url.clone(), relay.incomplete);
            }
        }

        // Trust lists first, a hop at a time: they name more people.
        let mutes = self.mutes()?;
        let mut counting: HashSet<PublicKey> = HashSet::new();
        for hop in 1..self.trust_depth() {
            let web = self.trust_web_to(hop).await?;
            let vouchers: Vec<PublicKey> = web
                .at(hop as usize)
                .filter(|pk| !mutes.author(pk))
                .copied()
                .collect();
            let lists: Vec<What> = vouchers.iter().copied().map(What::List).collect();
            for relay in relays.iter_mut().filter(|r| r.connected) {
                let times = self.state.asked_each(&relay.url, &lists)?;
                let all = whole.contains_key(&relay.url);
                let whom = vouchers
                    .iter()
                    .zip(times)
                    .filter(|(_, times)| all || matches!(daily.once(*times), Turn::Now { .. }))
                    .map(|(pk, _)| (*pk, IN_FULL))
                    .collect();
                self.fetch_of_people(client, opts, relay, now, whom, What::List)
                    .await?;
            }
            counting.extend(vouchers);
        }
        self.state.forget_lists_but(&counting)?;

        // Everyone trusted, so they are named even when they were trusted
        // by key or through others and have posted nothing here yet, and
        // the people the user chose not to trust, for the same reason.
        let mut people: HashSet<PublicKey> = authors.clone();
        people.extend(self.trust_web().await?.people());
        people.extend(self.state.distrusts()?.into_iter().map(|(pk, _)| pk));
        for relay in relays.iter_mut().filter(|r| r.connected) {
            let url = relay.url.clone();
            let mut these = people.clone();
            let unanswered = self.state.profiles_unanswered(&url)?;
            these.extend(unanswered.into_iter().map(|(pk, _)| pk));
            let these: Vec<PublicKey> = these.into_iter().collect();
            let profiles: Vec<What> = these.iter().copied().map(What::Profile).collect();
            let times = self.state.asked_each(&url, &profiles)?;
            let all = whole.contains_key(&url);
            let just_asked =
                |pk: &PublicKey| checked.get(&url).is_some_and(|people| people.contains(pk));
            let mut whom = Vec::new();
            for (pk, times) in these.into_iter().zip(times) {
                match (daily.once(times), times.at) {
                    _ if all => whom.push((pk, IN_FULL)),
                    (Turn::Now { .. }, _) => whom.push((pk, IN_FULL)),
                    (Turn::NotDue, Some(at)) if authors.contains(&pk) && !just_asked(&pk) => {
                        whom.push((pk, back(at, DRIFT_SECS)));
                    }
                    _ => {}
                }
            }
            self.fetch_of_people(client, opts, relay, now, whom, What::Profile)
                .await?;
            if whole.get(&url) == Some(&relay.incomplete) {
                self.state.answered(&url, &[What::People], now, now)?;
            }
        }
        Ok(())
    }

    /// Ask one relay for the trust lists or the profiles of some people, as
    /// `what` says, each from the time given with them, and note that it was
    /// asked, and where it answered.
    async fn fetch_of_people(
        &self,
        client: &Client,
        opts: &SyncOptions,
        relay: &mut RelayReport,
        now: Timestamp,
        whom: Vec<(PublicKey, Timestamp)>,
        what: fn(PublicKey) -> What,
    ) -> Result<()> {
        let make = match what(self.public_key()) {
            What::List(_) => trust::trust_list_filter,
            _ => profiles_filter,
        };
        let url = relay.url.clone();
        let all: Vec<What> = whom.iter().map(|(pk, _)| what(*pk)).collect();
        self.state.to_ask(&url, &all)?;
        let mut ignored = Found::default();
        let mut pass = RelayPass::new(self, client, &url, opts, relay, &mut ignored);
        for (people, since) in plan_chunks(whom, CHUNK) {
            if pass.report.cut_short {
                break;
            }
            let rows: Vec<What> = people.iter().copied().map(what).collect();
            self.state.tried(&url, &rows, now)?;
            let mut filter = make(&people);
            if since > Timestamp::zero() {
                filter = filter.since(since);
            }
            let (events, complete) = pass.fetch(filter).await;
            pass.accept(events).await?;
            if complete {
                self.state.answered(&url, &rows, now, now)?;
            }
        }
        Ok(())
    }

    /// Note in the reports what each relay is still to be asked about in full.
    pub(crate) fn note_waiting(&self, relays: &mut [RelayReport], rule: Rule) -> Result<()> {
        let rule = Rule {
            now: Timestamp::now(),
            // When everything was asked about, what wasn't answered is due by
            // the usual rule.
            after_secs: if rule.after_secs == 0 {
                DAY_SECS
            } else {
                rule.after_secs
            },
            ..rule
        };
        let followed = self.state.subscribed()?;
        for relay in relays.iter_mut().filter(|r| r.connected) {
            let asked = |what: What| self.state.asked(&relay.url, &what);
            let mut groups = Vec::with_capacity(followed.len());
            for (group, since) in &followed {
                groups.push(rule.turn(asked(What::Group(group.clone()))?, Some(*since)));
            }
            groups.retain(|turn| *turn != Turn::NotDue);
            let you = rule.turn(asked(What::You)?, None);
            let people = people_rule(rule).turn(asked(What::People)?, None);
            let turns = groups.iter().chain([&you, &people]);
            let mut until = Some(Timestamp::max());
            for turn in turns {
                until = match turn {
                    Turn::NotDue => until,
                    Turn::Now { .. } => None,
                    Turn::Later(t) => until.map(|u| u.min(*t)),
                };
            }
            let (you, people) = (you != Turn::NotDue, people != Turn::NotDue);
            relay.waiting = (!groups.is_empty() || you || people).then_some(Waiting {
                groups: groups.len(),
                you,
                people,
                until,
            });
        }
        Ok(())
    }
}

/// The rule for asking about everyone the user trusts: once a day, however
/// often the groups are asked about, since it takes 2.4 KB a person.
fn people_rule(rule: Rule) -> Rule {
    Rule {
        after_secs: if rule.after_secs == 0 { 0 } else { DAY_SECS },
        ..rule
    }
}
