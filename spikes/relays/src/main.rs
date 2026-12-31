//! `kremvax-relays`: which of your relays have your posts?

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use kremvax_client::{Paths, config::parse_relay_url};
use kremvax_core::GroupName;
use kremvax_relays::ask::{self, Waits};
use kremvax_relays::local::{Local, Result};
use kremvax_relays::report;
use kremvax_relays::results::Results;
use kremvax_relays::send::{self, Books, Pace, Taken};
use nostr_sdk::prelude::{Event, Kind, RelayUrl, Timestamp};

const USAGE: &str = "\
usage: kremvax-relays [--home DIR] COMMAND

An experiment: which of your relays have the posts Kremvax holds?

  status         Show what earlier checks found. Asks no relay anything.
  check RELAY [--negentropy]
                 Ask a relay which of the posts it has. Shows what that
                 costs the relay first, and waits for your yes.
                 --negentropy tries that again with a relay that gave no
                 answer to it before, and waits up to 30 seconds.

RELAY is one in your Kremvax settings, such as relay.example, or a backup
relay. Kremvax itself doesn't use backup relays; only this program does.

  add RELAY      Add a backup relay. This doesn't contact it.
  remove RELAY   Remove a backup relay, and forget what was found.
  send RELAY GROUP [--most N] [--everyone] [--every SECONDS]
                 Send a backup relay your posts in a group, those it lacks.
                 Shows them first, and waits for your yes. They go one at a
                 time: up to 5 at once, then one every 2 minutes. It stops
                 at the first refusal. For now this works only for relays
                 on this computer, and for nostr.data.haus.
                 --most N sends at most N posts, the oldest first. Run it
                 again later for the next ones.
                 --everyone sends other people's posts, too.
                 --every sets how many seconds to wait between posts. Only
                 relays on this computer are sent them faster.

It reads Kremvax's files and never changes them. Results are kept in a
file of their own.

--home DIR uses the Kremvax identity in DIR, as in kremvax itself.";

enum Command {
    Status,
    Check {
        relay: String,
        negentropy: bool,
    },
    Add(String),
    Remove(String),
    Send {
        relay: String,
        group: String,
        options: Sending,
    },
}

/// How to send.
#[derive(Clone, Copy)]
struct Sending {
    /// Other people's posts, too.
    everyone: bool,
    /// At most this many.
    most: usize,
    pace: Pace,
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let Some((home, command)) = parse(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(home, command).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("kremvax-relays: {e}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: &[String]) -> Option<(Option<PathBuf>, Command)> {
    let (home, rest) = match args {
        [flag, dir, rest @ ..] if flag == "--home" => (Some(PathBuf::from(dir)), rest),
        rest => (None, rest),
    };
    let (mut names, mut everyone, mut negentropy) = (Vec::new(), false, false);
    let (mut every, mut most) = (None, None);
    let mut rest = rest.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--everyone" => everyone = true,
            "--negentropy" => negentropy = true,
            "--every" => every = Some(rest.next()?.parse::<u32>().ok().filter(|s| *s > 0)?),
            "--most" => most = Some(rest.next()?.parse::<u32>().ok().filter(|n| *n > 0)?),
            option if option.starts_with('-') => return None,
            name => names.push(name),
        }
    }
    let command = match names[..] {
        ["send", relay, group] if !negentropy => Command::Send {
            relay: relay.into(),
            group: group.into(),
            options: Sending {
                everyone,
                most: most.map_or(usize::MAX, |n| n as usize),
                pace: Pace {
                    every: every.map_or(Pace::default().every, |s| Duration::from_secs(s.into())),
                    ..Pace::default()
                },
            },
        },
        _ if everyone || every.is_some() || most.is_some() => return None,
        ["check", relay] => Command::Check {
            relay: relay.into(),
            negentropy,
        },
        _ if negentropy => return None,
        ["status"] => Command::Status,
        ["add", relay] => Command::Add(relay.into()),
        ["remove", relay] => Command::Remove(relay.into()),
        _ => return None,
    };
    Some((home, command))
}

/// Returns false if a relay gave no answer or refused.
async fn run(home: Option<PathBuf>, command: Command) -> Result<bool> {
    let paths = Paths::resolve(home.as_deref()).ok_or("no home directory to look in")?;
    let file = Results::path(home.as_deref()).ok_or("no home directory to look in")?;
    let local = Local::load(&paths)?;
    let mut results = Results::load(&file)?;
    let program = Program { paths, file };
    match command {
        Command::Status => print!("{}", report::status(&local, &results, Timestamp::now())),
        Command::Check { relay, negentropy } => {
            let relays = [local.relays.clone(), results.backup_urls()].concat();
            let url = find(
                &relays,
                &relay,
                "relays in your Kremvax settings or backup relays",
            )?;
            return program.check(&url, negentropy, &local, results).await;
        }
        Command::Add(relay) => {
            let url = parse_relay_url(&full(&relay))?;
            if local.relays.contains(&url) {
                return Err(
                    format!("{} is in your Kremvax settings already", report::name(&url)).into(),
                );
            }
            let new = results.add_backup(&url);
            results.save(&program.file)?;
            println!(
                "{} {} a backup relay. Nothing was asked of it.",
                report::name(&url),
                if new { "is now" } else { "was already" }
            );
        }
        Command::Remove(relay) => {
            let url = find(&results.backup_urls(), &relay, "backup relays")?;
            results.remove_backup(&url);
            results.save(&program.file)?;
            println!(
                "{} is no longer a backup relay. The posts it has stay there.",
                report::name(&url)
            );
        }
        Command::Send {
            relay,
            group,
            options,
        } => {
            let url = find(&results.backup_urls(), &relay, "backup relays")?;
            if !send::allowed(&url) {
                return Err(format!(
                    "for now, posts are sent only to relays on this computer and to {}",
                    send::OPEN_TO.join(", ").replace("wss://", "")
                )
                .into());
            }
            if !send::slow_enough(&url, &options.pace) {
                return Err(format!(
                    "{} isn't on this computer, so posts go at least {} apart",
                    report::name(&url),
                    report::wait(Pace::default().every)
                )
                .into());
            }
            let group = GroupName::parse(&group).map_err(|e| format!("{group}: {e}"))?;
            return program.send(&url, &group, options, &local, results).await;
        }
    }
    Ok(true)
}

struct Program {
    paths: Paths,
    /// Where the results are kept.
    file: PathBuf,
}

impl Program {
    async fn check(
        &self,
        url: &RelayUrl,
        insist: bool,
        local: &Local,
        mut results: Results,
    ) -> Result<bool> {
        if local.posts.is_empty() {
            println!(
                "You have no posts to check for. Subscribe to a group in Kremvax and sync first."
            );
            return Ok(true);
        }
        let waits = match insist {
            true => Waits::patient(),
            false => Waits::default(),
        };
        let (known, now) = (results.relay(url), Timestamp::now());
        let negentropy = insist || known.try_negentropy(now);
        print!(
            "{}",
            report::plan(url, local, &known, negentropy, &waits, now)
        );
        if !yes("Go ahead?")? {
            println!("Nothing was asked.");
            return Ok(true);
        }
        let question = local.question();
        let outcome = ask::check(url, &question, negentropy, &waits, progress).await;
        let now = Timestamp::now();
        results.record(url, &question.ids, true, &outcome, now);
        results.save(&self.file)?;
        println!("\n{}", report::name(url));
        for line in report::relay(local, &results.relay(url), now) {
            println!("  {line}");
        }
        println!("\n{}", report::spent(&outcome));
        Ok(outcome.result.is_ok())
    }

    async fn send(
        &self,
        url: &RelayUrl,
        group: &GroupName,
        options: Sending,
        local: &Local,
        mut results: Results,
    ) -> Result<bool> {
        let Sending {
            everyone,
            most,
            pace,
        } = options;
        if !local.groups.contains(group) {
            return Err(format!("you don't follow {group} in Kremvax").into());
        }
        if local.me.is_none() && !everyone {
            return Err(
                "which posts are yours isn't known until someone has replied to you. \
                        --everyone sends all posts in the group."
                    .into(),
            );
        }
        let parcel = local.parcel(group, everyone);
        if parcel.events().next().is_none() {
            println!("There is nothing in {group} to send.");
            return Ok(true);
        }
        let waits = Waits::default();
        let known = results.relay(url);
        let negentropy = known.try_negentropy(Timestamp::now());
        print!(
            "{}",
            report::send_plan(url, group, &parcel, everyone, &known, negentropy, &waits)
        );
        if !yes("Ask it?")? {
            println!("Nothing was asked or sent.");
            return Ok(true);
        }
        let question = local.question_about(&parcel);
        let outcome = ask::check(url, &question, negentropy, &waits, progress).await;
        results.record(url, &question.ids, false, &outcome, Timestamp::now());
        results.save(&self.file)?;
        println!("\n{}", report::spent(&outcome));
        let answer = match outcome.result {
            Ok(answer) => answer,
            Err(failure) => {
                println!("Nothing was sent. {}: {failure}", report::name(url));
                return Ok(false);
            }
        };
        let mut events = parcel.to_send(&answer.lacks);
        if events.is_empty() {
            println!("It has them all. There is nothing to send.");
            return Ok(true);
        }
        let later = events.len().saturating_sub(most);
        events.truncate(most);
        print!(
            "\n{}",
            report::sending(local, &events, later, &pace, &known)
        );
        if !yes("Send them?")? {
            println!("Nothing was sent.");
            return Ok(true);
        }
        println!();

        let mut diary = Diary {
            program: self,
            url,
            group,
            everyone,
            count: events.len(),
            done: 0,
            local: None,
        };
        let sent = send::send(url, &events, pace, &waits, &mut diary).await?;
        let done = diary.done;
        match sent {
            Ok(()) => {
                println!("Done. {} has {done} more.", report::name(url));
                if later > 0 {
                    println!("{} left for another time.", report::plural(later, "post"));
                }
                Ok(true)
            }
            Err(failure) => {
                let mut results = Results::load(&self.file)?;
                results.stopped(url, &failure, Timestamp::now());
                results.save(&self.file)?;
                println!(
                    "Stopped. {}: {failure}\n{done} went, and {} didn't.",
                    report::name(url),
                    events.len() - done
                );
                let now = send::now_ms();
                let next = pace.next(results.relay(url).rested_at, now) - now;
                if next > 0 {
                    println!(
                        "Running this again waits {} before the next one.",
                        report::wait(Duration::from_millis(next))
                    );
                }
                Ok(false)
            }
        }
    }
}

/// Keeps the results file up to date while posts go out. It is read again
/// each time, since a check may run meanwhile.
struct Diary<'a> {
    program: &'a Program,
    url: &'a RelayUrl,
    group: &'a GroupName,
    everyone: bool,
    count: usize,
    done: usize,
    local: Option<Local>,
}

impl Books for Diary<'_> {
    fn wanted(&mut self, event: &Event) -> Result<bool> {
        let local = Local::load(&self.program.paths)?;
        let parcel = local.parcel(self.group, self.everyone);
        let wanted =
            event.kind == Kind::EventDeletion || parcel.posts.iter().any(|e| e.id == event.id);
        if !wanted {
            println!("Left out a post that was deleted or muted meanwhile.");
        }
        self.local = Some(local);
        Ok(wanted)
    }

    fn rested_at(&mut self) -> Result<u64> {
        Ok(Results::load(&self.program.file)?.relay(self.url).rested_at)
    }

    fn set_rested_at(&mut self, at: u64) -> Result<()> {
        let mut results = Results::load(&self.program.file)?;
        results.relay_mut(self.url).rested_at = at;
        results.save(&self.program.file)
    }

    fn waiting(&mut self, wait: Duration) {
        if wait > Duration::from_secs(1) {
            println!("  waiting {}", report::wait(wait));
        }
    }

    fn taken(&mut self, event: &Event, taken: Taken) -> Result<()> {
        self.done += 1;
        let mut results = Results::load(&self.program.file)?;
        if event.kind != Kind::EventDeletion {
            let new = taken == Taken::New;
            results.taken(self.url, &event.id, new, Timestamp::now());
            results.save(&self.program.file)?;
        }
        println!(
            "{} of {}: {}{}",
            self.done,
            self.count,
            match &self.local {
                Some(local) => local.describe(event),
                None => event.id.to_hex(),
            },
            if taken == Taken::Had {
                " (it had this)"
            } else {
                ""
            }
        );
        Ok(())
    }
}

fn progress(n: usize, of: usize) {
    if of > 1 {
        println!("Request {n} of {of}…");
    }
}

/// Ask the user. Anything but a yes is a no.
fn yes(question: &str) -> Result<bool> {
    print!("{question} [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if !std::io::stdin().is_terminal() {
        println!();
    }
    Ok(matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"))
}

/// A relay's URL as typed, with `wss://` when nothing else is given.
fn full(text: &str) -> String {
    let text = text.trim();
    if text.contains("://") {
        text.to_string()
    } else {
        format!("wss://{text}")
    }
}

/// The relay among `relays` that `text` names, with or without `wss://`.
/// Others are refused, so a typing mistake asks nobody.
fn find(relays: &[RelayUrl], text: &str, what: &str) -> Result<RelayUrl> {
    if let Ok(url) = parse_relay_url(&full(text))
        && relays.contains(&url)
    {
        return Ok(url);
    }
    let names: Vec<&str> = relays.iter().map(report::name).collect();
    Err(format!(
        "{text} is not among your {what}: {}",
        if names.is_empty() {
            "there are none".to_string()
        } else {
            names.join(", ")
        }
    )
    .into())
}
