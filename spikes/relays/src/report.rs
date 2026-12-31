//! Results in words.

use std::time::Duration;

use nostr_sdk::prelude::*;

use kremvax_core::GroupName;

use crate::ask::{self, Outcome, Waits};
use crate::local::{Local, Parcel, clean};
use crate::results::{Checked, Results};
use crate::send::{Pace, now_ms};

/// The most missing posts named one by one.
const NAMED: usize = 10;
/// A download this large is worth a warning when it was done lately.
const LARGE: usize = 1_000_000;
const DAY: u64 = 24 * 60 * 60;

/// Everything known about every relay in Kremvax's settings.
pub fn status(local: &Local, results: &Results, now: Timestamp) -> String {
    let mut out = holding(local);
    out.push('\n');
    if local.relays.is_empty() {
        out.push_str("\nThere are no relays in Kremvax's settings.\n");
    }
    for url in &local.relays {
        out.push_str(&format!("\n{}\n", name(url)));
        out.push_str(&indented(relay(local, &results.relay(url), now)));
    }
    let backups = results.backup_urls();
    for url in backups.iter().filter(|b| !local.relays.contains(b)) {
        out.push_str(&format!("\n{} (backup)\n", name(url)));
        out.push_str(&indented(relay(local, &results.relay(url), now)));
    }
    out
}

fn indented(lines: Vec<String>) -> String {
    lines.iter().map(|line| format!("  {line}\n")).collect()
}

/// `64 posts in the 7 groups you follow, 34 of them yours`
fn holding(local: &Local) -> String {
    let groups = match local.groups.len() {
        1 => "group".to_string(),
        n => plural(n, "group"),
    };
    let mut out = format!(
        "{} in the {groups} you follow",
        plural(local.posts.len(), "post"),
    );
    if local.me.is_some() {
        let mine = local.posts.iter().filter(|e| local.mine(e)).count();
        out.push_str(&format!(", {mine} of them yours"));
    }
    out
}

/// What is known about one relay, a line at a time.
pub fn relay(local: &Local, checked: &Checked, now: Timestamp) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(failed) = &checked.failure {
        lines.push(format!(
            "last tried {}: {}",
            ago(failed.at, now),
            clean(&failed.why)
        ));
    }
    match &checked.answer {
        None => lines.push("not checked yet".to_string()),
        Some(known) => {
            // What we hold may have changed since, so go by today's posts.
            let lacks: Vec<&Event> = local
                .posts
                .iter()
                .filter(|e| known.lacks.contains(&e.id.to_hex()))
                .collect();
            let has = local
                .posts
                .iter()
                .filter(|e| known.has.contains(&e.id.to_hex()))
                .count();
            let asked = has + lacks.len();
            let newer = local.posts.len() - asked;
            let about = if newer > 0 { " asked about" } else { "" };
            let mut line = match (has, lacks.len()) {
                (0, 0) => "was checked, but not for the posts you have now".to_string(),
                (_, 0) => format!("has all {asked}{about}"),
                (0, _) => format!("has none of {asked}{about}"),
                _ => format!("has {has} of {asked}{about}"),
            };
            if newer > 0 && asked > 0 {
                line.push_str(&format!(", and {} not checked", plural(newer, "other")));
            }
            line.push_str(&format!(" (checked {})", ago(known.at, now)));
            lines.push(line);
            if !lacks.is_empty() {
                if local.me.is_some() {
                    lines.push(match lacks.iter().filter(|e| local.mine(e)).count() {
                        0 => "all of yours are there".to_string(),
                        n => format!(
                            "{n} of the missing {} yours",
                            if n == 1 { "is" } else { "are" }
                        ),
                    });
                }
                lines.push("missing:".to_string());
                // The newest first.
                for event in lacks.iter().rev().take(NAMED) {
                    lines.push(format!("  {}", local.describe(event)));
                }
                if lacks.len() > NAMED {
                    lines.push(format!("  and {} more", lacks.len() - NAMED));
                }
            }
            match known.extra {
                Some(0) => lines.push("has none that you lack".to_string()),
                Some(n) => lines.push(format!("has {} you lack", plural(n, "post"))),
                None => {}
            }
        }
    }
    if let Some(last) = checked.sent.values().max() {
        lines.push(format!(
            "took {} from this program, the last {}",
            plural(checked.sent.len(), "post"),
            ago(*last, now)
        ));
    }
    lines.extend(stopped(checked, now));
    match (checked.negentropy, checked.silent_at) {
        (_, Some(at)) => lines.push(format!("negentropy: no answer, {}", ago(at, now))),
        (Some(true), _) => lines.push("negentropy: works".to_string()),
        (Some(false), _) => lines.push("negentropy: not offered".to_string()),
        (None, None) => {}
    }
    lines
}

/// Why sending last stopped, if it did.
fn stopped(checked: &Checked, now: Timestamp) -> Option<String> {
    checked.stopped.as_ref().map(|failed| {
        format!(
            "sending stopped {}: {}",
            ago(failed.at, now),
            clean(&failed.why)
        )
    })
}

/// What a check will ask of the relay, to show before asking.
pub fn plan(
    url: &RelayUrl,
    local: &Local,
    checked: &Checked,
    negentropy: bool,
    waits: &Waits,
    now: Timestamp,
) -> String {
    let mut out = format!(
        "Check {} for {}?\n",
        name(url),
        plural(local.posts.len(), "post")
    );
    out.push_str(&asking(&local.posts, checked, negentropy, waits));
    out.push_str("  no posts are sent\n");
    match &checked.answer {
        None => out.push_str("  last checked: never\n"),
        Some(known) => {
            out.push_str(&format!("  last checked: {}\n", ago(known.at, now)));
            let down = ask::cost_by_id(&local.posts, waits).bytes_down;
            let lately = now.as_secs().saturating_sub(known.at) < DAY;
            if known.by_id && down > LARGE && lately {
                out.push_str("  That was less than a day ago, and it is a large download.\n");
            }
        }
    }
    out
}

/// What asking about these posts takes, trying `negentropy` or not.
fn asking<'a>(
    posts: impl IntoIterator<Item = &'a Event>,
    checked: &Checked,
    negentropy: bool,
    waits: &Waits,
) -> String {
    let cost = ask::cost_by_id(posts, waits);
    let mut by_id = format!(
        "{}, about {} up and {} down",
        plural(cost.requests, "request"),
        size(cost.bytes_up),
        size(cost.bytes_down),
    );
    if !cost.waiting.is_zero() {
        by_id.push_str(&format!(", spread over {}", wait(cost.waiting)));
    }
    by_id.push_str(",\n    and usually another for any posts that look missing");
    let compare = "1 comparison (negentropy), usually a few KB in all";
    if !negentropy {
        return format!("  {by_id}\n");
    }
    match (checked.negentropy, checked.silent_at) {
        (Some(true), None) => format!("  {compare}\n"),
        _ => format!(
            "  first: {compare},\n    waiting up to {} for the answer\n  \
             if none comes, or it doesn't offer that: {by_id}\n",
            wait(waits.negentropy)
        ),
    }
}

/// What finding out what to send will ask of the relay.
pub fn send_plan(
    url: &RelayUrl,
    group: &GroupName,
    parcel: &Parcel,
    everyone: bool,
    checked: &Checked,
    negentropy: bool,
    waits: &Waits,
) -> String {
    let whose = if everyone { "the" } else { "your" };
    let mut out = format!(
        "Send {whose} {} in {group} to {}?\n",
        plural(parcel.posts.len(), "post"),
        name(url)
    );
    if !parcel.kept_back.is_empty() {
        out.push_str(&format!(
            "  {} not sent: expired, or marked for their author alone to send\n",
            match parcel.kept_back.len() {
                1 => "1 more is".to_string(),
                n => format!("{n} more are"),
            }
        ));
    }
    out.push_str("Ask first which of them it lacks. Nothing is sent yet:\n");
    out.push_str(&asking(parcel.events(), checked, negentropy, waits));
    out
}

/// What will be sent, and how long that takes. `later` more posts are left
/// for another time.
pub fn sending(
    local: &Local,
    events: &[Event],
    later: usize,
    pace: &Pace,
    checked: &Checked,
) -> String {
    let rested_at = checked.rested_at;
    let mut out = "To send, in this order:\n".to_string();
    for event in events {
        out.push_str(&format!("  {}\n", local.describe(event)));
    }
    if later > 0 {
        out.push_str(&format!(
            "{} left for another time.\n",
            plural(later, "post")
        ));
    }
    let now = now_ms();
    let first = pace.next(rested_at, now) - now;
    if events.len() > 1 {
        out.push_str(&format!(
            "One at a time, waiting for each answer: up to {} at once, then one every {}.\n",
            pace.at_once,
            wait(pace.every),
        ));
    }
    if first > 0 {
        out.push_str(&format!(
            "The first goes in {}, because of what was sent before.\n",
            wait(Duration::from_millis(first))
        ));
    }
    if let Some(stopped) = stopped(checked, Timestamp::now()) {
        out.push_str(&format!("Last time, {stopped}\n"));
    }
    let bytes: usize = events.iter().map(|e| e.as_json().len() + 10).sum();
    let takes = pace.duration(events.len(), rested_at, now);
    out.push_str(&format!(
        "{} up, {}.\n",
        size(bytes),
        match takes.as_secs() {
            0 => "in a few seconds".to_string(),
            _ => format!("in about {}", wait(takes)),
        }
    ));
    out.push_str("It stops at the first refusal. You can stop it with Ctrl-C, and run it again\n");
    out.push_str("to go on from there.\n");
    out
}

/// `Asked 1 question, done in 0.1 seconds: 879 bytes up, 51 bytes down.`
pub fn spent(outcome: &Outcome) -> String {
    format!(
        "Asked {}, done in {:.1} seconds: {} up, {} down.",
        plural(outcome.questions, "question"),
        outcome.took.as_secs_f64(),
        size(outcome.bytes_up),
        size(outcome.bytes_down)
    )
}

/// A relay without the usual `wss://`.
pub fn name(url: &RelayUrl) -> &str {
    let url = url.as_str().trim_end_matches('/');
    url.strip_prefix("wss://").unwrap_or(url)
}

pub fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn size(bytes: usize) -> String {
    match bytes {
        0..1_000 => plural(bytes, "byte"),
        1_000..1_000_000 => format!("{} KB", (bytes + 500) / 1_000),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// A length of time, roughly.
pub fn wait(d: Duration) -> String {
    let seconds = d.as_millis().div_ceil(1_000) as usize;
    match seconds {
        0..90 => plural(seconds, "second"),
        90..5_400 => plural((seconds + 30) / 60, "minute"),
        _ => format!("{:.1} hours", seconds as f64 / 3_600.0),
    }
}

/// How long before `now` something was, roughly.
fn ago(at: u64, now: Timestamp) -> String {
    let (n, word) = match now.as_secs().saturating_sub(at) {
        0..60 => return "just now".to_string(),
        s @ 60..3_600 => (s / 60, "minute"),
        s @ 3_600..DAY => (s / 3_600, "hour"),
        s => (s / DAY, "day"),
    };
    format!("{} ago", plural(n as usize, word))
}
