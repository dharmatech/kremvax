//! Sending posts a relay lacks, slowly.
//!
//! Nostr has no message for several posts: each goes by itself, and the
//! relay answers yes or no to each. What relays limit is how many posts an
//! address sends, not how large they are. The strictest default we found
//! is khatru's: 10 at once, then 2 every 3 minutes. [`Pace::default`]
//! stays below that.
//!
//! For now this sends only to relays on this computer, and to the few in
//! [`OPEN_TO`] ([`allowed`]).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nostr_sdk::prelude::*;

use crate::ask::{Failure, Waits, connect};
use crate::local::Result;

/// Relays elsewhere that we have decided to try sending to.
///
/// - `nostr.data.haus`, 2026-12-30: strfry, lists negentropy. A few posts
///   at a time, all of them the user's own to begin with.
pub const OPEN_TO: [&str; 1] = ["wss://nostr.data.haus"];

/// Whether posts may be sent to this relay: one on this computer, or one
/// in [`OPEN_TO`].
pub fn allowed(url: &RelayUrl) -> bool {
    url.is_localhost() || OPEN_TO.contains(&url.as_str_without_trailing_slash())
}

/// Whether posts may go to this relay at this pace. Only relays on this
/// computer get them faster than [`Pace::default`].
pub fn slow_enough(url: &RelayUrl, pace: &Pace) -> bool {
    let usual = Pace::default();
    url.is_localhost() || (pace.every >= usual.every && pace.at_once <= usual.at_once)
}

/// How fast posts go out: a few at once, then one at a time.
///
/// It is kept as one point in time per relay, the time when a full
/// `at_once` may go again. That lasts between runs, so stopping and
/// starting again doesn't send faster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    pub at_once: u32,
    pub every: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            at_once: 5,
            every: Duration::from_secs(120),
        }
    }
}

impl Pace {
    fn every(&self) -> u64 {
        self.every.as_millis() as u64
    }

    /// When the next post may go. Times are Unix times in milliseconds.
    pub fn next(&self, rested_at: u64, now: u64) -> u64 {
        let ahead = u64::from(self.at_once.saturating_sub(1)) * self.every();
        now.max(rested_at.saturating_sub(ahead))
    }

    /// The new `rested_at` once a post has gone.
    pub fn sent(&self, rested_at: u64, now: u64) -> u64 {
        rested_at.max(now) + self.every()
    }

    /// The new `rested_at` after a refusal: the next post waits as long as
    /// `at_once` posts and one more would take, and then goes alone.
    pub fn refused(&self, now: u64) -> u64 {
        now + 2 * u64::from(self.at_once) * self.every()
    }

    /// How long until the last of `posts` posts goes.
    pub fn duration(&self, posts: usize, rested_at: u64, now: u64) -> Duration {
        let (mut rested_at, mut at) = (rested_at, now);
        for _ in 0..posts {
            at = self.next(rested_at, at);
            rested_at = self.sent(rested_at, at);
        }
        Duration::from_millis(at - now)
    }
}

/// Now, as a Unix time in milliseconds.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What the relay said yes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    New,
    /// It had the post already.
    Had,
}

/// Keeps the books while posts go out, which can take hours.
pub trait Books {
    /// Whether this should still go. It may have been deleted meanwhile.
    fn wanted(&mut self, event: &Event) -> Result<bool>;
    /// See [`Pace`]. Kept before each post goes, not after, so that a post
    /// counts even if the program is stopped before the answer.
    fn rested_at(&mut self) -> Result<u64>;
    fn set_rested_at(&mut self, at: u64) -> Result<()>;
    fn waiting(&mut self, wait: Duration);
    fn taken(&mut self, event: &Event, taken: Taken) -> Result<()>;
}

/// Send `events` in order, one at a time, waiting for each answer. Stops
/// at the first refusal, or when an answer doesn't come, and never sends
/// anything twice. The outer error is about our own files.
pub async fn send(
    url: &RelayUrl,
    events: &[Event],
    pace: Pace,
    waits: &Waits,
    books: &mut impl Books,
) -> Result<std::result::Result<(), Failure>> {
    if !allowed(url) {
        return Err("for now, posts are not sent to this relay".into());
    }
    if !slow_enough(url, &pace) {
        return Err("only relays on this computer are sent posts faster than usual".into());
    }
    let mut relay: Option<Relay> = None;
    for event in events {
        let wait = pace
            .next(books.rested_at()?, now_ms())
            .saturating_sub(now_ms());
        if wait > 0 {
            let wait = Duration::from_millis(wait);
            books.waiting(wait);
            tokio::time::sleep(wait).await;
        }
        if !books.wanted(event)? {
            continue;
        }
        // A relay may close a quiet connection between two posts. That is
        // no refusal, so connect again, once.
        let open = match relay.take() {
            Some(open) if open.status() == RelayStatus::Connected => open,
            _ => match connect(url, waits).await {
                Ok(open) => open,
                Err(failure) => return Ok(Err(failure)),
            },
        };
        let rested_at = pace.sent(books.rested_at()?, now_ms());
        books.set_rested_at(rested_at)?;
        let answer = open.send_event(event).ok_timeout(waits.answer).await;
        let failure = match answer {
            Ok(output) => {
                let had = output
                    .status()
                    .message()
                    .is_some_and(|m| m.starts_with("duplicate:"));
                books.taken(event, if had { Taken::Had } else { Taken::New })?;
                relay = Some(open);
                continue;
            }
            Err(e) if e.kind() == ErrorKind::Rejected => {
                let why = e.to_string();
                if why.starts_with("duplicate:") {
                    books.taken(event, Taken::Had)?;
                    relay = Some(open);
                    continue;
                }
                Failure::Refused(why)
            }
            Err(_) if open.status() != RelayStatus::Connected => {
                Failure::NotReached("it hung up instead of answering".into())
            }
            Err(e) => Failure::Unfinished(e.to_string()),
        };
        books.set_rested_at(pace.refused(now_ms()))?;
        open.shutdown();
        return Ok(Err(failure));
    }
    if let Some(open) = relay {
        open.shutdown();
    }
    Ok(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: u64 = 60_000;

    /// When each of `n` posts goes, in minutes from `now`.
    fn times(n: usize, mut rested_at: u64, now: u64) -> Vec<u64> {
        let pace = Pace::default();
        let mut at = now;
        (0..n)
            .map(|_| {
                at = pace.next(rested_at, at);
                rested_at = pace.sent(rested_at, at);
                (at - now) / MINUTE
            })
            .collect()
    }

    #[test]
    fn five_go_at_once_and_then_one_every_two_minutes() {
        let now = 1_000 * MINUTE;
        assert_eq!(times(8, 0, now), [0, 0, 0, 0, 0, 2, 4, 6]);
        let pace = Pace::default();
        assert_eq!(pace.duration(5, 0, now), Duration::ZERO);
        assert_eq!(pace.duration(13, 0, now), Duration::from_secs(16 * 60));
        assert_eq!(pace.duration(64, 0, now), Duration::from_secs(118 * 60));
    }

    #[test]
    fn starting_again_does_not_send_faster() {
        let (pace, start) = (Pace::default(), 1_000 * MINUTE);
        let mut rested_at = 0;
        for _ in 0..5 {
            rested_at = pace.sent(rested_at, start);
        }
        // A minute later the sixth still has a minute to wait. After four
        // minutes two may go, and after ten a full five.
        assert_eq!(times(2, rested_at, start + MINUTE), [1, 3]);
        assert_eq!(times(3, rested_at, start + 4 * MINUTE), [0, 0, 2]);
        assert_eq!(times(6, rested_at, start + 10 * MINUTE), [0, 0, 0, 0, 0, 2]);
    }

    #[test]
    fn a_refusal_is_followed_by_a_long_wait() {
        let now = 1_000 * MINUTE;
        assert_eq!(times(3, Pace::default().refused(now), now), [12, 14, 16]);
    }

    /// khatru's recommended defaults: a bucket of 10, two of which come
    /// back every 3 minutes, all at once.
    #[test]
    fn the_strictest_default_we_know_never_refuses() {
        let (mut used, mut returned) = (0i64, 0);
        for at in times(500, 0, 1_000 * MINUTE) {
            while returned < at / 3 {
                used = (used - 2).max(0);
                returned += 1;
            }
            used += 1;
            assert!(used <= 10, "refused after {at} minutes");
        }
    }

    #[test]
    fn few_relays_are_sent_to_and_others_only_slowly() {
        let fast = Pace {
            every: Duration::from_secs(1),
            ..Pace::default()
        };
        for (url, ok, ok_fast) in [
            ("ws://127.0.0.1:7777", true, true),
            ("ws://localhost:7777", true, true),
            ("ws://[::1]:7777", true, true),
            ("wss://nostr.data.haus", true, false),
            ("wss://nostr.data.haus/", true, false),
            ("ws://nostr.data.haus", false, false),
            ("wss://nostr.data.haus.example", false, false),
            ("ws://192.168.1.10:7777", false, false),
            ("ws://localhost.example:7777", false, false),
            ("wss://relay.example", false, false),
        ] {
            let url = RelayUrl::parse(url).unwrap();
            assert_eq!(allowed(&url), ok, "{url}");
            assert_eq!(slow_enough(&url, &fast), ok_fast, "{url}");
            assert!(slow_enough(&url, &Pace::default()));
        }
    }
}
