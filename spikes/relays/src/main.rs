//! `kremvax-relays`: which of your relays have your posts?

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use kremvax_client::Paths;
use kremvax_relays::ask::{self, Waits};
use kremvax_relays::local::{Local, Result};
use kremvax_relays::report;
use kremvax_relays::results::Results;
use nostr_sdk::prelude::{RelayUrl, Timestamp};

const USAGE: &str = "\
usage: kremvax-relays [--home DIR] status
       kremvax-relays [--home DIR] check RELAY

An experiment: which of your relays have the posts Kremvax holds?

  status         Show what earlier checks found. Asks no relay anything.
  check RELAY    Ask one of the relays in your Kremvax settings, such as
                 relay.example. Shows what that costs the relay first, and
                 waits for your yes.

It reads Kremvax's files and never changes them, and it never sends a post.
Results are kept in a file of their own.

--home DIR uses the Kremvax identity in DIR, as in kremvax itself.";

enum Command {
    Status,
    Check(String),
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
    let command = match rest {
        [c] if c == "status" => Command::Status,
        [c, relay] if c == "check" && !relay.starts_with('-') => Command::Check(relay.clone()),
        _ => return None,
    };
    Some((home, command))
}

/// Returns false if a check got no answer.
async fn run(home: Option<PathBuf>, command: Command) -> Result<bool> {
    let paths = Paths::resolve(home.as_deref()).ok_or("no home directory to look in")?;
    let file = Results::path(home.as_deref()).ok_or("no home directory to look in")?;
    let local = Local::load(&paths)?;
    let mut results = Results::load(&file)?;
    let relay = match command {
        Command::Status => {
            print!("{}", report::status(&local, &results, Timestamp::now()));
            return Ok(true);
        }
        Command::Check(relay) => find(&local.relays, &relay)?,
    };
    if local.posts.is_empty() {
        println!("You have no posts to check for. Subscribe to a group in Kremvax and sync first.");
        return Ok(true);
    }

    let waits = Waits::default();
    let known = results.relay(&relay);
    print!(
        "{}Go ahead? [y/N] ",
        report::plan(&relay, &local, &known, &waits, Timestamp::now())
    );
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if !std::io::stdin().is_terminal() {
        println!();
    }
    if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        println!("Nothing was asked.");
        return Ok(true);
    }

    let try_negentropy = known.negentropy != Some(false);
    let outcome = ask::check(&relay, &local, try_negentropy, &waits, |n, of| {
        if of > 1 {
            println!("Request {n} of {of}…");
        }
    })
    .await;
    let now = Timestamp::now();
    results.record(&relay, &local, &outcome, now);
    results.save(&file)?;
    println!("\n{}", report::name(&relay));
    for line in report::relay(&local, &results.relay(&relay), now) {
        println!("  {line}");
    }
    println!("\n{}", report::spent(&outcome));
    Ok(outcome.result.is_ok())
}

/// The relay in Kremvax's settings that `text` names, with or without
/// `wss://`. Others are refused, so a typing mistake asks nobody.
fn find(relays: &[RelayUrl], text: &str) -> Result<RelayUrl> {
    let plain = |s: &str| {
        let s = s.trim().trim_end_matches('/').to_lowercase();
        s.strip_prefix("wss://").map(str::to_string).unwrap_or(s)
    };
    relays
        .iter()
        .find(|r| plain(r.as_str()) == plain(text))
        .cloned()
        .ok_or_else(|| {
            let names: Vec<&str> = relays.iter().map(report::name).collect();
            format!(
                "{text} is not among the relays in your Kremvax settings: {}",
                if names.is_empty() {
                    "there are none".to_string()
                } else {
                    names.join(", ")
                }
            )
            .into()
        })
}
