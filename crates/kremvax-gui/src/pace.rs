//! When the window syncs by itself (`docs/design/short-check.md`, section 8).
//!
//! While it is in front, every 5 minutes. In the background, every hour,
//! since nothing there tells of new posts anyway, and at once when the user
//! comes back to it. Each time, most of that is a short check, and now and
//! then it asks about the groups in full.

use std::time::Duration;

use kremvax_client::Timestamp;

/// How often to look whether it is time. Short, so that it is soon enough
/// after the user comes back or the computer wakes up.
pub const TICK: Duration = Duration::from_secs(60);

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const IN_FRONT: u64 = 5 * MINUTE;
const BEHIND: u64 = HOUR;
/// A sync this recent will do, this window's or another program's.
const JUST_NOW: u64 = 2 * MINUTE;
/// Midnight UTC on 2027-02-01. Until then groups are asked about in full
/// every hour, to see what the checks miss.
const HOURLY_UNTIL: u64 = 1_801_440_000;

/// Whether `at` is less than `secs` before `now`. A time later than now
/// comes from a clock that was fast, and counts for nothing.
fn within(secs: u64, at: Option<Timestamp>, now: Timestamp) -> bool {
    at.is_some_and(|at| at <= now && now.as_secs() - at.as_secs() < secs)
}

/// Whether it is time for the next sync, when the last one began at `last`.
pub fn is_due(in_front: bool, last: Option<Timestamp>, now: Timestamp) -> bool {
    !within(if in_front { IN_FRONT } else { BEHIND }, last, now)
}

/// Whether a sync at `at` is so recent that another would bring nothing.
pub fn just_now(at: Option<Timestamp>, now: Timestamp) -> bool {
    within(JUST_NOW, at, now)
}

/// How old a relay's last full answer about a group may get.
pub fn whole_after(now: Timestamp) -> Duration {
    Duration::from_secs(if now.as_secs() < HOURLY_UNTIL {
        HOUR
    } else {
        24 * HOUR
    })
}

/// The same in words: `every hour`.
pub fn how_often_whole(now: Timestamp) -> &'static str {
    if whole_after(now).as_secs() == HOUR {
        "every hour"
    } else {
        "once a day"
    }
}

#[cfg(test)]
mod tests {
    use kremvax_client::view::utc_date;

    use super::*;

    const NOW: u64 = 1_799_000_000;

    fn now() -> Timestamp {
        Timestamp::from(NOW)
    }

    fn ago(secs: u64) -> Option<Timestamp> {
        Some(Timestamp::from(NOW - secs))
    }

    #[test]
    fn it_syncs_often_in_front_and_rarely_behind() {
        for in_front in [true, false] {
            assert!(is_due(in_front, None, now()), "at the start");
            assert!(!is_due(in_front, ago(299), now()));
            assert!(is_due(in_front, ago(3_600), now()));
            // The clock was fast, and then set right.
            let ahead = Some(Timestamp::from(NOW + 60));
            assert!(is_due(in_front, ahead, now()));
        }
        assert!(is_due(true, ago(300), now()));
        assert!(!is_due(false, ago(300), now()));
        assert!(!is_due(false, ago(3_599), now()));
    }

    #[test]
    fn a_sync_of_the_last_two_minutes_will_do() {
        assert!(just_now(ago(0), now()));
        assert!(just_now(ago(119), now()));
        assert!(!just_now(ago(120), now()));
        assert!(!just_now(None, now()));
        assert!(!just_now(Some(Timestamp::from(NOW + 60)), now()));
    }

    #[test]
    fn groups_are_asked_about_every_hour_until_february() {
        let end = Timestamp::from(HOURLY_UNTIL);
        assert_eq!(utc_date(end), "2027-02-01");
        assert_eq!(utc_date(Timestamp::from(HOURLY_UNTIL - 1)), "2027-01-31");
        assert_eq!(whole_after(now()), Duration::from_secs(HOUR));
        assert_eq!(how_often_whole(now()), "every hour");
        assert_eq!(whole_after(end), Duration::from_secs(24 * HOUR));
        assert_eq!(how_often_whole(end), "once a day");
    }
}
