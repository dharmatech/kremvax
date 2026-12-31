//! Asking one relay which of our posts it has. Nothing here sends a post.
//!
//! There are two ways:
//!
//! - **Negentropy** (NIP-77): we send a fingerprint of our posts, and the
//!   relay and we narrow down where it differs from its own. It takes
//!   almost no traffic, and also finds posts the relay has and we lack.
//!   Many relays don't offer it.
//! - **By id**: we list the ids of our posts, 200 to a request, and the
//!   relay sends back the posts it has. Every relay can do it, but it
//!   costs a download of everything asked about.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use nostr_sdk::prelude::*;

/// How many ids go in one request. Many relays return at most 500 posts to
/// a request, so more would make posts look missing. 200 ids are 13 KB,
/// which fits the message limits relays announce.
pub const BATCH: usize = 200;
/// The `limit` of a request. Without one, some relays return only 100.
const LIMIT: usize = 500;
/// How many times to go through what hasn't come back. Each time must
/// bring something, so an ordinary relay needs one or two.
const MAX_PASSES: usize = 5;
/// Up to this many requests go out one second apart; more, ten seconds.
const FEW: usize = 5;

/// Which posts to ask about.
#[derive(Debug, Clone, Default)]
pub struct Question {
    pub ids: Vec<EventId>,
    /// For a comparison, what both sides compare: the posts this matches.
    pub filter: Filter,
    /// Every post we hold that `filter` matches, with those not in `ids`.
    /// Without them, the relay's copies would look like posts we lack.
    pub everything: Vec<(EventId, Timestamp)>,
}

/// How the relay was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Negentropy,
    ById,
}

/// What a relay said about our posts.
#[derive(Debug, Clone)]
pub struct Answer {
    pub how: How,
    /// Those of [`Question::ids`] it doesn't have.
    pub lacks: HashSet<EventId>,
    /// Posts it has and we don't. `None` when asked by id, which can't tell.
    pub extra: Option<HashSet<EventId>>,
}

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// It couldn't be reached, or the connection broke.
    NotReached(String),
    /// It answered, and the answer was no.
    Refused(String),
    /// It didn't finish answering in time, or not in full.
    Unfinished(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReached(why) => write!(f, "not reached: {why}"),
            Self::Refused(why) => write!(f, "refused: {why}"),
            Self::Unfinished(why) => write!(f, "no answer: {why}"),
        }
    }
}

/// What came of asking by negentropy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Negentropy {
    Works,
    /// The relay said something else, such as that it is switched off.
    NotOffered,
    /// It said nothing at all. It may be busy, or need longer.
    Silent,
}

/// One check: what was found, and what it cost.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub result: Result<Answer, Failure>,
    /// What came of negentropy, if this check tried it.
    pub negentropy: Option<Negentropy>,
    /// Questions asked, a comparison counting as one.
    pub questions: usize,
    /// From being connected to the last answer, with the pauses between.
    pub took: Duration,
    pub bytes_up: usize,
    pub bytes_down: usize,
}

/// How long to wait. Tests wait less.
#[derive(Debug, Clone)]
pub struct Waits {
    /// For a connection, and for each answer.
    pub answer: Duration,
    /// For the first sign that a relay understands negentropy.
    pub negentropy: Duration,
    /// Between requests, when there are up to [`FEW`] and when there are more.
    pub between: (Duration, Duration),
}

impl Waits {
    /// Gives negentropy much longer, for a relay that was silent.
    pub fn patient() -> Self {
        Self {
            negentropy: Duration::from_secs(30),
            ..Self::default()
        }
    }
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            answer: Duration::from_secs(15),
            negentropy: Duration::from_secs(5),
            between: (Duration::from_secs(1), Duration::from_secs(10)),
        }
    }
}

/// What asking by id would cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    pub requests: usize,
    pub bytes_up: usize,
    /// If the relay has every post.
    pub bytes_down: usize,
    pub waiting: Duration,
}

/// Work out [`Cost`] without asking anyone.
pub fn cost_by_id<'a>(posts: impl IntoIterator<Item = &'a Event>, waits: &Waits) -> Cost {
    let (mut count, mut bytes_down) = (0, 0);
    for post in posts {
        count += 1;
        // The post, and the `["EVENT","…",…]` around it.
        bytes_down += post.as_json().len() + 46;
    }
    let requests = usize::div_ceil(count, BATCH);
    Cost {
        requests,
        // An id is 64 digits, two quotes and a comma.
        bytes_up: count * 67 + requests * 80,
        bytes_down,
        waiting: between(requests, waits) * requests.saturating_sub(1) as u32,
    }
}

fn between(requests: usize, waits: &Waits) -> Duration {
    if requests <= FEW {
        waits.between.0
    } else {
        waits.between.1
    }
}

/// Connect to a relay, without trying again by itself when that fails or
/// the connection breaks.
pub async fn connect(url: &RelayUrl, waits: &Waits) -> Result<Relay, Failure> {
    // Without a signer, so it can't log in to a relay as the user.
    let relay = Relay::builder(url.clone())
        .opts(RelayOptions::default().reconnect(false))
        .build();
    match relay.try_connect().timeout(waits.answer).await {
        Ok(()) => Ok(relay),
        Err(e) => Err(Failure::NotReached(e.to_string())),
    }
}

/// Ask `url` which of our posts it has: by negentropy if `try_negentropy`,
/// and by id if not, or if the relay doesn't offer it. Connects once, and
/// doesn't try again when something fails. `progress` is told of each
/// request by id: which one it is, and of how many.
pub async fn check(
    url: &RelayUrl,
    question: &Question,
    try_negentropy: bool,
    waits: &Waits,
    progress: impl FnMut(usize, usize),
) -> Outcome {
    let relay = match connect(url, waits).await {
        Ok(relay) => relay,
        Err(failure) => {
            return Outcome {
                result: Err(failure),
                negentropy: None,
                questions: 0,
                took: Duration::ZERO,
                bytes_up: 0,
                bytes_down: 0,
            };
        }
    };
    let mut asking = Asking {
        relay: &relay,
        question,
        waits,
        questions: 0,
        negentropy: None,
    };
    let started = Instant::now();
    let result = asking.run(try_negentropy, progress).await;
    let took = started.elapsed();
    let outcome = Outcome {
        result,
        negentropy: asking.negentropy,
        questions: asking.questions,
        took,
        bytes_up: relay.stats().bytes_sent(),
        bytes_down: relay.stats().bytes_received(),
    };
    relay.shutdown();
    outcome
}

struct Asking<'a> {
    relay: &'a Relay,
    question: &'a Question,
    waits: &'a Waits,
    questions: usize,
    negentropy: Option<Negentropy>,
}

impl Asking<'_> {
    async fn run(
        &mut self,
        try_negentropy: bool,
        progress: impl FnMut(usize, usize),
    ) -> Result<Answer, Failure> {
        if try_negentropy && let Some(answer) = self.compare().await? {
            return Ok(answer);
        }
        self.by_id(progress).await
    }

    /// Ask by negentropy. `None` if the relay doesn't offer it.
    async fn compare(&mut self) -> Result<Option<Answer>, Failure> {
        self.questions += 1;
        let before = self.relay.stats().bytes_received();
        let opts = SyncOptions::default()
            .initial_timeout(self.waits.negentropy)
            .idle_timeout(self.waits.answer)
            // Compare only: neither send nor fetch a post.
            .dry_run();
        let compared = self
            .relay
            .sync(self.question.filter.clone())
            .items(self.question.everything.iter().copied())
            .opts(opts)
            .await;
        match compared {
            Ok(found) => {
                self.negentropy = Some(Negentropy::Works);
                Ok(Some(Answer {
                    how: How::Negentropy,
                    lacks: self
                        .question
                        .ids
                        .iter()
                        .copied()
                        .filter(|id| found.local.contains(id))
                        .collect(),
                    extra: Some(found.remote),
                }))
            }
            Err(e) if !self.connected() => Err(Failure::NotReached(e.to_string())),
            Err(e) => match e.kind() {
                // It said why, such as that we ask too much. Asking more
                // would be rude.
                ErrorKind::Rejected => Err(Failure::Refused(e.to_string())),
                // It doesn't know the question. Some relays say so in a
                // way the library doesn't recognize, and it waits in vain:
                // then only what came in meanwhile tells it from silence.
                kind => {
                    let silent =
                        kind == ErrorKind::Timeout && self.relay.stats().bytes_received() == before;
                    self.negentropy = Some(match silent {
                        true => Negentropy::Silent,
                        false => Negentropy::NotOffered,
                    });
                    Ok(None)
                }
            },
        }
    }

    /// Ask for the posts themselves, and see which don't come.
    async fn by_id(&mut self, mut progress: impl FnMut(usize, usize)) -> Result<Answer, Failure> {
        let mut left = self.question.ids.clone();
        let pause = between(left.len().div_ceil(BATCH), self.waits);
        let mut first = true;
        for _ in 0..MAX_PASSES {
            let mut got: HashSet<EventId> = HashSet::new();
            let requests = left.len().div_ceil(BATCH);
            for (i, batch) in left.chunks(BATCH).enumerate() {
                if !std::mem::take(&mut first) {
                    tokio::time::sleep(pause).await;
                }
                progress(i + 1, requests);
                got.extend(self.request(batch).await?);
            }
            left.retain(|id| !got.contains(id));
            // A relay may send fewer posts than it has, so what is left is
            // asked about again, until that brings nothing.
            if left.is_empty() || got.is_empty() {
                return Ok(Answer {
                    how: How::ById,
                    lacks: left.into_iter().collect(),
                    extra: None,
                });
            }
        }
        Err(Failure::Unfinished(
            "it sends only a few posts at a time".into(),
        ))
    }

    /// One request: which of these posts does the relay send?
    async fn request(&mut self, ids: &[EventId]) -> Result<Vec<EventId>, Failure> {
        self.questions += 1;
        let started = Instant::now();
        let filter = Filter::new().ids(ids.iter().copied()).limit(LIMIT);
        let answer = self
            .relay
            .fetch_events(filter)
            .timeout(self.waits.answer)
            .await;
        // The library gives what it has when the time is up, or when the
        // connection breaks. Neither is an answer.
        if !self.connected() {
            return Err(Failure::NotReached("the connection broke".into()));
        }
        match answer {
            Ok(_) if started.elapsed() >= self.waits.answer => Err(Failure::Unfinished(format!(
                "no full answer in {} seconds",
                self.waits.answer.as_secs()
            ))),
            Ok(events) => Ok(events
                .into_iter()
                .map(|e| e.id)
                .filter(|id| ids.contains(id))
                .collect()),
            Err(e) if e.kind() == ErrorKind::Rejected => Err(Failure::Refused(e.to_string())),
            Err(e) => Err(Failure::Unfinished(e.to_string())),
        }
    }

    fn connected(&self) -> bool {
        self.relay.status() == RelayStatus::Connected
    }
}
