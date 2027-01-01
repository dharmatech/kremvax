//! Traffic statistics as text: `kremvax traffic`, and `--traffic` on
//! `sync` and `browse --scan`.

use std::fmt::Write as _;
use std::time::Duration;

use kremvax_client::traffic::{
    Period, Question, RelayHistory, Step, TRAFFIC_DAYS, Tally, TrafficHistory,
};
use kremvax_client::view::{utc_date, utc_datetime};
use kremvax_client::{Kremvax, RelayReport, Timestamp, Took};

use crate::{Failure, Res, json, plural, positional, print_json, take_flag, usage};

/// `kremvax traffic [on | off | clear] [--daily]`.
pub fn command(k: &Kremvax, mut args: Vec<String>, json: bool) -> Res {
    let daily = take_flag(&mut args, "--daily");
    let action = match args.len() {
        0 => None,
        _ => {
            let [action] = positional(args, ["on, off or clear"])?;
            Some(action)
        }
    };
    match action.as_deref() {
        None => show(k, daily, json),
        Some(_) if daily => usage("--daily goes with `kremvax traffic` alone"),
        Some("on") => keep(k, true, json),
        Some("off") => keep(k, false, json),
        Some("clear") => {
            k.clear_traffic()?;
            if json {
                return print_kept(k, true);
            }
            println!("The traffic statistics kept on this computer are gone.");
            Ok(())
        }
        Some(other) => usage(format!(
            "unknown traffic action {other:?}; use on, off or clear"
        )),
    }
}

fn print_kept(k: &Kremvax, changed: bool) -> Res {
    print_json(&json::TrafficKept {
        kept_since: k.traffic_kept_since()?.map(|t| t.as_secs()),
        changed,
    })
}

fn keep(k: &Kremvax, on: bool, json: bool) -> Res {
    let changed = k.keep_traffic(on)?;
    if json {
        return print_kept(k, changed);
    }
    match (on, changed) {
        (true, true) => println!(
            "From now on, traffic statistics are kept for {TRAFFIC_DAYS} days, on this \
             computer only.\n\
             See them with `kremvax traffic`, and stop with `kremvax traffic off`."
        ),
        (true, false) => println!("Traffic statistics are kept already."),
        (false, true) => println!(
            "No more traffic statistics are kept. Those there are stay: `kremvax traffic \
             clear` deletes them."
        ),
        (false, false) => println!("Traffic statistics weren't being kept."),
    }
    Ok(())
}

fn show(k: &Kremvax, daily: bool, json: bool) -> Res {
    let (step, steps) = if daily {
        (Step::Day, TRAFFIC_DAYS)
    } else {
        (Step::Hour, 24)
    };
    let history = k.traffic(step, steps).map_err(Failure::from)?;
    if json {
        return print_json(&json::TrafficHistory::new(&history, step));
    }
    print!("{}", render_history(&history, step));
    Ok(())
}

/// Bytes as KB of 1,000, as the design notes have them.
fn kb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1000.0)
}

pub fn seconds(d: Duration) -> String {
    format!("{:.1}", d.as_secs_f64())
}

/// Lines of cells as a table: the first column to the left, the others to
/// the right, and `indent` before each line.
fn table(rows: &[Vec<String>], indent: &str) -> String {
    let columns = rows.first().map_or(0, Vec::len);
    let width = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns).map(width).collect();
    let mut out = String::new();
    for row in rows {
        let mut line = format!("{indent}{:w$}", row[0], w = widths[0]);
        for (cell, w) in row.iter().zip(&widths).skip(1) {
            let _ = write!(line, "  {cell:>w$}");
        }
        let _ = writeln!(out, "{}", line.trim_end());
    }
    out
}

fn cells<const N: usize>(cells: [&str; N]) -> Vec<String> {
    cells.iter().map(|c| c.to_string()).collect()
}

/// What was asked, by kind, and the posts sent.
fn render_kinds(traffic: &kremvax_client::Traffic, indent: &str) -> String {
    let mut rows = vec![cells([
        "ASKED FOR",
        "TIMES",
        "ITEMS",
        "NEW",
        "KB UP",
        "KB DOWN",
        "SECONDS",
    ])];
    let mut add = |name: &str, t: &Tally| {
        rows.push(vec![
            name.to_string(),
            t.count.to_string(),
            t.items.to_string(),
            t.new.to_string(),
            kb(t.bytes_up),
            kb(t.bytes_down),
            seconds(t.waited),
        ]);
    };
    for question in Question::ALL {
        if let Some(tally) = traffic.asked.get(&question) {
            add(question.label(), tally);
        }
    }
    if traffic.sent != Tally::default() {
        add("(items sent)", &traffic.sent);
    }
    table(&rows, indent)
}

/// What one sync or scan took, relay by relay.
pub fn print_report(relays: &[RelayReport], took: Took) {
    print!("{}", render_report(relays, took));
}

fn render_report(relays: &[RelayReport], took: Took) -> String {
    let mut out = String::new();
    for relay in relays.iter().filter(|r| r.connected) {
        let total = relay.traffic.total();
        let _ = write!(
            out,
            "\nTraffic with {}: {}, {}, {} KB up, {} KB down",
            relay.url,
            plural(relay.traffic.connections, "connection"),
            plural(total.count, "question"),
            kb(total.bytes_up),
            kb(total.bytes_down),
        );
        let _ = match total.failed {
            0 => writeln!(out, "."),
            n => writeln!(out, ".\n{} not answered.", plural(n, "question")),
        };
        out.push_str(&render_kinds(&relay.traffic, "  "));
    }
    let _ = writeln!(out, "\n{}", render_took(took));
    out
}

/// How long a sync or a scan took, in a sentence.
pub fn render_took(took: Took) -> String {
    format!(
        "It took {} s: {} s to connect, {} s waiting for answers, and the rest on this \
         computer.",
        seconds(took.all),
        seconds(took.connecting),
        seconds(took.waiting),
    )
}

fn render_history(history: &TrafficHistory, step: Step) -> String {
    let mut out = String::new();
    match history.kept_since {
        Some(since) => {
            let _ = writeln!(
                out,
                "Kept since {}, on this computer only.",
                utc_datetime(since)
            );
        }
        None if history.relays.is_empty() => {
            return "No traffic statistics are kept. `kremvax traffic on` keeps them from now \
                    on, on this computer only.\n`kremvax sync --traffic` shows those of one \
                    sync.\n"
                .to_string();
        }
        None => {
            let _ = writeln!(
                out,
                "No more are kept: `kremvax traffic on` starts again. These are from before."
            );
        }
    }
    let last = match step {
        Step::Hour => "24 hours".to_string(),
        Step::Day => format!("{TRAFFIC_DAYS} days"),
    };
    if history.relays.is_empty() {
        let _ = writeln!(out, "No traffic in the last {last}.");
    }
    for relay in &history.relays {
        out.push_str(&render_relay(relay, step, &last));
    }
    if !history.relays.is_empty() {
        out.push_str(
            "\nKB are of 1,000 bytes, and of messages alone: opening connections and \
             encryption come on top.\n",
        );
    }
    out
}

fn render_relay(relay: &RelayHistory, step: Step, last: &str) -> String {
    let start = |t: Timestamp| match step {
        Step::Hour => utc_datetime(t).trim_end_matches(" UTC").to_string(),
        Step::Day => utc_date(t),
    };
    let all: Vec<&Period> = relay.periods.iter().chain([&relay.total]).collect();
    // Columns for what happened at all.
    let scans = relay.total.scans > 0;
    let downloads = relay.total.downloads > 0;
    let sent = relay.total.traffic.sent.count > 0;
    let failed = relay.total.traffic.total().failed > 0;
    let mut rows = vec![{
        let mut row = cells([match step {
            Step::Hour => "HOUR (UTC)",
            Step::Day => "DAY (UTC)",
        }]);
        row.extend(cells(["SYNCS"]));
        if scans {
            row.extend(cells(["SCANS"]));
        }
        if downloads {
            row.extend(cells(["DOWNLOADS"]));
        }
        row.extend(cells(["CONNECTIONS", "QUESTIONS"]));
        if failed {
            row.extend(cells(["UNANSWERED"]));
        }
        row.extend(cells(["ITEMS", "NEW"]));
        if sent {
            row.extend(cells(["SENT"]));
        }
        row.extend(cells(["KB UP", "KB DOWN"]));
        row
    }];
    for (i, period) in all.iter().enumerate() {
        let total = period.traffic.total();
        let name = if i < relay.periods.len() {
            start(period.start)
        } else {
            "in all".to_string()
        };
        let mut row = vec![name, period.syncs.to_string()];
        if scans {
            row.push(period.scans.to_string());
        }
        if downloads {
            row.push(period.downloads.to_string());
        }
        row.push(period.traffic.connections.to_string());
        row.push(total.count.to_string());
        if failed {
            row.push(total.failed.to_string());
        }
        row.push(total.items.to_string());
        row.push(total.new.to_string());
        if sent {
            row.push(period.traffic.sent.count.to_string());
        }
        row.push(kb(total.bytes_up));
        row.push(kb(total.bytes_down));
        rows.push(row);
    }
    let mut out = format!("\n{}, the last {last}:\n", relay.relay);
    out.push_str(&table(&rows, "  "));
    let _ = writeln!(out);
    out.push_str(&render_kinds(&relay.total.traffic, "  "));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kremvax_client::Traffic;

    fn tally(count: usize, items: usize, up: u64, down: u64) -> Tally {
        Tally {
            count,
            items,
            bytes_up: up,
            bytes_down: down,
            waited: Duration::from_millis(40 * count as u64),
            ..Tally::default()
        }
    }

    fn period(start: u64, syncs: usize) -> Period {
        let mut traffic = Traffic::default();
        traffic.connections = syncs;
        traffic
            .asked
            .insert(Question::Threads, tally(7 * syncs, 3, 1_200, 3_400));
        traffic
            .asked
            .insert(Question::Likes, tally(7 * syncs, 0, 5_050, 300));
        Period {
            start: Timestamp::from(start),
            syncs,
            scans: 0,
            downloads: 0,
            traffic,
        }
    }

    #[test]
    fn hours_are_added_up_for_each_relay() {
        let relay = RelayHistory {
            relay: "wss://relay.example".into(),
            periods: vec![period(1_765_000_800, 12), period(1_765_004_400, 3)],
            total: period(1_765_000_800, 15),
        };
        let out = render_relay(&relay, Step::Hour, "24 hours");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(
            lines[1..7],
            [
                "wss://relay.example, the last 24 hours:",
                "  HOUR (UTC)        SYNCS  CONNECTIONS  QUESTIONS  ITEMS  NEW  KB UP  KB DOWN",
                "  2025-12-06 06:00     12           12        168      3    0    6.2      3.7",
                "  2025-12-06 07:00      3            3         42      3    0    6.2      3.7",
                "  in all               15           15        210      3    0    6.2      3.7",
                "",
            ]
        );
        assert_eq!(
            lines[7..],
            [
                "  ASKED FOR    TIMES  ITEMS  NEW  KB UP  KB DOWN  SECONDS",
                "  new threads    105      3    0    1.2      3.4      4.2",
                "  likes          105      0    0    5.0      0.3      4.2",
            ]
        );
    }

    #[test]
    fn columns_come_with_what_they_count() {
        let mut total = period(1_765_000_800, 2);
        total.scans = 1;
        total.traffic.sent.count = 4;
        let relay = RelayHistory {
            relay: "wss://relay.example".into(),
            periods: vec![total.clone()],
            total,
        };
        let out = render_relay(&relay, Step::Day, "30 days");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(
            lines[2..4],
            [
                "  DAY (UTC)   SYNCS  SCANS  CONNECTIONS  QUESTIONS  ITEMS  NEW  SENT  KB UP  KB DOWN",
                "  2025-12-06      2      1            2         28      3    0     4    6.2      3.7",
            ]
        );
    }

    #[test]
    fn it_says_how_to_start_when_nothing_is_kept() {
        let mut history = TrafficHistory {
            kept_since: None,
            since: Timestamp::from(0),
            relays: vec![],
        };
        assert!(render_history(&history, Step::Hour).contains("`kremvax traffic on`"));
        history.kept_since = Some(Timestamp::from(1_765_000_800));
        assert_eq!(
            render_history(&history, Step::Day),
            "Kept since 2025-12-06 06:00 UTC, on this computer only.\n\
             No traffic in the last 30 days.\n"
        );
    }
}
