//! When each relay was asked about what, and when it is due to be asked
//! again (`docs/design/short-check.md`, sections 1 and 2).
//!
//! A short check asks every relay what is new by name, and is quick. What it
//! can't find, a whole sync does: it asks about each group in full, by the
//! ids of what is stored here. That takes long, so it happens once a day for
//! each relay and group. The table `asked` in the state database remembers
//! the times, and [`Rule`] says what follows from them.
//!
//! Only a full answer counts. What a relay refused, or didn't finish, stays
//! due, and a sync that a timer starts then leaves it alone for
//! [`LEAVE_ALONE_SECS`].

use kremvax_core::GroupName;
use nostr_sdk::prelude::*;

/// The longest that anything goes without being asked about in full, and the
/// furthest back that a short check looks.
pub const DAY_SECS: u64 = 24 * 60 * 60;
/// How long a sync that a timer starts leaves alone what a relay was asked
/// about and didn't answer in full.
pub const LEAVE_ALONE_SECS: u64 = 60 * 60;

/// The questions of a short check. Each has a time of its own for each
/// relay, so that one a relay always refuses doesn't hold back the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CheckQuestion {
    /// Posts that answer one of the user's.
    RepliesToYou,
    /// Posts in threads the user started.
    YourThreads,
    /// Likes of the user's posts, wherever they are.
    LikesOfYours,
    /// Posts and deletion requests with the name of a group.
    Posts,
    /// Likes with the name of a group.
    Likes,
    /// Threads in a group, from clients that write no index tags too.
    Threads,
    TrustLists,
    Profiles,
}

impl CheckQuestion {
    pub const ALL: [Self; 8] = [
        Self::RepliesToYou,
        Self::YourThreads,
        Self::LikesOfYours,
        Self::Posts,
        Self::Likes,
        Self::Threads,
        Self::TrustLists,
        Self::Profiles,
    ];

    /// A name for programs, which never changes: it is in the database.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RepliesToYou => "replies_to_you",
            Self::YourThreads => "your_threads",
            Self::LikesOfYours => "likes_of_yours",
            Self::Posts => "posts",
            Self::Likes => "likes",
            Self::Threads => "threads",
            Self::TrustLists => "trust_lists",
            Self::Profiles => "profiles",
        }
    }

    /// A name for people.
    pub fn label(self) -> &'static str {
        match self {
            Self::RepliesToYou => "replies to you",
            Self::YourThreads => "posts in your threads",
            Self::LikesOfYours => "likes of your posts",
            Self::Posts => "posts and deletions",
            Self::Likes => "likes",
            Self::Threads => "threads",
            Self::TrustLists => "trust lists",
            Self::Profiles => "profiles",
        }
    }

    /// Whether it is about the user, and not about the groups or people they
    /// chose.
    pub fn is_about_you(self) -> bool {
        matches!(
            self,
            Self::RepliesToYou | Self::YourThreads | Self::LikesOfYours
        )
    }

    /// Whether it is about the groups the user follows.
    pub fn is_about_groups(self) -> bool {
        matches!(self, Self::Posts | Self::Likes | Self::Threads)
    }
}

/// Something a relay is asked about, as a row of the table `asked`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum What {
    /// A question of the short check. Its time is the one to ask from next;
    /// for the others, it is when the last full answer began.
    Question(CheckQuestion),
    /// Everything in a group.
    Group(GroupName),
    /// Replies to the user, their own profile and trust list, and likes of
    /// their posts in groups they don't follow.
    You,
    /// Profiles and trust lists of everyone the user trusts, or chose not to.
    People,
    /// One person's trust list. That it was ever asked for in full is
    /// forgotten when the list stops counting.
    List(PublicKey),
    /// One person's profile.
    Profile(PublicKey),
}

impl What {
    /// How the table has it.
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Question(question) => format!("{CHECK}{}", question.as_str()),
            Self::Group(group) => group.identifier(),
            Self::You => "you".to_string(),
            Self::People => "people".to_string(),
            Self::List(pk) => format!("{LIST}{}", pk.to_hex()),
            Self::Profile(pk) => format!("{PROFILE}{}", pk.to_hex()),
        }
    }
}

/// What the keys of [`What::Question`], [`What::List`] and [`What::Profile`]
/// begin with.
pub(crate) const CHECK: &str = "check ";
pub(crate) const LIST: &str = "list ";
pub(crate) const PROFILE: &str = "profile ";

/// What the table says of one relay and one thing to ask about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Times {
    /// See [`What`]. `None` if the relay never answered in full, and zero if
    /// it has to be asked again at once, because a flood cut a check short.
    pub at: Option<Timestamp>,
    /// When it was last asked, whatever came of it.
    pub tried: Option<Timestamp>,
}

/// Whether something is to be asked about in full now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// The relay answered in full not long ago.
    NotDue,
    Now {
        /// Whether it is the first time, or the first since the user followed
        /// the group: what comes then isn't something the checks missed.
        first: bool,
    },
    /// It is due, but the relay was asked not long ago and didn't answer in
    /// full, so it is left alone until then.
    Later(Timestamp),
}

/// What is due, for one sync.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub now: Timestamp,
    /// How old, in seconds, the last full answer may get. At most
    /// [`DAY_SECS`]: checks look back no further, so anything between would be
    /// lost. Zero makes everything due.
    pub after_secs: u64,
    /// Whether a timer started the sync, and not the user.
    pub by_timer: bool,
}

impl Rule {
    /// Whether something with these `times` is due. `since` is when the user
    /// followed the group, if it is one: an answer from before that doesn't
    /// count, since no check has asked about the group in between.
    pub fn turn(&self, times: Times, since: Option<Timestamp>) -> Turn {
        // A time later than now comes from a clock that was fast. Counting it
        // would mean asking nothing until then, and a group followed "later"
        // would be due at every sync until then.
        let since = since.filter(|t| *t <= self.now).unwrap_or_default();
        let counts = |t: &Timestamp| *t <= self.now && *t >= since;
        // Zero, after a flood, is before any time the user followed a group.
        let again = times.at == Some(Timestamp::zero());
        let at = times.at.filter(counts);
        let old = |t: Timestamp| t.as_secs() + self.after_secs.min(DAY_SECS) <= self.now.as_secs();
        if at.is_some_and(|t| !old(t)) {
            return Turn::NotDue;
        }
        if let Some(tried) = times.tried.filter(counts) {
            let until = tried + LEAVE_ALONE_SECS;
            if self.by_timer && until > self.now {
                return Turn::Later(until);
            }
        }
        Turn::Now {
            first: at.is_none() && !again,
        }
    }

    /// Whether something is due that is asked for once and then only for
    /// changes, as people's profiles and trust lists are.
    pub fn once(&self, times: Times) -> Turn {
        match times.at {
            Some(at) if at <= self.now => Turn::NotDue,
            _ => self.turn(Times { at: None, ..times }, None),
        }
    }

    /// From when a short check asks a question with these `times`: where it
    /// was left off, but not further back than a day, when everything is due
    /// anyway and would come twice. The first time, as far back as `margin`
    /// seconds, for the same reason.
    pub fn check_from(&self, times: Times, margin: u64) -> Timestamp {
        let back = |secs| Timestamp::from(self.now.as_secs().saturating_sub(secs));
        match times.at.filter(|t| *t <= self.now) {
            Some(at) => at.max(back(DAY_SECS)),
            None => back(margin),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 60 * 60;
    const NOW: u64 = 1_767_225_600;

    fn ago(secs: u64) -> Option<Timestamp> {
        Some(Timestamp::from(NOW - secs))
    }

    fn ahead(secs: u64) -> Option<Timestamp> {
        Some(Timestamp::from(NOW + secs))
    }

    fn times(at: Option<Timestamp>, tried: Option<Timestamp>) -> Times {
        Times { at, tried }
    }

    fn rule(after_secs: u64, by_timer: bool) -> Rule {
        Rule {
            now: Timestamp::from(NOW),
            after_secs,
            by_timer,
        }
    }

    const FIRST: Turn = Turn::Now { first: true };
    const AGAIN: Turn = Turn::Now { first: false };

    #[test]
    fn a_group_is_due_when_the_last_full_answer_is_a_day_old() {
        let daily = rule(DAY_SECS, false);
        let asked = |secs| daily.turn(times(ago(secs), ago(secs)), ago(30 * DAY_SECS));
        assert_eq!(daily.turn(Times::default(), ago(5)), FIRST, "never asked");
        assert_eq!(asked(0), Turn::NotDue);
        assert_eq!(asked(DAY_SECS - 1), Turn::NotDue);
        assert_eq!(asked(DAY_SECS), AGAIN);
        assert_eq!(asked(9 * DAY_SECS), AGAIN);

        // The window asks every hour, at first.
        let hourly = rule(HOUR, true);
        let asked = |secs| hourly.turn(times(ago(secs), ago(secs)), None);
        assert_eq!(asked(HOUR - 1), Turn::NotDue);
        assert_eq!(asked(HOUR), AGAIN);

        // Never less often than daily, whatever is set.
        let yearly = rule(365 * DAY_SECS, false);
        assert_eq!(yearly.turn(times(ago(DAY_SECS), None), None), AGAIN);
        // And always, when everything is asked for.
        let whole = rule(0, false);
        assert_eq!(whole.turn(times(ago(0), ago(0)), None), AGAIN);
    }

    #[test]
    fn a_group_followed_again_is_due_at_once() {
        for by_timer in [false, true] {
            let rule = rule(DAY_SECS, by_timer);
            let asked = times(ago(600), ago(600));
            assert_eq!(rule.turn(asked, ago(700)), Turn::NotDue);
            assert_eq!(rule.turn(asked, ago(599)), FIRST);
            // Times have whole seconds. A sync right after following a group
            // may have the same one.
            assert_eq!(rule.turn(asked, ago(600)), Turn::NotDue);
        }
    }

    #[test]
    fn what_was_not_answered_waits_an_hour_for_a_timer_only() {
        for at in [None, ago(2 * DAY_SECS), Some(Timestamp::zero())] {
            let asked = |by_timer, secs| rule(HOUR, by_timer).turn(times(at, ago(secs)), None);
            let until = Turn::Later(Timestamp::from(NOW - 600 + HOUR));
            assert_eq!(asked(true, 600), until);
            assert!(matches!(asked(true, HOUR), Turn::Now { .. }));
            // The user tries again at once, as after the Wi-Fi dropped.
            assert!(matches!(asked(false, 600), Turn::Now { .. }));
        }
    }

    #[test]
    fn a_flood_makes_a_group_due_that_was_asked_about_before() {
        let times = times(Some(Timestamp::zero()), ago(2 * HOUR));
        assert_eq!(rule(DAY_SECS, true).turn(times, ago(DAY_SECS)), AGAIN);
    }

    #[test]
    fn times_from_a_clock_that_was_fast_do_not_count() {
        let rule = rule(DAY_SECS, true);
        let asked = times(ahead(DAY_SECS), ahead(DAY_SECS));
        assert_eq!(rule.turn(asked, None), FIRST);
        // Nor does having followed a group tomorrow, which would make it due
        // at every sync until then.
        let asked = times(ago(60), ago(60));
        assert_eq!(rule.turn(asked, ahead(DAY_SECS)), Turn::NotDue);
    }

    #[test]
    fn a_profile_is_asked_for_once() {
        let timer = rule(HOUR, true);
        assert_eq!(timer.once(Times::default()), FIRST);
        assert_eq!(timer.once(times(ago(90 * DAY_SECS), None)), Turn::NotDue);
        assert!(matches!(timer.once(times(None, ago(60))), Turn::Later(_)));
        assert_eq!(rule(HOUR, false).once(times(None, ago(60))), FIRST);
        assert_eq!(timer.once(times(ahead(60), ahead(60))), FIRST);
    }

    #[test]
    fn a_check_goes_on_where_the_last_was_left_off() {
        let rule = rule(DAY_SECS, false);
        let from = |at| NOW - rule.check_from(times(at, None), 600).as_secs();
        assert_eq!(from(ago(900)), 900);
        assert_eq!(from(ago(0)), 0);
        assert_eq!(from(None), 600, "the first time");
        assert_eq!(from(ago(3 * DAY_SECS)), DAY_SECS, "after a longer break");
        assert_eq!(from(ahead(60)), 600, "a clock that was fast");
    }
}
