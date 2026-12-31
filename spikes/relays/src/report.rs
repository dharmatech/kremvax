//! Results in words.

use std::time::Duration;

use nostr_sdk::prelude::*;

use crate::ask::{self, Outcome, Waits};
use crate::local::{Local, clean};
use crate::results::{Checked, Results};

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
        for line in relay(local, &results.relay(url), now) {
            out.push_str(&format!("  {line}\n"));
        }
    }
    out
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
            let mut line = match (has, lacks.len()) {
                (0, 0) => "was checked, but not for the posts you have now".to_string(),
                (_, 0) => format!("has all {asked}"),
                (0, _) => format!("has none of {asked}"),
                _ => format!("has {has} of {asked}"),
            };
            if newer > 0 {
                line.push_str(&format!(
                    ", and {} you got since then {} not checked",
                    newer,
                    if newer == 1 { "is" } else { "are" }
                ));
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
    match checked.negentropy {
        Some(true) => lines.push("negentropy: works".to_string()),
        Some(false) => lines.push("negentropy: not offered".to_string()),
        None => {}
    }
    lines
}

/// What a check will ask of the relay, to show before asking.
pub fn plan(
    url: &RelayUrl,
    local: &Local,
    checked: &Checked,
    waits: &Waits,
    now: Timestamp,
) -> String {
    let cost = ask::cost_by_id(&local.posts, waits);
    let mut by_id = format!(
        "{}, about {} up and {} down",
        plural(cost.requests, "request"),
        size(cost.bytes_up),
        size(cost.bytes_down),
    );
    if !cost.waiting.is_zero() {
        by_id.push_str(&format!(", spread over {}", duration(cost.waiting)));
    }
    by_id.push_str(",\n    and usually another for any posts that look missing");
    let compare = "1 comparison (negentropy), usually a few KB in all";
    let mut out = format!(
        "Check {} for {}?\n",
        name(url),
        plural(local.posts.len(), "post")
    );
    out.push_str(&match checked.negentropy {
        Some(true) => format!("  {compare}\n"),
        Some(false) => format!("  {by_id}\n"),
        None => format!("  first: {compare}\n  if it doesn't offer that: {by_id}\n"),
    });
    out.push_str("  no posts are sent\n");
    match &checked.answer {
        None => out.push_str("  last checked: never\n"),
        Some(known) => {
            out.push_str(&format!("  last checked: {}\n", ago(known.at, now)));
            if known.by_id
                && cost.bytes_down > LARGE
                && now.as_secs().saturating_sub(known.at) < DAY
            {
                out.push_str("  That was less than a day ago, and it is a large download.\n");
            }
        }
    }
    out
}

/// `Asked 1 question: 879 bytes up, 51 bytes down.`
pub fn spent(outcome: &Outcome) -> String {
    format!(
        "Asked {}: {} up, {} down.",
        plural(outcome.questions, "question"),
        size(outcome.bytes_up),
        size(outcome.bytes_down)
    )
}

/// A relay without the usual `wss://`.
pub fn name(url: &RelayUrl) -> &str {
    let url = url.as_str().trim_end_matches('/');
    url.strip_prefix("wss://").unwrap_or(url)
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn size(bytes: usize) -> String {
    match bytes {
        0..1_000 => plural(bytes, "byte"),
        1_000..1_000_000 => format!("{} KB", (bytes + 500) / 1_000),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

fn duration(d: Duration) -> String {
    match d.as_secs() {
        s @ 0..90 => plural(s as usize, "second"),
        s => plural((s as usize + 30) / 60, "minute"),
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
