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
//! All relays are asked at the same time. What they sent is stored once all
//! of them have answered or run out of time, posts before the likes of them,
//! so that it doesn't matter which relay has which.

use futures::future::join_all;
use kremvax_core::GroupName;
use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::asked::{CheckQuestion, Rule, What};
use crate::error::Result;
use crate::store::{CHUNK, profiles_filter, tagged_filter};
use crate::sync::{DRIFT_SECS, Found, RelayPass, RelayReport, SyncOptions, back, latest_allowed};
use crate::traffic::Question;
use crate::trust;

/// Groups named in one question: as many as relays take.
const GROUPS: usize = 2_000;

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
}

/// The people a check asks about.
struct Circle {
    /// Whose trust lists count, and the user.
    lists: Vec<PublicKey>,
    /// The user, everyone trusted, and those the user chose not to trust.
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
    /// them at the same time, and store what they sent.
    pub(crate) async fn check(
        &self,
        client: &Client,
        opts: &SyncOptions,
        groups: &[GroupName],
        relays: &mut [RelayReport],
        found: &mut Found,
    ) -> Result<()> {
        let now = Timestamp::now();
        let parts = questions(&self.public_key(), groups, &self.circle().await?);

        let connected = relays.iter_mut().filter(|r| r.connected);
        let asking = connected.map(async |relay| {
            let before = relay.traffic.total().waited;
            let answers = self.ask_relay(client, opts, &parts, relay, now).await?;
            let waited = relay.traffic.total().waited - before;
            Ok::<_, crate::Error>((relay, answers, waited))
        });
        let asked: Result<Vec<_>> = join_all(asking).await.into_iter().collect();
        let mut asked = asked?;
        // All of them were asked at once, so only the slowest was waited for.
        let slowest = asked.iter().map(|(.., waited)| *waited).enumerate();
        let slowest = slowest.max_by_key(|(_, waited)| *waited).map(|(ix, _)| ix);
        for (ix, (relay, _, waited)) in asked.iter_mut().enumerate() {
            if Some(ix) != slowest {
                relay.traffic.shared(*waited);
            }
        }

        // What a like or a deletion request is about comes before it.
        for stage in [
            &[Kind::Comment][..],
            &[Kind::Reaction],
            &[Kind::EventDeletion],
            &[trust::TRUST_LIST_KIND, Kind::Metadata],
        ] {
            for (relay, answers, _) in &mut asked {
                let sent = answers.iter().flat_map(|a| &a.events);
                let these: Vec<Event> = sent.filter(|e| stage.contains(&e.kind)).cloned().collect();
                let url = relay.url.clone();
                let mut pass = RelayPass::new(self, client, &url, opts, relay, found);
                pass.accept_from(Question::ShortCheck, these).await?;
            }
        }

        // Now that it is stored, the next check goes on from here.
        for (relay, answers, _) in &asked {
            for question in CheckQuestion::ALL {
                let mut parts = answers.iter().filter(|a| a.question == question).peekable();
                if parts.peek().is_some() && parts.all(|a| a.complete) {
                    let at = back(now, DRIFT_SECS);
                    let what = [What::Question(question)];
                    self.state.answered(&relay.url, &what, at, now)?;
                }
            }
        }
        Ok(())
    }

    /// Ask one relay the questions, one after another.
    async fn ask_relay(
        &self,
        client: &Client,
        opts: &SyncOptions,
        parts: &[Part],
        relay: &mut RelayReport,
        now: Timestamp,
    ) -> Result<Vec<Answer>> {
        let url = relay.url.clone();
        let whats: Vec<What> = parts.iter().map(|p| What::Question(p.question)).collect();
        let rule = Rule {
            now,
            after_secs: 0,
            by_timer: false,
        };
        let mut from = Vec::with_capacity(parts.len());
        for times in self.state.asked_each(&url, &whats)? {
            from.push(rule.check_from(times, DRIFT_SECS));
        }
        self.state.tried(&url, &whats, now)?;
        // Noted already, so that a question the relay refuses the first time
        // is asked from here on the next time too.
        for (what, from) in whats.iter().zip(&from) {
            self.state
                .answered(&url, std::slice::from_ref(what), *from, now)?;
        }
        // Nothing is stored here yet.
        let mut nothing = Found::default();
        let mut pass = RelayPass::new(self, client, &url, opts, relay, &mut nothing);
        let mut answers = Vec::with_capacity(parts.len());
        for (part, from) in parts.iter().zip(from) {
            pass.check = Some(part.question);
            let filter = part.filter.clone().since(from).until(latest_allowed());
            let (events, complete, _) = pass.fetch_up_to(filter, opts.max_checked).await;
            answers.push(Answer {
                question: part.question,
                events,
                complete,
            });
        }
        Ok(answers)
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
        let mut everyone = vec![me];
        everyone.extend(web.people());
        everyone.extend(self.state.distrusts()?.into_iter().map(|(pk, _)| pk));
        Ok(Circle { lists, everyone })
    }
}
