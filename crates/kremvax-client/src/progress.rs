//! What a sync is doing, told while it does it.
//!
//! [`SyncReport`](crate::SyncReport) says what a sync did once it is over,
//! and with a slow relay that can take a while. A [`Listener`] in
//! [`SyncOptions::progress`](crate::SyncOptions::progress) hears of each
//! step as it happens: each connection, each question and its answer, and
//! each post sent. Listening asks nothing more of a relay, and a sync does
//! the same with a listener as without.
//!
//! Each [`Progress`] names its relay and is complete in itself: steps of
//! several relays come mixed, as those of connecting and of a short check
//! do.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use kremvax_core::GroupName;
use nostr_sdk::prelude::RelayUrl;

use crate::asked::CheckQuestion;
use crate::traffic::Question;

/// A step of a sync, with one relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub relay: RelayUrl,
    pub step: Step,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Opening the connection. All relays are connected to at once, and
    /// none is asked anything before the last has answered or failed.
    Connecting,
    /// Connected, or not, for this reason. Then there are no more steps with
    /// this relay.
    Connected {
        took: Duration,
        problem: Option<String>,
    },
    /// A short check begins, of so many questions, or more if an answer
    /// comes in pages or there is a flood. All relays are asked at once.
    Checking { questions: usize },
    /// A question goes out. Its [`Step::Answered`] is the next step with
    /// this relay, except in a short check: there, all questions go out
    /// together, and the answers come in any order.
    Asking(Asked),
    /// The answer came, in full unless there was a `problem`.
    Answered {
        asked: Asked,
        /// Items the relay sent, whether new or not.
        items: usize,
        took: Duration,
        problem: Option<String>,
    },
    /// What came with the last answers was checked and stored. Only when
    /// there was something.
    Stored {
        /// Items stored for the first time.
        new: usize,
        /// Items already here.
        duplicates: usize,
    },
    /// Offering the relay something of the user's: a post, a like, their
    /// profile and so on. Its [`Step::Offered`] is the next step with this
    /// relay.
    Offering,
    /// The relay took it, or didn't, for this reason. What goes to several
    /// relays at once takes as long as the slowest of them.
    Offered {
        took: Duration,
        problem: Option<String>,
    },
}

/// A question to a relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub question: Question,
    /// Which question of the short check it is, if it is one.
    pub check: Option<CheckQuestion>,
    /// The group it is about, for those asked group by group.
    pub group: Option<InGroup>,
}

/// One of the groups a sync goes through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InGroup {
    pub name: GroupName,
    /// Which one it is, from 1, and how many there are.
    pub number: usize,
    pub of: usize,
}

type Hear = dyn Fn(Progress) + Send + Sync;

/// Someone who hears of each step, or nobody, which is the default.
///
/// It is called in the middle of the sync, which waits for it to return.
#[derive(Clone, Default)]
pub struct Listener(Option<Arc<Hear>>);

impl Listener {
    pub fn new(hear: impl Fn(Progress) + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(hear)))
    }

    pub(crate) fn tell(&self, relay: &RelayUrl, step: impl FnOnce() -> Step) {
        if let Some(hear) = &self.0 {
            hear(Progress {
                relay: relay.clone(),
                step: step(),
            });
        }
    }
}

impl fmt::Debug for Listener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Some(_) => "Listener(someone)",
            None => "Listener(nobody)",
        })
    }
}
