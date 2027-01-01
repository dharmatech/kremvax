//! The short check: "anything new since I last asked?", by the names of
//! the groups and by the user's own key (`docs/design/short-check.md`).
//!
//! It is eight questions to each relay, the same whether ten posts are stored
//! here or ten thousand:
//!
//! ```text
//! {"kinds":[1111],   "#p":[me]}                 replies to the user
//! {"kinds":[1111],   "#P":[me]}                 posts in their threads
//! {"kinds":[7],      "#p":[me], "#k":["1111"]}  likes of their posts
//! {"kinds":[1111,5], "#t":[group names]}        posts and deletion requests
//! {"kinds":[7],      "#t":[group names]}        likes
//! {"kinds":[1111],   "#I":[group ids]}          threads from other clients
//! {"kinds":[30000],  "authors":[people], "#d":["kremvax-trust"]}
//! {"kinds":[0],      "authors":[people]}
//! ```
//!
//! Each asks from 10 minutes before the last time the relay answered it in
//! full ([`crate::asked`]), and up to 15 minutes from now: what is dated
//! further ahead is dropped, and mustn't take the places of the others.
//!
//! All relays are asked at the same time, and each of them all eight
//! together. What they sent is stored once all of them have answered or run
//! out of time, posts before the likes of them, so that it doesn't matter
//! which relay has which.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use futures::future::join_all;
use kremvax_core::{GroupName, Post, classify};
use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::asked::{CheckQuestion, DAY_SECS, Rule, Turn, What};
use crate::error::Result;
use crate::progress::Step;
use crate::store::{CHUNK, profiles_filter, tagged_filter};
use crate::sync::{
    About, DRIFT_SECS, Found, Keep, RelayPass, RelayReport, SyncOptions, back, latest_allowed,
};
use crate::traffic::Question;
use crate::trust;

/// Groups named in one question: as many as relays take.
const GROUPS: usize = 2_000;

/// How many questions a relay is asked at once: some take only 10. When many
/// people are named, what is left comes in another round.
const TOGETHER: usize = 8;

/// One of the eight questions, or a part of it when it names many people.
struct Part {
    question: CheckQuestion,
    /// What it asks for, but for from when.
    filter: Filter,
}

/// What came back for a [`Part`].
struct Answer {
    question: CheckQuestion,
    events: Vec<Event>,
    /// Whether the relay answered in full, up to the most a check takes.
    complete: bool,
    /// Whether there was more than that.
    capped: bool,
}

/// A relay, what it answered, and how long that took.
type Asked<'a> = (&'a mut RelayReport, Vec<Answer>, Duration);

/// What `answers` have of these kinds, each item once: some answer two
/// questions, such as a reply to the user in a group they follow.
fn sent(answers: &[Answer], kinds: &[Kind]) -> Vec<Event> {
    let mut seen = HashSet::new();
    let all = answers.iter().flat_map(|a| &a.events);
    all.filter(|e| kinds.contains(&e.kind) && seen.insert(e.id))
        .cloned()
        .collect()
}

/// The people a check asks about.
struct Circle {
    /// Whose trust lists count, and the user.
    lists: Vec<PublicKey>,
    /// The user and everyone trusted.
    known: Vec<PublicKey>,
    /// Those, and the people the user chose not to trust.
    everyone: Vec<PublicKey>,
}

/// The questions, one of each kind first, and then what is left of those that
/// name more than fits in one.
fn questions(me: &PublicKey, groups: &[GroupName], people: &Circle) -> Vec<Part> {
    let likes = || Filter::new().kind(Kind::Reaction);
    let filters = |question: CheckQuestion| -> Vec<Filter> {
        let by_group =
            |ask: &dyn Fn(&[GroupName]) -> Filter| groups.chunks(GROUPS).map(ask).collect();
        let names = |groups: &[GroupName]| groups.iter().map(|g| g.to_string()).collect::<Vec<_>>();
        match question {
            CheckQuestion::RepliesToYou => vec![tagged_filter(SingleLetterTag::LOWERCASE_P, me)],
            CheckQuestion::YourThreads => vec![tagged_filter(SingleLetterTag::UPPERCASE_P, me)],
            CheckQuestion::LikesOfYours => vec![
                likes()
                    .custom_tag(SingleLetterTag::LOWERCASE_P, me.to_hex())
                    .custom_tag(
                        SingleLetterTag::LOWERCASE_K,
                        Kind::Comment.as_u16().to_string(),
                    ),
            ],
            CheckQuestion::Posts => by_group(&|groups| {
                let kinds = [Kind::Comment, Kind::EventDeletion];
                Filter::new().kinds(kinds).hashtags(names(groups))
            }),
            CheckQuestion::Likes => by_group(&|groups| likes().hashtags(names(groups))),
            CheckQuestion::Threads => by_group(&|groups| {
                let ids = groups.iter().map(|g| g.identifier());
                Filter::new()
                    .kind(Kind::Comment)
                    .custom_tags(SingleLetterTag::UPPERCASE_I, ids)
            }),
            CheckQuestion::TrustLists => {
                let chunks = people.lists.chunks(CHUNK);
                chunks.map(trust::trust_list_filter).collect()
            }
            CheckQuestion::Profiles => {
                let chunks = people.everyone.chunks(CHUNK);
                chunks.map(profiles_filter).collect()
            }
        }
    };
    let mut rounds: Vec<Vec<Part>> = Vec::new();
    for question in CheckQuestion::ALL {
        for (round, filter) in filters(question).into_iter().enumerate() {
            if rounds.len() == round {
                rounds.push(Vec::new());
            }
            rounds[round].push(Part { question, filter });
        }
    }
    rounds.into_iter().flatten().collect()
}

impl Kremvax {
    /// Ask every connected relay what is new since the last check, all of
    /// them at the same time, and store what they sent. Returns, for each
    /// relay that answered that in full, whose profile it was asked for.
    ///
    /// `next` is the rule by which groups are asked about in full right
    /// after this, if they are.
    pub(crate) async fn check(
        &self,
        client: &Client,
        opts: &SyncOptions,
        groups: &[GroupName],
        relays: &mut [RelayReport],
        found: &mut Found,
        next: Option<Rule>,
    ) -> Result<HashMap<RelayUrl, HashSet<PublicKey>>> {
        let now = Timestamp::now();
        let people = self.circle().await?;
        let parts = questions(&self.public_key(), groups, &people);

        let connected = relays.iter_mut().filter(|r| r.connected);
        let asking = connected.map(async |relay| {
            let before = relay.traffic.total().waited;
            let answers = self
                .ask_relay(client, opts, (&parts, &people.known), relay, now)
                .await?;
            let waited = relay.traffic.total().waited - before;
            Ok::<_, crate::Error>((relay, answers, waited))
        });
        let asked: Result<Vec<Asked>> = join_all(asking).await.into_iter().collect();
        let mut asked = asked?;
        // All of them were asked at once, so only the slowest was waited for.
        let slowest = asked.iter().map(|(.., waited)| *waited).enumerate();
        let slowest = slowest.max_by_key(|(_, waited)| *waited).map(|(ix, _)| ix);
        for (ix, (relay, _, waited)) in asked.iter_mut().enumerate() {
            if Some(ix) != slowest {
                relay.traffic.shared(*waited);
            }
        }

        self.keep_what_came(client, opts, groups, &mut asked, found, next)
            .await?;

        // Now that it is stored, the next check goes on from here.
        let by_group: Vec<What> = groups.iter().cloned().map(What::Group).collect();
        for (relay, answers, _) in &asked {
            for question in CheckQuestion::ALL {
                let parts = answers.iter().filter(|a| a.question == question);
                let parts: Vec<&Answer> = parts.collect();
                let flood = parts.iter().any(|a| a.capped);
                if !parts.is_empty() && parts.iter().all(|a| a.complete) {
                    // A flood would come again with the margin for clocks.
                    let at = if flood { now } else { back(now, DRIFT_SECS) };
                    let what = [What::Question(question)];
                    self.state.answered(&relay.url, &what, at, now)?;
                }
                // What it left out is asked for in full, each group by itself,
                // so that a flood in one can't hide the others.
                if flood && question.is_about_groups() {
                    self.state.ask_again(&relay.url, &by_group)?;
                } else if flood && question.is_about_you() {
                    self.state.ask_again(&relay.url, &[What::You])?;
                }
            }
        }
        // Whose profiles each relay was just asked for.
        let named: HashSet<PublicKey> = people.everyone.iter().copied().collect();
        let complete = |answers: &[Answer]| {
            let mut profiles = answers
                .iter()
                .filter(|a| a.question == CheckQuestion::Profiles);
            profiles.all(|a| a.complete)
        };
        let whom = asked
            .iter()
            .filter(|(_, answers, _)| complete(answers))
            .map(|(relay, ..)| (relay.url.clone(), named.clone()))
            .collect();
        Ok(whom)
    }

    /// Store what the relays sent, as a whole sync would have: posts in the
    /// groups the user follows, and those to the user, then likes of what is
    /// stored here, and then requests to delete it.
    async fn keep_what_came(
        &self,
        client: &Client,
        opts: &SyncOptions,
        groups: &[GroupName],
        asked: &mut [Asked<'_>],
        found: &mut Found,
        next: Option<Rule>,
    ) -> Result<()> {
        let followed: HashSet<GroupName> = groups.iter().cloned().collect();
        let keep = Keep::Check(&followed);

        // Whether a reply is kept depends on the group of its thread, so
        // threads come first: those among what came, and then those that
        // replies point to, from whichever relay has them.
        let mut pointing: Vec<Event> = Vec::new();
        let mut replies: Vec<Vec<Event>> = Vec::new();
        for (relay, answers, _) in asked.iter_mut() {
            let (theirs, others): (Vec<Event>, Vec<Event>) = sent(answers, &[Kind::Comment])
                .into_iter()
                .partition(|e| matches!(classify(e), Some(Post::Reply { .. })));
            let url = relay.url.clone();
            let mut pass = RelayPass::new(self, client, &url, opts, relay, found);
            pass.keep = keep;
            let others = pass.accept_from(Question::ShortCheck, others).await?;
            pointing.extend(others.new_events);
            replies.push(theirs);
        }
        for reply in replies.iter().flatten() {
            if !self.store.has(&reply.id).await? && reply.verify().is_ok() {
                pointing.push(reply.clone());
            }
        }
        let (to_me, others): (Vec<Event>, Vec<Event>) =
            pointing.into_iter().partition(|e| self.is_to_me(e));
        // A reply that names a group the user doesn't follow is dropped
        // without asking for its thread. Unless the thread is here, and is in
        // another group than that.
        let mut wanted = Vec::new();
        for event in others {
            let group = self.group_of(&event).await?;
            if group.is_none_or(|g| followed.contains(&g)) {
                wanted.push(event);
            }
        }
        let mut old: HashMap<GroupName, HashSet<EventId>> = HashMap::new();
        for (relay, ..) in asked.iter_mut() {
            let url = relay.url.clone();
            let mut pass = RelayPass::new(self, client, &url, opts, relay, found);
            let mut fetched = pass.fetch_missing(to_me.clone()).await?;
            pass.keep = keep;
            fetched.extend(pass.fetch_missing(wanted.clone()).await?);
            for event in fetched {
                if let Some(Post::Thread { group }) = classify(&event)
                    && followed.contains(&group)
                {
                    old.entry(group).or_default().insert(event.id);
                }
            }
        }
        for ((relay, ..), theirs) in asked.iter_mut().zip(replies) {
            let url = relay.url.clone();
            let mut pass = RelayPass::new(self, client, &url, opts, relay, found);
            pass.keep = keep;
            let new = pass.accept_from(Question::ShortCheck, theirs).await?;
            pass.keep = Keep::Everything;
            let (to_me, _): (Vec<Event>, Vec<Event>) =
                new.new_events.into_iter().partition(|e| self.is_to_me(e));
            pass.fetch_parents(&to_me).await?;
        }
        // A thread that wasn't here, and isn't new: everything in it is
        // missing too. Each relay may have a part of that. A relay that is
        // about to be asked about the whole group tells it then.
        let followed_since: HashMap<GroupName, Timestamp> =
            self.state.subscribed()?.into_iter().collect();
        for (group, threads) in &old {
            let since = followed_since.get(group).copied();
            for (relay, ..) in asked.iter_mut() {
                let url = relay.url.clone();
                let times = self.state.asked(&url, &What::Group(group.clone()))?;
                if next.is_some_and(|rule| matches!(rule.turn(times, since), Turn::Now { .. })) {
                    continue;
                }
                let mut pass = RelayPass::new(self, client, &url, opts, relay, found);
                pass.fetch_about(group, &HashSet::new(), About::Only(threads))
                    .await?;
            }
        }

        // What a like or a deletion request is about came before it, from
        // whichever relay.
        for kinds in [
            &[Kind::Reaction][..],
            &[Kind::EventDeletion],
            &[trust::TRUST_LIST_KIND, Kind::Metadata],
        ] {
            for (relay, answers, _) in asked.iter_mut() {
                let url = relay.url.clone();
                let mut pass = RelayPass::new(self, client, &url, opts, relay, found);
                pass.keep = keep;
                let these = sent(answers, kinds);
                let new = pass.accept_from(Question::ShortCheck, these).await?;
                found.name_likers(&new.new_events);
            }
        }
        Ok(())
    }

    /// Ask one relay the questions, as many as [`TOGETHER`] at once. If there
    /// is more new than a check takes, it is asked once more for what is by
    /// `known`.
    async fn ask_relay(
        &self,
        client: &Client,
        opts: &SyncOptions,
        (parts, known): (&[Part], &[PublicKey]),
        relay: &mut RelayReport,
        now: Timestamp,
    ) -> Result<Vec<Answer>> {
        let url = relay.url.clone();
        let whats: Vec<What> = parts.iter().map(|p| What::Question(p.question)).collect();
        let questions: Vec<CheckQuestion> = parts.iter().map(|p| p.question).collect();
        let from = self.begin_checks(&url, &questions, now)?;
        self.state.tried(&url, &whats, now)?;
        opts.progress.tell(&url, || Step::Checking {
            questions: parts.len(),
        });
        // Once the relay says "slow down" to one question, none is sent any
        // more. Answers that are on their way still count.
        let stop = AtomicBool::new(relay.cut_short);
        let parts: Vec<(&Part, Timestamp)> = parts.iter().zip(from).collect();
        let mut answers = Vec::with_capacity(parts.len());
        for round in parts.chunks(TOGETHER) {
            let began = Instant::now();
            let asking = round.iter().map(async |(part, from)| {
                // Each keeps its own notes, and stores nothing yet.
                let mut notes = RelayReport::new(url.clone(), true);
                let mut nothing = Found::default();
                let mut pass = RelayPass::new(self, client, &url, opts, &mut notes, &mut nothing);
                pass.check = Some(part.question);
                pass.stop = Some(&stop);
                let answer = pass.ask_part(part, *from, known).await;
                (answer, notes)
            });
            let done = join_all(asking).await;
            let mut traffic = Vec::with_capacity(done.len());
            for (answer, notes) in done {
                answers.push(answer);
                traffic.push(relay.take_in(notes));
            }
            relay.traffic.together(traffic, began.elapsed());
        }
        Ok(answers)
    }

    /// From when to ask `relay` each of `questions`. What it was never asked
    /// before is noted to be asked from there on, before asking: then one that
    /// it refuses the first time is asked from the same time the next time.
    /// And when a whole sync comes before the first check, that one goes on
    /// where the whole sync began.
    pub(crate) fn begin_checks(
        &self,
        relay: &RelayUrl,
        questions: &[CheckQuestion],
        now: Timestamp,
    ) -> Result<Vec<Timestamp>> {
        let rule = Rule {
            now,
            after_secs: DAY_SECS,
            by_timer: false,
        };
        let whats: Vec<What> = questions.iter().copied().map(What::Question).collect();
        let times = self.state.asked_each(relay, &whats)?;
        let mut all = Vec::with_capacity(whats.len());
        for (what, times) in whats.into_iter().zip(times) {
            let from = rule.check_from(times, DRIFT_SECS);
            if times.at.is_none_or(|at| at > now) {
                self.state.answered(relay, &[what], from, now)?;
            }
            all.push(from);
        }
        Ok(all)
    }

    /// Whom a check asks about.
    async fn circle(&self) -> Result<Circle> {
        let me = self.public_key();
        let (web, mutes) = self.standings().await?;
        let counts = |pk: &&PublicKey| {
            let hops = web
                .hops(pk)
                .is_some_and(|n| n < usize::from(self.trust_depth()));
            hops && !mutes.author(pk)
        };
        let mut lists = vec![me];
        lists.extend(web.people().iter().filter(counts));
        let mut known = vec![me];
        known.extend(web.people());
        let mut everyone = known.clone();
        everyone.extend(self.state.distrusts()?.into_iter().map(|(pk, _)| pk));
        Ok(Circle {
            lists,
            known,
            everyone,
        })
    }
}

impl RelayPass<'_> {
    /// Ask one of the questions of a check, from the time given.
    async fn ask_part(&mut self, part: &Part, from: Timestamp, known: &[PublicKey]) -> Answer {
        let filter = part.filter.clone().since(from).until(latest_allowed());
        let most = self.opts.max_checked;
        let (mut events, mut complete, capped) = self.fetch_up_to(filter.clone(), most).await;
        if capped && filter.authors.is_none() {
            // A flood. The people the user knows come through it.
            for people in known.chunks(CHUNK) {
                let theirs = filter.clone().authors(people.iter().copied());
                let (more, done, _) = self.fetch_up_to(theirs, most).await;
                events.extend(more);
                complete &= done;
            }
            self.problem(format!(
                "more than {most} {} at once: took the newest, and those of the people you \
                 trust",
                part.question.label()
            ));
        }
        Answer {
            question: part.question,
            events,
            complete,
            capped,
        }
    }
}
