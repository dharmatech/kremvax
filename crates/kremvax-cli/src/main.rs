//! `kremvax`: the command-line tool.
//!
//! A thin layer over `kremvax-client`: it parses arguments, runs the
//! editor, and prints, as sentences or, with `--json`, as one JSON object
//! (see the `json` module). All behavior lives in the library.

mod export;
mod json;
mod people;
mod posts;
mod progress;
mod traffic;

use std::fmt::Write as _;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

use kremvax_client::nostr_sdk::prelude::ToBech32;
use kremvax_client::view::{short_id, utc_date, utc_datetime};
use kremvax_client::{
    Activity, Author, BrowseList, Draft, Event, EventId, GroupName, GroupNode, Kremvax, Likes,
    LikesOfYou, Mention, Mentionable, Missed, Mute, Muted, MutedEntry, OlderReport, Paths,
    ProfileUpdate, ReadingMode, RelayReport, ScanReport, Shown, SyncOptions, SyncReport,
    ThreadView, compose, config, raw, text, trust,
};
use progress::Live;
use serde::Serialize;

const USAGE: &str = "\
Usage: kremvax [--home DIR] [--json] COMMAND [ARGUMENTS]

Getting started:
  init [--relay URL]...       Create your identity and config. Without
                              --relay, it uses public relays
                              (relay.primal.net, relay.ditto.pub)
  init --import [--relay URL]...
                              Use a key you already have from another
                              Nostr client: give its secret key (nsec1...
                              or hex) on standard input, typed or pasted
                              at the prompt or piped in, never as an
                              argument. Then fetches your profile and trust
                              list, which Kremvax won't change before it
                              has them
  whoami                      Show your public key (npub), and where
                              your secret key and config are
  version                     Show Kremvax's version
  relays                      List your relays
  relay add URL               Add a relay
  relay remove URL            Remove a relay

Groups:
  browse [PREFIX] [--scan [--traffic]] [--days N]
                              List the groups seen so far, or those under
                              PREFIX: threads and posts in the last 30 days
                              and in all, people, and the latest post.
                              --scan first looks for groups on your relays
                              (it only reads), and --traffic also shows
                              what that took, as for sync. --days N counts
                              the last N days instead of 30
  subscribe GROUP             Follow a group, such as comp.lang.lisp
  unsubscribe GROUP           Stop following a group
  groups                      List the groups you follow

Reading (works offline):
  sync [--whole] [--verbose] [--traffic]
                              Send your queued posts, then fetch new ones
                              in your groups, and replies to you and likes
                              of your posts in any group, subscribed or not.
                              That is quick. Once a day for each relay, it
                              also asks about everything in full, which finds
                              most of what came late; --whole does that now.
                              In a terminal, it shows what it is doing.
                              --verbose lists every question instead, as it
                              is answered. --traffic also shows what it asked
                              of each relay, and the data and time that took
  replies                     List the replies to you: posts that answer
                              yours, are in threads you started, or mention
                              you, in any group. Your reading mode and
                              mutes apply
  posts [PREFIX] [--by PERSON | --others] [--new] [--count N] [--days N]
        [--all] [--full]
                              List the latest 20 posts in the groups you
                              follow, newest first, or in the groups under
                              PREFIX, followed or not. --by lists one
                              person's posts in every group stored here,
                              whatever your reading mode (`--by me` lists
                              yours). --others leaves out your own, and --new
                              lists only those you haven't read. --count N
                              lists the latest N, and --days N all of the
                              last N days. --all also lists the posts you
                              muted, and --full shows each post's text.
                              Nothing is marked read
  people [PREFIX] [--all]     List everyone who has posted in the groups
                              stored here, or in those under PREFIX, by
                              their first post: when they posted first and
                              last, and how many posts. Your reading mode
                              and mutes apply; --all also lists the people
                              you muted. It asks no relay
  export [PREFIX] [--file PATH | --folder DIR] [--all]
                              Write the posts stored here, or those under
                              PREFIX, for other Nostr programs to load: one
                              signed event to a line. They go to standard
                              output, or to the file PATH, or to DIR with a
                              file for each group and month, where only
                              what changed is written again. Posts you
                              muted, and those your reading mode hides, are
                              left out unless you add --all. Deleted and
                              unsent ones always are
  likes [--peek]              List your posts that people like, in any
                              group, the latest like first. That makes them
                              old news; with --peek they stay new. Likes
                              count as in `show`
  threads GROUP [--all] [--older]
                              List the threads in a group. --all also lists
                              the threads you muted. ✓ marks people you
                              trust, and ✓ via bob people you trust
                              through bob. A new group starts with the last
                              30 days, and at least the newest 100 threads
                              of each relay. --older first fetches the 100
                              before those you have
  show POST [--all] [--peek]  Show a thread and mark it read. --all also
                              shows the posts of people you muted. With
                              --peek, nothing is marked read
  raw POST                    Show the signed Nostr event that a post is, as
                              JSON on one line, for other Nostr programs
                              to take. `kremvax raw POST | jq` is easier to
                              read
  mark-read POST...           Mark only these posts read
  reading-mode [MODE]         Show or set how posts from people you don't
                              know are shown: everyone (the default),
                              collapse (each run of them is one line, and
                              their threads go to the end of the list), or
                              trusted (left out, and counted). People you
                              trust, and the people they or you reply to
                              in a thread, are always shown

Writing (sent to your relays at once, or if none can be reached, at the
next sync):
  post [GROUP] [--file PATH | --draft]
                              Start a new thread. --draft prints the draft
                              the editor would start from, and posts nothing
  reply POST [--file PATH | --draft]
                              Reply to a post. In a post or a reply,
                              @name mentions someone you trust and a
                              pasted npub anyone: they are tagged, so they
                              can find it
  mentionable                 List the people you can mention by name, the
                              nearest first, and what to write for each
  like POST                   Like a post. Likes are public. `show` counts
                              the likes of the people whose posts it would
                              show you: not those you muted, nor people your
                              reading mode hides
  unlike POST                 Take back your like
  delete POST [--yes]         Ask relays to delete one of your posts
  outbox                      List posts waiting to be sent, and relays
                              that missed some
  profile                     Show your profile
  profile set [--name NAME] [--display-name NAME] [--about TEXT] [--picture URL]

Muting (kept on this machine; nothing is published or deleted):
  mute author PERSON          Hide everything PERSON writes
  mute thread POST            Hide a thread from thread lists
  unmute author PERSON        Show PERSON's posts again
  unmute thread POST          Show the thread again
  muted                       List what you muted

Trust (your trust list is public: it is published at once):
  trust PERSON                Mark PERSON as someone you trust (✓)
  untrust PERSON              Stop trusting PERSON
  trusted [--all]             List the people you trust, and those you
                              don't. --all also lists the people you trust
                              through others
  trust-depth [N]             Show or set how far trust spreads through
                              trust lists: 1 is only the people you trust,
                              2 (the default) adds the people they trust,
                              and 3, the most, the people those trust
  distrust PERSON             Don't trust PERSON, even through others, and
                              stop counting their trust list (✗). Kept on
                              this machine; never published
  undistrust PERSON           Undo distrust

Traffic (kept on this machine, and only if you ask):
  traffic [--daily]           Show what Kremvax asked of each relay, and the
                              data that took, hour by hour for the last 24
                              hours. --daily shows the last 30 days, day by
                              day
  traffic on                  Keep these statistics from now on, for 30 days,
                              for the graphical client too
  traffic off                 Stop keeping them
  traffic clear               Delete those kept so far

POST is an id from `threads` or `show`: the first 8 or more hex digits,
a full hex id, or a note1/nevent1 id. PERSON is an npub1 key, a POST,
which names its author, or a name from someone's profile. Anyone can
copy a name: when you trust someone, check their npub.

`post` and `reply` open your editor ($VISUAL, $EDITOR, or vi) on a draft:
header lines (Group:, Subject:), a blank line, then the body. With
--file, the draft is read from PATH instead (- for standard input), and
the GROUP of `post` stands in for a missing Group: header.

With --json, a command prints one JSON object instead of sentences, and
an error is a JSON object too, with a kind programs can act on: see
docs/json-output.md. `post` and `reply` then need --file or --draft,
`export` needs --file or --folder, and `delete` needs --yes. Nothing is sent
before the next sync.
";

/// A failure, and whether it was the command line's fault.
enum Failure {
    Usage(String),
    Error(Box<dyn std::error::Error>),
    /// An error with a kind of its own for `--json`, and fields for it.
    Kind {
        kind: &'static str,
        message: String,
        fields: Box<json::ErrorFields>,
    },
}

impl<E: std::error::Error + 'static> From<E> for Failure {
    fn from(e: E) -> Self {
        Self::Error(Box::new(e))
    }
}

type Res<T = ()> = Result<T, Failure>;

fn usage<T>(msg: impl Into<String>) -> Res<T> {
    Err(Failure::Usage(msg.into()))
}

fn fail<T>(msg: impl Into<String>) -> Res<T> {
    Err(Failure::Error(msg.into().into()))
}

/// No relay answered a sync or a scan: with `--json`, the relays' reports
/// go with the error.
fn unreached(message: &str, relays: &[RelayReport]) -> Failure {
    Failure::Kind {
        kind: "unreached",
        message: message.to_string(),
        fields: Box::new(json::ErrorFields {
            relays: Some(relays.iter().map(json::Relay::from).collect()),
            ..Default::default()
        }),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = take_flag(&mut args, "--json");
    match run(args, json).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => report(failure, json),
    }
}

/// Say what went wrong: on standard error, or with `--json` as a JSON
/// object on standard output. Usage mistakes exit with 2, errors with 1.
fn report(failure: Failure, json: bool) -> ExitCode {
    let (code, kind, message, fields) = match failure {
        Failure::Usage(msg) if !json => {
            eprintln!("kremvax: {msg}\nRun `kremvax help` for usage.");
            return ExitCode::from(2);
        }
        Failure::Error(e) if !json => {
            eprintln!("kremvax: {e}");
            return ExitCode::FAILURE;
        }
        Failure::Kind { message, .. } if !json => {
            eprintln!("kremvax: {message}");
            return ExitCode::FAILURE;
        }
        Failure::Usage(msg) => (2, "usage", msg, json::ErrorFields::default()),
        Failure::Error(e) => {
            let (kind, fields) = match e.downcast_ref::<kremvax_client::Error>() {
                Some(e) => json::library_error(e),
                None => ("error", json::ErrorFields::default()),
            };
            (1, kind, e.to_string(), fields)
        }
        Failure::Kind {
            kind,
            message,
            fields,
        } => (1, kind, message, *fields),
    };
    let _ = print_json(&json::ErrorOut::new(kind, message, fields));
    ExitCode::from(code)
}

/// Print one JSON object on a line of its own.
fn print_json(value: &impl Serialize) -> Res {
    println!("{}", serde_json::to_string(value)?);
    Ok(())
}

// --- Arguments ---------------------------------------------------------------

/// Remove `--name VALUE` or `--name=VALUE` from `args`, every time it occurs.
fn take_values(args: &mut Vec<String>, name: &str) -> Res<Vec<String>> {
    let mut values = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == name {
            if i + 1 >= args.len() {
                return usage(format!("{name} needs a value"));
            }
            values.push(args.remove(i + 1));
            args.remove(i);
        } else if let Some(v) = args[i].strip_prefix(&format!("{name}=")) {
            values.push(v.to_string());
            args.remove(i);
        } else {
            i += 1;
        }
    }
    Ok(values)
}

fn take_value(args: &mut Vec<String>, name: &str) -> Res<Option<String>> {
    let mut values = take_values(args, name)?;
    if values.len() > 1 {
        return usage(format!("{name} given more than once"));
    }
    Ok(values.pop())
}

/// Remove `--name N`, a number of `things` of at least 1.
fn take_number(args: &mut Vec<String>, name: &str, things: &str) -> Res<Option<u64>> {
    match take_value(args, name)? {
        None => Ok(None),
        Some(n) => match n.parse::<u64>() {
            Ok(n) if n > 0 => Ok(Some(n)),
            _ => usage(format!("{name} needs a number of {things}, not {n:?}")),
        },
    }
}

fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != name);
    args.len() != before
}

/// Check that exactly `names.len()` plain arguments are left.
fn positional<const N: usize>(args: Vec<String>, names: [&str; N]) -> Res<[String; N]> {
    if let Some(opt) = args.iter().find(|a| a.starts_with("--")) {
        return usage(format!("unknown option {opt}"));
    }
    let count = args.len();
    args.try_into().or_else(|_| {
        if count < N {
            usage(format!("missing {}", names[count]))
        } else {
            usage("too many arguments")
        }
    })
}

fn group(name: &str) -> Res<GroupName> {
    Ok(GroupName::parse(name)?)
}

/// The group, or branch of groups, that may be the last argument.
fn prefix(args: Vec<String>) -> Res<Option<GroupName>> {
    if args.is_empty() {
        return Ok(None);
    }
    let [name] = positional(args, ["group name"])?;
    Ok(Some(group(&name)?))
}

fn paths(home: Option<String>) -> Res<Paths> {
    match Paths::resolve(home.as_deref().map(std::path::Path::new)) {
        Some(p) => Ok(p),
        None => fail("cannot find your home directory; use --home DIR"),
    }
}

// --- Commands ----------------------------------------------------------------

async fn run(mut args: Vec<String>, json: bool) -> Res {
    let home = take_value(&mut args, "--home")?;
    if args.is_empty()
        || matches!(args[0].as_str(), "help" | "-h" | "--help")
        || take_flag(&mut args, "--help")
    {
        let text = format!(
            "{USAGE}\nFiles live in {}.\n\
             With --home DIR or KREMVAX_HOME=DIR, everything is kept under DIR instead.\n",
            Paths::standard_places()
        );
        if json {
            return print_json(&json::Usage { usage: text });
        }
        print!("{text}");
        return Ok(());
    }
    if matches!(args[0].as_str(), "version" | "--version") {
        args.remove(0);
        positional(args, [])?;
        if json {
            return print_json(&json::Version::new());
        }
        println!("kremvax {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let command = args.remove(0);
    let paths = paths(home)?;

    if command == "init" {
        let relays = take_values(&mut args, "--relay")?
            .iter()
            .map(|r| config::parse_relay_url(r))
            .collect::<Result<Vec<_>, _>>()?;
        let import = take_flag(&mut args, "--import");
        if import && !args.is_empty() && !args.iter().any(|a| a.starts_with("--")) {
            // Don't repeat the argument: it may be the key.
            return usage(
                "give the key on standard input, not as an argument: a key on the \
                 command line is kept in your shell history and other users can \
                 see it while the command runs",
            );
        }
        positional(args, [])?;
        return if import {
            import_key(paths, &relays, json).await
        } else {
            init(paths, &relays, json).await
        };
    }

    let k = Kremvax::open(paths).await?;
    match command.as_str() {
        "whoami" => {
            positional(args, [])?;
            if json {
                return print_json(&json::Whoami {
                    pubkey: k.public_key().to_hex(),
                    npub: k.npub(),
                    files: files(&k),
                });
            }
            print_identity(&k, "only you can read it; keep a backup", "");
        }
        "relays" => {
            positional(args, [])?;
            if json {
                let relays = k.relays().iter().map(|r| r.to_string()).collect();
                return print_json(&json::Relays { relays });
            }
            if k.relays().is_empty() {
                println!("No relays yet. Add one with: kremvax relay add wss://relay.example");
            }
            for url in k.relays() {
                println!("{url}");
            }
        }
        "relay" => {
            let [action, url] = positional(args, ["add or remove", "relay URL"])?;
            let url = config::parse_relay_url(&url)?;
            let changed = match action.as_str() {
                "add" => k.add_relay(&url)?,
                "remove" => k.remove_relay(&url)?,
                other => {
                    return usage(format!("unknown relay action {other:?}; use add or remove"));
                }
            };
            if json {
                let relay = url.to_string();
                return print_json(&json::RelayChange { relay, changed });
            }
            match (action.as_str(), changed) {
                ("add", true) => println!("Added {url}."),
                ("add", false) => println!("{url} is already in your list."),
                (_, true) => println!("Removed {url}."),
                (_, false) => println!("{url} is not in your list."),
            }
        }
        "subscribe" => {
            let [name] = positional(args, ["group name"])?;
            let g = group(&name)?;
            let changed = k.subscribe(&g)?;
            if json {
                let group = g.to_string();
                return print_json(&json::Subscription { group, changed });
            }
            if changed {
                println!("Subscribed to {g}. Run `kremvax sync` to fetch its threads.");
            } else {
                println!("You are already subscribed to {g}.");
            }
        }
        "unsubscribe" => {
            let [name] = positional(args, ["group name"])?;
            let g = group(&name)?;
            let changed = k.unsubscribe(&g)?;
            if json {
                let group = g.to_string();
                return print_json(&json::Subscription { group, changed });
            }
            if changed {
                println!("Unsubscribed from {g}. Its posts stay in your local store.");
            } else {
                println!("You are not subscribed to {g}.");
            }
        }
        "groups" => {
            positional(args, [])?;
            groups(&k, json).await?;
        }
        "browse" => {
            let scan = take_flag(&mut args, "--scan");
            let traffic = take_flag(&mut args, "--traffic");
            if traffic && !scan {
                return usage("--traffic needs --scan: without it, browse asks no relay");
            }
            let days = take_number(&mut args, "--days", "days")?.unwrap_or(30);
            let prefix = prefix(args)?;
            browse(&k, prefix.as_ref(), scan, traffic, days, json).await?;
        }
        "sync" => {
            let traffic = take_flag(&mut args, "--traffic");
            let verbose = take_flag(&mut args, "--verbose");
            let whole = take_flag(&mut args, "--whole");
            positional(args, [])?;
            if verbose && json {
                return usage("--verbose doesn't go with --json, which prints one object");
            }
            sync(&k, whole, traffic, verbose, json).await?;
        }
        "traffic" => traffic::command(&k, args, json)?,
        "replies" => {
            positional(args, [])?;
            replies_to_you(&k, json).await?;
        }
        "posts" => posts::command(&k, args, json).await?,
        "people" => people::command(&k, args, json).await?,
        "export" => export::command(&k, args, json).await?,
        "likes" => {
            let peek = take_flag(&mut args, "--peek");
            positional(args, [])?;
            likes_of_you(&k, peek, json).await?;
        }
        "threads" => {
            let all = take_flag(&mut args, "--all");
            let older = take_flag(&mut args, "--older");
            let [name] = positional(args, ["group name"])?;
            threads(&k, &group(&name)?, all, older, json).await?;
        }
        "show" => {
            let all = take_flag(&mut args, "--all");
            let peek = take_flag(&mut args, "--peek");
            let [id] = positional(args, ["post id"])?;
            let id = k.resolve(&id).await?;
            let view = k.thread(&id).await?;
            if json {
                print_json(&json::Show::from(&view))?;
            } else {
                print!("{}", render_thread(&view, all));
            }
            if peek {
                return Ok(());
            }
            // Posts of muted people are marked read only when shown, and
            // posts the reading mode hides aren't. The JSON gives every post
            // in full, so a front end that shows muted posts marks them
            // read when it does, with `mark-read`.
            let ids: Vec<_> = view
                .posts
                .iter()
                .filter(|p| (all || !p.muted) && !p.hidden)
                .map(|p| p.id)
                .collect();
            k.mark_read(&ids)?;
        }
        "raw" => {
            // It is one JSON object already, with --json or without.
            let [id] = positional(args, ["post id"])?;
            let event = k.raw(&k.resolve(&id).await?).await?;
            println!("{}", raw::line(&event));
        }
        "mark-read" => mark_read(&k, args, json).await?,
        "mentionable" => {
            positional(args, [])?;
            mentionable(&k, json).await?;
        }
        "mute" | "unmute" => {
            let [what, target] = positional(args, ["author or thread", "who or which post"])?;
            mute(&k, command == "mute", &what, &target, json).await?;
        }
        "muted" => {
            positional(args, [])?;
            muted(&k, json).await?;
        }
        "trust" | "untrust" => {
            let [target] = positional(args, ["who (a name, a post or an npub)"])?;
            trust_person(&k, command == "trust", &target, json).await?;
        }
        "trusted" => {
            let all = take_flag(&mut args, "--all");
            positional(args, [])?;
            trusted(&k, all, json).await?;
        }
        "distrust" | "undistrust" => {
            let [target] = positional(args, ["who (a name, a post or an npub)"])?;
            distrust_person(&k, command == "distrust", &target, json).await?;
        }
        "reading-mode" => {
            let mode = match args.len() {
                0 => None,
                _ => {
                    let [mode] = positional(args, ["mode"])?;
                    match mode.parse::<ReadingMode>() {
                        Ok(m) => Some(m),
                        Err(e) => return usage(e.to_string()),
                    }
                }
            };
            reading_mode(&k, mode, json)?;
        }
        "trust-depth" => {
            let depth = match args.len() {
                0 => None,
                _ => {
                    let [n] = positional(args, ["depth"])?;
                    match n.parse::<u8>() {
                        Ok(d) => Some(d),
                        Err(_) => return usage(format!("the trust depth is a number, not {n:?}")),
                    }
                }
            };
            trust_depth(&k, depth, json).await?;
        }
        "post" => {
            let file = take_value(&mut args, "--file")?;
            let draft = take_flag(&mut args, "--draft");
            let group = match args.len() {
                0 => None,
                _ => {
                    let [name] = positional(args, ["group name"])?;
                    let group = group(&name)?;
                    // Before the editor opens, not once the post is written.
                    compose::check_group(&group).map_err(kremvax_client::Error::from)?;
                    Some(group)
                }
            };
            let source = draft_source(file.as_deref(), draft, json)?;
            let template = k.thread_draft(group.as_ref());
            if source == Source::Draft {
                return print_draft(template, json);
            }
            let retry = "kremvax post --file";
            write_post(
                &k,
                &template,
                file.as_deref(),
                group.as_ref(),
                None,
                retry,
                json,
            )
            .await?;
        }
        "reply" => {
            let file = take_value(&mut args, "--file")?;
            let draft = take_flag(&mut args, "--draft");
            let [id] = positional(args, ["post id"])?;
            let source = draft_source(file.as_deref(), draft, json)?;
            let parent = k.resolve(&id).await?;
            let template = k.reply_draft(&parent).await?;
            if source == Source::Draft {
                return print_draft(template, json);
            }
            let retry = format!("kremvax reply {} --file", short_id(&parent));
            write_post(
                &k,
                &template,
                file.as_deref(),
                None,
                Some(&parent),
                &retry,
                json,
            )
            .await?;
        }
        "delete" => {
            let yes = take_flag(&mut args, "--yes");
            let [id] = positional(args, ["post id"])?;
            delete(&k, &id, yes, json).await?;
        }
        "like" | "unlike" => {
            let [id] = positional(args, ["post id"])?;
            like(&k, command == "like", &id, json).await?;
        }
        "outbox" => {
            positional(args, [])?;
            outbox(&k, json)?;
        }
        "profile" => profile(&k, args, json).await?,
        other => return usage(format!("unknown command {other:?}")),
    }
    Ok(())
}

/// The identity `init` set up, as JSON.
fn print_init(k: &Kremvax) -> Res {
    print_json(&json::Init {
        pubkey: k.public_key().to_hex(),
        npub: k.npub(),
        files: files(k),
        relays: k.relays().iter().map(|r| r.to_string()).collect(),
    })
}

/// Where the secret key and the config are, for `whoami` and `init`.
fn files(k: &Kremvax) -> json::Files {
    let p = k.paths();
    json::Files::new(&absolute(&p.secret_key_file()), &absolute(&p.config_file))
}

/// `path` made absolute, for showing. A relative `--home` is relative to
/// where `kremvax` ran, which a front end reading the path may not know.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

async fn init(paths: Paths, relays: &[kremvax_client::RelayUrl], json: bool) -> Res {
    let k = Kremvax::init(paths, relays).await?;
    if json {
        return print_init(&k);
    }
    println!("Created a new identity.");
    println!();
    print_identity(&k, "only you can read it; keep a backup", "  ");
    println!();
    next_steps(&k, relays);
    Ok(())
}

/// `init --import`: set up an identity with a key from another client.
async fn import_key(paths: Paths, relays: &[kremvax_client::RelayUrl], json: bool) -> Res {
    if paths.has_identity() {
        // Say so before asking for the key.
        return Err(kremvax_client::Error::AlreadyInitialized(paths.secret_key_file()).into());
    }
    let secret = read_secret_key()?;
    let k = Kremvax::import(paths, &secret, relays).await?;
    drop(secret);
    if json {
        // Fetch the profile and trust list, as below; without a relay,
        // Kremvax still won't change them until a sync reaches one.
        let _ = k.sync().await;
        return print_init(&k);
    }
    println!("Using the key you gave.");
    println!();
    print_identity(&k, "a copy only you can read", "  ");
    println!();
    println!("Check that this is your public key. If it isn't, you gave another key:");
    println!(
        "remove {} and run `kremvax init --import` again.",
        absolute(&k.paths().secret_key_file()).display()
    );
    println!();
    println!("Fetching your profile and trust list from your relays...");
    let synced = k.sync().await;
    if k.own_events_fetched()? {
        match k.profile(&k.public_key()).await? {
            Some(p) => {
                let name = p.display_name.or(p.name).unwrap_or_default();
                println!("Found your profile: {}", clean(&name));
            }
            None => println!(
                "No profile found on these relays. Set one with: kremvax profile set --name NAME"
            ),
        }
        let trusted = k.trusted().await?.len();
        if trusted > 0 {
            let people = if trusted == 1 {
                "1 person".to_string()
            } else {
                format!("{trusted} people")
            };
            println!("Found your trust list: {people} (see `kremvax trusted`)");
        }
    } else {
        if let Err(e) = synced {
            println!("  {}", clean(&e.to_string()));
        }
        println!("No relay answered. Until a sync reaches one, Kremvax won't change your");
        println!("profile or trust list, since that would replace the versions there.");
        println!("Reading and posting work as usual.");
    }
    println!();
    next_steps(&k, relays);
    Ok(())
}

/// Read a secret key from standard input: from a prompt that hides what
/// is typed, on a terminal, or else the first line that isn't blank.
fn read_secret_key() -> Res<String> {
    let mut stdin = std::io::stdin();
    if !stdin.is_terminal() {
        let mut text = String::new();
        stdin.by_ref().take(64 * 1024).read_to_string(&mut text)?;
        let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        return Ok(line.to_string());
    }
    let hidden = set_echo(false);
    if hidden {
        eprint!("Secret key (nsec1... or hex; it won't show as you type or paste): ");
    } else {
        eprint!("Secret key (nsec1... or hex): ");
    }
    std::io::stderr().flush()?;
    let mut line = String::new();
    let read = stdin.read_line(&mut line);
    if hidden {
        set_echo(true);
        eprintln!();
    }
    read?;
    Ok(line)
}

/// Turn the terminal's echo on or off with `stty`. Returns whether it
/// worked.
fn set_echo(on: bool) -> bool {
    Command::new("stty")
        .arg(if on { "echo" } else { "-echo" })
        .stdin(std::process::Stdio::inherit())
        .status()
        .is_ok_and(|s| s.success())
}

/// Your public key, where your secret key and config are, and your
/// relays, each line after `indent`: what `init` and `whoami` print.
fn print_identity(k: &Kremvax, key_note: &str, indent: &str) {
    let p = k.paths();
    println!("{indent}Public key:  {}", k.npub());
    println!(
        "{indent}Secret key:  {} ({key_note})",
        absolute(&p.secret_key_file()).display()
    );
    println!(
        "{indent}Config:      {}",
        absolute(&p.config_file).display()
    );
    let list: Vec<String> = k.relays().iter().map(|r| r.to_string()).collect();
    if list.is_empty() {
        println!("{indent}Relays:      none (add one with `kremvax relay add URL`)");
    } else {
        println!("{indent}Relays:      {}", list.join(", "));
    }
}

/// What to do after `init`.
fn next_steps(k: &Kremvax, relays: &[kremvax_client::RelayUrl]) {
    if relays.is_empty() && k.relays() == kremvax_client::default_relays() {
        println!("These are public relays: anyone can read what you post to them.");
        println!("To use your own relays, edit the list with `kremvax relay add` and");
        println!("`kremvax relay remove`.");
        println!();
    }
    if k.relays().is_empty() {
        println!("Next, add a relay and subscribe to a group:");
        println!("  kremvax relay add wss://relay.example");
    } else {
        println!("Next, subscribe to a group:");
    }
    println!("  kremvax subscribe comp.lang.lisp");
    println!("  kremvax sync");
}

async fn groups(k: &Kremvax, json: bool) -> Res {
    let groups = k.groups().await?;
    if json {
        return print_json(&json::Groups::new(k.reading_mode(), &groups));
    }
    if groups.is_empty() {
        println!("You are not subscribed to any groups.");
        println!("Try: kremvax subscribe comp.lang.lisp");
        return Ok(());
    }
    let width = groups
        .iter()
        .map(|g| g.group.as_str().len())
        .max()
        .unwrap_or(0);
    let mut hidden = false;
    for g in &groups {
        let mut line = format!(
            "{:width$}  {}, {}, {} new",
            g.group.as_str(),
            plural(g.threads, "thread"),
            plural(g.posts, "post"),
            g.unread
        );
        if g.unknown_posts > 0 {
            hidden = true;
            let _ = write!(line, ", {} hidden", g.unknown_posts);
        }
        println!("{line}");
    }
    if hidden {
        println!();
        println!(
            "Hidden: posts from people you don't know, which your reading mode ({}) hides. \
             `kremvax reading-mode everyone` shows them.",
            k.reading_mode()
        );
    }
    Ok(())
}

/// Send what the command has just put in the outbox, and say what became of
/// it. It has worked already, so nothing here makes it fail.
async fn send_now(k: &Kremvax) -> Res {
    let report = match k.send().await {
        Ok(report) => report,
        Err(e) => {
            println!("Not sent yet: {e}. It goes out at the next `kremvax sync`.");
            return Ok(());
        }
    };
    print!("{}", describe_sending(&report, &k.missed()?));
    Ok(())
}

/// Where what waited in the outbox went, and why not everywhere.
fn describe_sending(report: &SyncReport, missed: &[Missed]) -> String {
    let mut out = String::new();
    let yours = match report.relays.len() {
        1 => "your relay".to_string(),
        n => format!("your {n} relays"),
    };
    let sent = report.sent.len();
    let has_all = |r: &&RelayReport| r.accepted >= sent;
    let took = report.relays.iter().filter(has_all).count();
    // What was written earlier, and waited.
    let more = match sent {
        0 | 1 => String::new(),
        n => format!(", with {} that waited", plural(n - 1, "item")),
    };
    let _ = match sent {
        0 if report.unsent.is_empty() => writeln!(out, "Another Kremvax has sent it already."),
        0 => writeln!(out, "Not sent yet. It goes out at the next `kremvax sync`:"),
        _ if took == report.relays.len() => writeln!(out, "Sent to {yours}{more}."),
        _ => writeln!(
            out,
            "Sent to {took} of {yours}{more}. Later syncs offer it to the rest:"
        ),
    };
    for relay in &report.relays {
        let why = if !relay.connected {
            relay.problems.first().cloned()
        } else if sent > 0 && relay.accepted < sent {
            let missed = missed.iter().find(|m| m.relay == relay.url);
            missed.and_then(|m| m.last_error.clone())
        } else {
            continue;
        };
        let why = why.unwrap_or_else(|| "not taken".to_string());
        let _ = writeln!(out, "  {}: {}", relay.url, clean(&why));
    }
    // Those no relay took. The reasons name the relays that were asked.
    if report.relays.iter().any(|r| r.connected) {
        for (id, why) in &report.unsent {
            let _ = writeln!(out, "  {} not taken: {}", short_id(id), clean(why));
        }
    }
    out
}

async fn sync(k: &Kremvax, whole: bool, traffic: bool, verbose: bool, json: bool) -> Res {
    let mut opts = SyncOptions::default();
    if whole {
        opts.whole_after = Duration::ZERO;
    }
    let mut live = None;
    if verbose {
        opts.progress = progress::log(&k.relays(), &k.subscriptions()?);
    } else if !json {
        live = progress::Live::start(&k.relays());
        opts.progress = live.as_ref().map(Live::listener).unwrap_or_default();
    }
    let result = k.catch_up_with(&opts).await;
    if let Some(live) = live {
        live.stop();
    }
    let report = result?;
    if verbose {
        println!();
    }
    if json {
        if report.relays.iter().all(|r| !r.connected) {
            return Err(unreached("no relay could be reached", &report.relays));
        }
        return print_json(&json::Sync::new(&report, traffic));
    }
    if !report.sent.is_empty() {
        println!(
            "Sent {} from your outbox.",
            plural(report.sent.len(), "item")
        );
    }
    if !report.unsent.is_empty() {
        println!(
            "{} in your outbox could not be sent; trying again at the next sync:",
            plural(report.unsent.len(), "item")
        );
        for (id, why) in &report.unsent {
            println!("  {}: {}", short_id(id), clean(why));
        }
    }
    print_relays(&report.relays, Some(report.groups.len()));
    if !traffic {
        println!("{}", traffic::render_took(report.took));
    }
    print_missed(&k.missed()?);
    if report.new_posts > 0 {
        println!("{} to read.", plural_new(report.new_posts, "post"));
    }
    match (report.replies.len(), report.mentions.len()) {
        (0, 0) => {}
        (1, 0) => println!("1 new reply to you. See it with `kremvax replies`."),
        (0, 1) => println!("1 new mention of you. See it with `kremvax replies`."),
        (r, m) => println!(
            "{}. See them with `kremvax replies`.",
            sentence_start(&[
                (r > 0).then(|| format!("{} to you", replies_new(r))),
                (m > 0).then(|| format!("{} of you", plural_new(m, "mention"))),
            ])
        ),
    }
    if let Some(news) = report.news_of_likes() {
        let it = if report.likes.len() == 1 {
            "it"
        } else {
            "them"
        };
        println!("{} See {it} with `kremvax likes`.", clean(&news));
    }
    if report.groups.is_empty() {
        println!(
            "You are not subscribed to any groups, so only replies to you and likes of your \
             posts were fetched."
        );
    }
    if traffic {
        traffic::print_report(&report.relays, report.took);
    }
    if report.relays.iter().all(|r| !r.connected) {
        return fail("no relay could be reached");
    }
    Ok(())
}

/// The replies to the user, newest first, with what was left out.
async fn replies_to_you(k: &Kremvax, json: bool) -> Res {
    let found = k.replies_to_you().await?;
    if json {
        return print_json(&json::Replies::from(&found));
    }
    let list = &found.replies;
    if list.is_empty() {
        println!(
            "No replies to you. Replies to your posts, posts in threads you started, and \
             posts that mention you arrive at each sync, in any group."
        );
    } else {
        println!("Replies to you: {}, {} new", list.len(), found.unread());
        println!();
        let names: Vec<String> = list.iter().map(|r| author_name(&r.author)).collect();
        let width = names
            .iter()
            .map(|n| n.chars().count())
            .max()
            .unwrap_or(0)
            .max(4);
        let groups = list
            .iter()
            .map(|r| r.group.as_str().len())
            .max()
            .unwrap_or(0)
            .max(5);
        println!(
            "  {:8}  {:10}  {:width$}  {:groups$}  SUBJECT",
            "ID", "DATE", "FROM", "GROUP"
        );
        for (r, name) in list.iter().zip(&names) {
            let pad = width - name.chars().count();
            println!(
                "{} {}  {}  {name}{:pad$}  {:groups$}  {}{}",
                if r.unread { '*' } else { ' ' },
                short_id(&r.id),
                utc_date(r.created_at),
                "",
                r.group.as_str(),
                clean(&r.subject),
                if r.mentions_you {
                    "  (mentions you)"
                } else {
                    ""
                },
            );
        }
        println!();
        if found.unread() > 0 {
            println!("* is new. Read a reply in its thread with `kremvax show ID`.");
        } else {
            println!("Read a reply in its thread with `kremvax show ID`.");
        }
        for line in legend(list.iter().map(|r| &r.author)) {
            println!("{line}");
        }
    }
    let mut left_out = Vec::new();
    if found.unknown > 0 {
        left_out.push(format!(
            "{} from people you don't know, which your reading mode ({}) hides",
            replies(found.unknown),
            found.mode
        ));
    }
    if found.muted > 0 {
        left_out.push(format!(
            "{} by people you muted or in threads you muted",
            replies(found.muted)
        ));
    }
    if !left_out.is_empty() {
        println!("Not listed: {}.", left_out.join(", and "));
    }
    Ok(())
}

/// The user's posts that people like, the latest like first, with what was
/// left out. Unless they only `peek`, the likes are old news afterwards.
async fn likes_of_you(k: &Kremvax, peek: bool, json: bool) -> Res {
    let found = k.likes_of_you().await?;
    if json {
        print_json(&json::LikesOfYou::from(&found))?;
    } else {
        print!("{}", render_likes_of_you(&found));
    }
    if !peek {
        k.mark_likes_seen(&found)?;
    }
    Ok(())
}

/// The longest title of a post in the list of likes.
const TITLE: usize = 60;

fn render_likes_of_you(found: &LikesOfYou) -> String {
    let mut out = String::new();
    let list = &found.posts;
    if list.is_empty() {
        out.push_str(
            "No likes of your posts yet. They arrive at each sync, in any group, subscribed \
             or not.\n",
        );
    } else {
        let _ = writeln!(
            out,
            "People like {} of yours, {} with new likes.\n",
            plural(list.len(), "post"),
            found.new_posts()
        );
        let groups = list
            .iter()
            .map(|p| p.group.as_str().len())
            .max()
            .unwrap_or(0)
            .max(5);
        let _ = writeln!(
            out,
            "  {:8}  {:10}  {:groups$}  POST",
            "ID", "LATEST", "GROUP"
        );
        for p in list {
            let title = clean(p.title());
            let mut short: String = title.chars().take(TITLE).collect();
            if title.chars().count() > TITLE {
                short.push('…');
            }
            let _ = writeln!(
                out,
                "{} {}  {}  {:groups$}  {short}",
                if p.new > 0 { '*' } else { ' ' },
                short_id(&p.id),
                utc_date(p.liked_at),
                p.group.as_str(),
            );
            if let Some(likes) = likes_line(&p.likes) {
                let _ = writeln!(out, "  {:8}  {likes}", "");
            }
            // Say whose likes are new, unless they all are.
            if p.new > 0 && p.new < p.likes.count {
                let _ = writeln!(out, "  {:8}  New: {}", "", clean(&p.who_new()));
            }
        }
        out.push('\n');
        if found.new_posts() > 0 {
            out.push_str("* has new likes. ");
        }
        out.push_str("Read a post in its thread with `kremvax show ID`.\n");
        for line in legend(list.iter().flat_map(|p| &p.likes.people)) {
            let _ = writeln!(out, "{line}");
        }
    }
    let mut left_out = Vec::new();
    if found.unknown > 0 {
        left_out.push(format!(
            "{} from people you don't know, which your reading mode ({}) hides",
            plural(found.unknown, "like"),
            found.mode
        ));
    }
    if found.muted > 0 {
        left_out.push(format!(
            "{} from people you muted or in threads you muted",
            plural(found.muted, "like")
        ));
    }
    if !left_out.is_empty() {
        let _ = writeln!(out, "Not counted: {}.", left_out.join(", and "));
    }
    out
}

/// What each relay did in a sync or a scan. For a sync, `groups` is how many
/// the user follows.
fn print_relays(relays: &[RelayReport], groups: Option<usize>) {
    for r in relays {
        print!("{}", describe_relay(r, groups));
    }
}

fn describe_relay(r: &RelayReport, groups: Option<usize>) -> String {
    let mut out = String::new();
    if r.connected {
        let _ = write!(
            out,
            "{}: {} new, {} already here",
            r.url, r.new, r.duplicates
        );
        if let Some(groups) = groups {
            let _ = write!(out, ", {} s", traffic::seconds(r.traffic.total().waited));
            let _ = match r.whole {
                0 => Ok(()),
                n if n >= groups => write!(out, ", whole sync"),
                n => write!(out, ", {n} of {} in full", plural(groups, "group")),
            };
        }
        let _ = writeln!(out);
    } else {
        let _ = writeln!(out, "{}: not reached", r.url);
    }
    for problem in &r.problems {
        let _ = writeln!(out, "  {}", clean(problem));
    }
    if r.only_whole > 0 {
        let how = if Some(r.whole) >= groups {
            "with the whole sync"
        } else {
            "by asking in full"
        };
        let _ = writeln!(out, "  {} came only {how}", plural(r.only_whole, "item"));
    }
    if let Some(left) = r.waiting {
        let left = [
            (left.groups > 0).then(|| plural(left.groups, "group")),
            left.you.then(|| "replies to you".to_string()),
            left.people.then(|| "people you trust".to_string()),
        ];
        let left: Vec<String> = left.into_iter().flatten().collect();
        let _ = writeln!(
            out,
            "  not asked about in full yet: {}. The next `kremvax sync` goes on with that",
            left.join(", ")
        );
    }
    if r.capped {
        let _ = writeln!(out, "  stopped at its limit; older posts were left out");
    }
    if r.invalid > 0 {
        let _ = writeln!(
            out,
            "  dropped {} (bad signature, future date, or not what was asked for)",
            plural(r.invalid, "event")
        );
    }
    out
}

/// The relays that haven't taken everything another relay has.
fn print_missed(missed: &[Missed]) {
    for m in missed {
        print!("{} still to reach {}", plural(m.items, "item"), m.relay);
        match &m.last_error {
            Some(why) => println!("; last problem: {}", clean(why)),
            None => println!(),
        }
    }
}

async fn browse(
    k: &Kremvax,
    prefix: Option<&GroupName>,
    scan: bool,
    traffic: bool,
    days: u64,
    json: bool,
) -> Res {
    let mut unreached = false;
    let mut scanned = None;
    if scan {
        let report = k.scan(prefix).await?;
        if !json {
            print_scan(&report);
            if traffic {
                traffic::print_report(&report.relays, report.took);
            }
            println!();
        }
        unreached = report.relays.iter().all(|r| !r.connected);
        scanned = Some(report);
    }
    let list = k.browse(prefix, days).await?;
    if json {
        if let Some(report) = scanned.as_ref().filter(|_| unreached) {
            return Err(self::unreached(
                "no relay could be reached, so nothing new was found",
                &report.relays,
            ));
        }
        return print_json(&json::Browse::new(&list, scanned.as_ref(), traffic));
    }
    let under = prefix.map(|p| format!(" under {p}")).unwrap_or_default();
    if list.is_empty() {
        let again = match prefix {
            Some(p) => format!("kremvax browse {p} --scan"),
            None => "kremvax browse --scan".to_string(),
        };
        if scan && !unreached {
            println!("No groups{under} were found.");
        } else {
            println!("No groups{under} have been seen yet. To look on your relays, run `{again}`.");
        }
    } else {
        print!("{}", render_browse(&list));
        let mut shown = list.groups.iter().flat_map(|n| n.walk());
        if shown.any(|n| list.follows(n)) {
            println!("* subscribed.");
        }
        println!(
            "Peek at a group with `kremvax threads GROUP`; follow it with `kremvax subscribe GROUP`."
        );
    }
    if unreached {
        return fail("no relay could be reached, so nothing new was found");
    }
    Ok(())
}

fn print_scan(report: &ScanReport) {
    let names: Vec<String> = report.prefixes.iter().map(|p| p.to_string()).collect();
    if report.everything {
        print!("Scanned every group rooted at a hashtag");
        match names.as_slice() {
            [] => println!("."),
            _ => println!(", then everything under {}.", names.join(", ")),
        }
    } else {
        println!("Scanned everything under {}.", names.join(", "));
    }
    print_relays(&report.relays, None);
}

/// One line of the Browse table: a group, or a branch with everything
/// under it.
struct BrowseRow<'a> {
    label: String,
    activity: &'a Activity,
    subscribed: bool,
    /// Posts the reading mode hides.
    unknown: usize,
}

/// The lines for `tree`, indented by depth. A branch counts everything
/// under it, and says how many groups that is.
fn browse_rows<'a>(
    list: &BrowseList,
    tree: &'a [GroupNode],
    depth: usize,
    out: &mut Vec<BrowseRow<'a>>,
) {
    for node in tree {
        let node = node.compact();
        let mut label = format!("{}{}", "  ".repeat(depth), node.group);
        if !node.children.is_empty() {
            let _ = write!(label, " ({})", plural(node.groups, "group"));
        }
        out.push(BrowseRow {
            label,
            activity: &node.total,
            subscribed: list.follows(node),
            unknown: list.unknown_in(node),
        });
        browse_rows(list, &node.children, depth + 1, out);
    }
}

/// The groups as a tree.
fn render_browse(list: &BrowseList) -> String {
    let mut out = String::new();
    let mut groups = Vec::new();
    browse_rows(list, &list.groups, 0, &mut groups);
    // Posts the reading mode hides, in a column of their own when there
    // are any.
    let hidden = groups.iter().any(|r| r.unknown > 0);
    let shown = || groups.iter();
    let width = shown().map(|r| r.label.len()).max().unwrap_or(0).max(5);
    let pair = |recent: usize, all: usize| format!("{recent} / {all}");
    let threads_w = shown()
        .map(|r| pair(r.activity.recent_threads, r.activity.threads).len())
        .max()
        .unwrap_or(0)
        .max(7);
    let posts_w = shown()
        .map(|r| pair(r.activity.recent_posts, r.activity.posts).len())
        .max()
        .unwrap_or(0)
        .max(5);
    let header = format!(
        "  {:width$}  {:>threads_w$}  {:>posts_w$}{}  PEOPLE  LATEST\n",
        "GROUP",
        "THREADS",
        "POSTS",
        if hidden { "  HIDDEN" } else { "" }
    );
    let row = |r: &BrowseRow| {
        let a = r.activity;
        let latest = a.last_post_at.map(utc_date).unwrap_or_else(|| "-".into());
        let unknown = match (hidden, r.unknown) {
            (false, _) => String::new(),
            (true, 0) => format!("  {:>6}", ""),
            (true, n) => format!("  {n:>6}"),
        };
        format!(
            "{} {:width$}  {:>threads_w$}  {:>posts_w$}{unknown}  {:>6}  {latest}\n",
            if r.subscribed { '*' } else { ' ' },
            r.label,
            pair(a.recent_threads, a.threads),
            pair(a.recent_posts, a.posts),
            a.people(),
        )
    };
    let days = plural(list.recent_days as usize, "day");
    let _ = writeln!(
        out,
        "Threads and posts: in the last {days} / in all stored here. A line with\n\
         groups under it counts them too."
    );
    if hidden {
        let _ = writeln!(
            out,
            "Hidden: of those posts, how many are from people you don't know, which\n\
             your reading mode ({}) hides when you read the group.",
            list.mode
        );
    }
    let _ = writeln!(out);
    out.push_str(&header);
    groups.iter().for_each(|r| out.push_str(&row(r)));
    let _ = writeln!(out);
    out
}

async fn threads(k: &Kremvax, group: &GroupName, all: bool, older: bool, json: bool) -> Res {
    let fetched = match older {
        true => Some(k.older_threads(group).await?),
        false => None,
    };
    let unreached = |r: &OlderReport| r.relays.iter().all(|r| !r.connected);
    let unreached = fetched.as_ref().is_some_and(unreached);
    let why = "no relay could be reached, so no older threads were fetched";
    if json {
        if let Some(report) = fetched.as_ref().filter(|_| unreached) {
            return Err(self::unreached(why, &report.relays));
        }
        let list = json::Threads::new(
            group,
            k.subscriptions()?.contains(group),
            k.reading_mode(),
            &k.threads(group).await?,
            k.may_have_older(group)?,
            fetched.as_ref(),
        );
        return print_json(&list);
    }
    if let Some(report) = &fetched {
        print_older(report, unreached);
        println!();
    }
    print_threads(k, group, all).await?;
    if k.may_have_older(group)? {
        println!("There may be older threads. Get more with `kremvax threads {group} --older`.");
    }
    if unreached {
        return fail(why);
    }
    Ok(())
}

fn print_older(report: &OlderReport, unreached: bool) {
    let group = &report.group;
    match (report.threads, report.more) {
        (0, _) if unreached => {}
        (0, true) => println!("No older threads in {group} arrived this time."),
        (0, false) => println!("Your relays have no older threads in {group}."),
        (n, _) => println!("Fetched {} in {group}.", plural(n, "older thread")),
    }
    print_relays(&report.relays, None);
}

async fn print_threads(k: &Kremvax, group: &GroupName, all: bool) -> Res {
    let mut threads = k.threads(group).await?;
    let mode = k.reading_mode();
    let muted = threads.iter().filter(|t| t.muted.is_some()).count();
    // Threads the reading mode moves to the end: counted, not listed.
    let unknown_threads = threads.iter().filter(|t| t.unknown_starter).count();
    let listed = |t: &&kremvax_client::ThreadSummary| t.muted.is_none() && !t.unknown_starter;
    let hidden: usize = threads.iter().filter(listed).map(|t| t.hidden).sum();
    let unknown: usize = threads.iter().filter(listed).map(|t| t.unknown).sum();
    threads.retain(|t| !t.unknown_starter && (all || t.muted.is_none()));
    if threads.is_empty() && muted + unknown_threads > 0 {
        let mut what = Vec::new();
        if muted > 0 {
            what.push(format!("{} you muted", plural(muted, "thread")));
        }
        if unknown_threads > 0 {
            what.push(format!(
                "{} started by people you don't know",
                plural(unknown_threads, "thread")
            ));
        }
        println!("{group}: {}, and nothing else.", what.join(" and "));
        if muted > 0 {
            println!("List the muted ones with --all.");
        }
        if unknown_threads > 0 {
            println!(
                "Your reading mode ({mode}) hides the threads of people you don't know; \
                 `kremvax reading-mode everyone` lists them."
            );
        }
        return Ok(());
    }
    if threads.is_empty() {
        let subscribed = k.subscriptions()?.contains(group);
        if subscribed && group.is_top_level() {
            println!("No threads in {group} yet. Run `kremvax sync` to look for some.");
        } else if subscribed {
            println!(
                "No threads in {group} yet. Run `kremvax sync`, or start one with `kremvax post {group}`."
            );
        } else {
            println!(
                "No threads in {group}. Subscribe with `kremvax subscribe {group}`, then sync."
            );
        }
        return Ok(());
    }
    let new = threads
        .iter()
        .filter(|t| t.unread > 0 && t.muted.is_none())
        .count();
    println!(
        "{group}: {}, {new} with new posts",
        plural(threads.len() - if all { muted } else { 0 }, "thread")
    );
    println!();
    let names: Vec<String> = threads.iter().map(|t| author_name(&t.author)).collect();
    let width = names
        .iter()
        .map(|n| n.chars().count())
        .max()
        .unwrap_or(0)
        .max(6);
    // Replies the reading mode hides, in a column of their own when there
    // are any.
    let hidden_column = threads.iter().any(|t| t.unknown > 0);
    let column = |n: usize| {
        if !hidden_column {
            String::new()
        } else if n == 0 {
            format!("  {:>6}", "")
        } else {
            format!("  {n:>6}")
        }
    };
    println!(
        "  {:8}  {:10}  {:width$}  {:>7}{}  SUBJECT",
        "ID",
        "LATEST",
        "AUTHOR",
        "REPLIES",
        if hidden_column { "  HIDDEN" } else { "" }
    );
    for (t, name) in threads.iter().zip(&names) {
        let mark = match (t.muted, t.unread) {
            (Some(_), _) => 'm',
            (None, 0) => ' ',
            (None, _) => '*',
        };
        let pad = width - name.chars().count();
        println!(
            "{mark} {}  {}  {name}{:pad$}  {:>7}{}  {}",
            short_id(&t.id),
            utc_date(t.last_post_at),
            "",
            t.replies,
            column(t.unknown),
            clean(&t.subject),
        );
    }
    println!();
    if new > 0 {
        println!("* has new posts. Read a thread with `kremvax show ID`.");
    } else {
        println!("Read a thread with `kremvax show ID`.");
    }
    for line in legend(threads.iter().map(|t| &t.author)) {
        println!("{line}");
    }
    match (muted, all) {
        (0, _) => {}
        (_, true) => println!("m is a thread you muted, or started by someone you muted."),
        (n, false) => println!(
            "{} you muted not listed; list them with --all.",
            plural(n, "thread")
        ),
    }
    if hidden_column {
        println!(
            "HIDDEN counts replies from people you don't know, which your reading mode \
             ({mode}) hides."
        );
    }
    if unknown_threads > 0 {
        println!(
            "{} started by people you don't know not listed: your reading mode ({mode}) \
             hides them. `kremvax reading-mode everyone` lists them.",
            plural(unknown_threads, "thread")
        );
    }
    let mut uncounted = Vec::new();
    if hidden > 0 {
        uncounted.push(format!("{} by people you muted", replies(hidden)));
    }
    if unknown > 0 {
        uncounted.push(format!("{} from people you don't know", replies(unknown)));
    }
    if !uncounted.is_empty() {
        println!("Not counted: {}.", uncounted.join(", and "));
    }
    if !k.subscriptions()?.contains(group) {
        println!(
            "You don't follow {group}, so `kremvax sync` doesn't keep it up to date (replies \
             to you arrive all the same). `kremvax browse {group} --scan` looks again, and \
             `kremvax subscribe {group}` follows it."
        );
    }
    Ok(())
}

/// `1 reply`, `2 replies`.
fn replies(n: usize) -> String {
    if n == 1 {
        "1 reply".to_string()
    } else {
        format!("{n} replies")
    }
}

/// A thread as text. Posts by people the user muted are one line each,
/// unless `all` is true. Posts the reading mode hides are one line for
/// each run of them in collapse mode, and left out in trusted mode.
fn render_thread(view: &ThreadView, all: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", clean(&view.subject));
    let muted = view.posts.iter().filter(|p| p.muted).count();
    let hidden = view.hidden();
    let mut counts = format!(
        "{}, {}, {} new",
        view.group,
        plural(view.posts.len(), "post"),
        view.unread()
    );
    if muted > 0 {
        let _ = write!(counts, ", {muted} from people you muted");
    }
    if hidden > 0 {
        let _ = write!(counts, ", {hidden} from people you don't know");
    }
    let _ = writeln!(out, "{counts}");
    let root = short_id(&view.id);
    match view.muted {
        Some(Muted::Thread) => {
            let _ = writeln!(
                out,
                "You muted this thread. Unmute it with `kremvax unmute thread {root}`."
            );
        }
        Some(Muted::Author) => {
            let _ = writeln!(
                out,
                "You muted the person who started this thread. Unmute them with \
                 `kremvax unmute author {root}`."
            );
        }
        None => {}
    }
    if hidden > 0 {
        let _ = writeln!(
            out,
            "{}",
            match view.mode {
                ReadingMode::Trusted => format!(
                    "Your reading mode (trusted) leaves out the {}. `kremvax reading-mode \
                     collapse` shows where they are; `kremvax reading-mode everyone` shows them.",
                    from_strangers(hidden)
                ),
                _ => format!(
                    "Your reading mode ({}) folds the {} into one line for each run. \
                     `kremvax reading-mode everyone` shows them.",
                    view.mode,
                    from_strangers(hidden)
                ),
            }
        );
    }
    let _ = writeln!(out);
    let lines = view.lines();
    for line in &lines {
        let cont = &line.continuation;
        let post = match &line.shown {
            Shown::Post(i) => &view.posts[*i],
            Shown::Hidden(posts) => {
                let what = match posts.len() {
                    1 => "1 post from someone you don't know".to_string(),
                    n => format!("{n} posts from people you don't know"),
                };
                let _ = writeln!(out, "{}({what})", line.prefix);
                let _ = writeln!(out, "{}", cont.trim_end());
                continue;
            }
        };
        let mut header = format!(
            "{}{}  {}  {}",
            line.prefix,
            author_name(&post.author),
            utc_datetime(post.created_at),
            short_id(&post.id)
        );
        if post.unread {
            header.push_str("  new");
        }
        if post.pending {
            header.push_str("  (not sent yet)");
        }
        if post.muted {
            header.push_str("  (muted)");
        }
        let _ = writeln!(out, "{header}");
        let mut text = |text: &str| {
            let _ = writeln!(out, "{}", format!("{cont}{text}").trim_end());
        };
        if post.muted && !all {
            text(&format!(
                "(from someone you muted; `kremvax show {root} --all` shows it)"
            ));
            text("");
            continue;
        }
        if let Some(subject) = &post.changed_subject {
            text(&format!("Subject: {}", clean(subject)));
        }
        if post.missing_parent {
            text("(a reply to a post that is not available here)");
        }
        match &post.body {
            Some(body) => name_mentions(body, &post.mentions)
                .lines()
                .for_each(|l| text(&clean(l))),
            None => text("(deleted by its author)"),
        }
        if let Some(likes) = likes_line(&post.likes) {
            text(&likes);
        }
        text("");
    }
    // The people shown: who wrote the posts, whom the texts shown mention,
    // and who is named as liking them.
    let shown = lines
        .iter()
        .filter_map(|l| match l.shown {
            Shown::Post(i) => Some(&view.posts[i]),
            Shown::Hidden(_) => None,
        })
        .flat_map(move |p| {
            let (mentions, likers) = if p.muted && !all {
                (&[][..], Vec::new())
            } else {
                (&p.mentions[..], p.likes.named(LIKERS_SHOWN).0)
            };
            std::iter::once(&p.author)
                .chain(mentions.iter().map(|m| &m.person))
                .chain(likers)
        });
    for line in legend(shown) {
        let _ = writeln!(out, "{line}");
    }
    out
}

/// How many people a post's line of likes names.
const LIKERS_SHOWN: usize = 3;

/// Who likes a post: `♥ 5: you, alice ✓, bob and 2 more`. `None` when
/// nobody does. When some likes don't count, it says so.
fn likes_line(likes: &Likes) -> Option<String> {
    let left_out = likes.left_out();
    if likes.count == 0 && left_out.is_none() {
        return None;
    }
    let mut out = format!("♥ {}", likes.count);
    let (named, others) = likes.named(LIKERS_SHOWN);
    let mut names: Vec<String> = named
        .into_iter()
        .enumerate()
        .map(|(i, a)| match (i, likes.mine) {
            // The user comes first.
            (0, true) => "you".to_string(),
            _ => author_name(a),
        })
        .collect();
    if others > 0 && !names.is_empty() {
        names.push(format!("{others} more"));
    }
    if !names.is_empty() {
        let _ = write!(out, ": {}", and_list(&names));
    }
    if let Some(left_out) = left_out {
        let _ = write!(out, " (not counting {left_out})");
    }
    Some(out)
}

/// `1 post from someone you don't know`, `2 posts from people you don't
/// know`, without the number for one: `post from someone you don't know`.
fn from_strangers(n: usize) -> String {
    if n == 1 {
        "post from someone you don't know".to_string()
    } else {
        format!("{n} posts from people you don't know")
    }
}

/// `kremvax reading-mode [MODE]`.
fn reading_mode(k: &Kremvax, mode: Option<ReadingMode>, json: bool) -> Res {
    let old = k.reading_mode();
    if json {
        if let Some(mode) = mode {
            k.set_reading_mode(mode)?;
        }
        let now = mode.unwrap_or(old);
        return print_json(&json::Mode {
            mode: now.as_str(),
            changed: now != old,
        });
    }
    let always = format!(
        "People you trust (at trust depth {}), and the people they or you reply to in a \
         thread, are always shown.",
        k.trust_depth()
    );
    let Some(mode) = mode else {
        println!("Reading mode: {old} ({}).", old.label().to_lowercase());
        println!("{}", old.meaning());
        if old.hides() {
            println!("{always}");
        }
        println!();
        println!("The modes:");
        for m in ReadingMode::ALL {
            println!("  {:9} {}", m.as_str(), m.label());
        }
        println!("Change it with `kremvax reading-mode MODE`.");
        return Ok(());
    };
    k.set_reading_mode(mode)?;
    if mode == old {
        println!("The reading mode is already {mode}. {}", mode.meaning());
        return Ok(());
    }
    println!("Reading mode: {mode} ({}).", mode.label().to_lowercase());
    println!("{}", mode.meaning());
    if mode.hides() {
        println!("{always}");
    }
    Ok(())
}

async fn mute(k: &Kremvax, on: bool, what: &str, target: &str, json: bool) -> Res {
    let undo = if on { "unmute" } else { "mute" };
    match what {
        "author" => {
            let pubkey = k.resolve_author(target).await?;
            let npub = pubkey.to_bech32().unwrap_or_else(|_| pubkey.to_hex());
            let name = match k.profile(&pubkey).await? {
                Some(p) => kremvax_client::view::profile_name(&p).map(|n| clean(&n)),
                None => None,
            };
            let who = match name {
                Some(n) => format!("{n} ({npub})"),
                None => npub.clone(),
            };
            let changed = if on {
                k.mute(Mute::Author(pubkey)).await?
            } else {
                k.unmute(Mute::Author(pubkey)).await?
            };
            if json {
                let author = json::Person::from(&k.author(&pubkey).await?);
                return print_json(&json::MuteAuthor { author, changed });
            }
            match (on, changed) {
                (true, true) => {
                    println!("Muted {who}. Their posts are hidden here; nothing was published.");
                    println!("Undo with `kremvax {undo} author {npub}`.");
                }
                (true, false) => println!("{who} was already muted."),
                (false, true) => println!("Unmuted {who}."),
                (false, false) => println!("{who} was not muted."),
            }
        }
        "thread" => {
            let id = k.resolve(target).await?;
            let view = k.thread(&id).await?;
            let which = format!("\"{}\" in {}", clean(&view.subject), view.group);
            let changed = if on {
                k.mute(Mute::Thread(id)).await?
            } else {
                k.unmute(Mute::Thread(id)).await?
            };
            if json {
                let thread = json::ThreadRef::from(&view);
                return print_json(&json::MuteThread { thread, changed });
            }
            match (on, changed) {
                (true, true) => {
                    println!("Muted the thread {which}. Nothing was published.");
                    println!("Undo with `kremvax {undo} thread {}`.", short_id(&view.id));
                }
                (true, false) => println!("The thread {which} was already muted."),
                (false, true) => println!("Unmuted the thread {which}."),
                (false, false) => println!("The thread {which} was not muted."),
            }
        }
        other => {
            return usage(format!(
                "{other:?} can't be muted; use `kremvax {} author PERSON` or `kremvax {} thread POST`",
                if on { "mute" } else { "unmute" },
                if on { "mute" } else { "unmute" },
            ));
        }
    }
    Ok(())
}

async fn muted(k: &Kremvax, json: bool) -> Res {
    let entries = k.muted().await?;
    if json {
        return print_json(&json::MutedList::from(entries.as_slice()));
    }
    if entries.is_empty() {
        println!("You haven't muted anyone or any thread.");
        println!("Mute with `kremvax mute author PERSON` or `kremvax mute thread POST`.");
        return Ok(());
    }
    let (authors, threads): (Vec<_>, Vec<_>) = entries
        .iter()
        .partition(|e| matches!(e, MutedEntry::Author { .. }));
    if !authors.is_empty() {
        println!("People:");
        for entry in authors {
            if let MutedEntry::Author { author, muted_at } = entry {
                let npub = author
                    .pubkey
                    .to_bech32()
                    .unwrap_or_else(|_| author.pubkey.to_hex());
                println!(
                    "  {}  {npub}  muted {}",
                    clean(&author.name),
                    utc_date(*muted_at)
                );
            }
        }
    }
    if !threads.is_empty() {
        println!("Threads:");
        for entry in threads {
            if let MutedEntry::Thread {
                id,
                group,
                subject,
                muted_at,
            } = entry
            {
                let what = match (group, subject) {
                    (Some(g), Some(s)) => format!("{g}  \"{}\"", clean(s)),
                    _ => "(not in the local store)".to_string(),
                };
                println!("  {}  {what}  muted {}", short_id(id), utc_date(*muted_at));
            }
        }
    }
    println!("Unmute with `kremvax unmute author PERSON` or `kremvax unmute thread POST`.");
    Ok(())
}

async fn trust_person(k: &Kremvax, on: bool, target: &str, json: bool) -> Res {
    let pubkey = k.resolve_author(target).await?;
    let before = k.author(&pubkey).await?;
    let npub = before.npub();
    let who = who(&before);
    let changed = if on {
        k.trust(pubkey).await?
    } else {
        k.untrust(pubkey).await?
    };
    // Others trusted under the same name: one of them may be a copy.
    let namesakes = if on {
        k.namesakes(&pubkey).await?
    } else {
        Vec::new()
    };
    if json {
        return print_json(&json::PersonChange {
            person: json::Person::from(&k.author(&pubkey).await?),
            changed,
            namesakes: namesakes.iter().map(json::Person::from).collect(),
        });
    }
    match (on, changed) {
        (true, true) => {
            println!("You trust {who}. Their posts are marked {TRUSTED}.");
            if before.distrusted {
                println!("You had chosen not to trust them; that is lifted.");
            }
            println!("Your trust list is public.");
            if namesakes.is_empty() {
                println!("Undo with `kremvax untrust {npub}`.");
            }
        }
        (true, false) => println!("You already trust {who}."),
        (false, true) => {
            println!("You no longer trust {who}.");
            let after = k.author(&pubkey).await?;
            if let Some(path) = path_names(&after) {
                println!("You still trust them through {path}, as your trust depth allows.");
            }
        }
        (false, false) => match path_names(&before) {
            Some(path) => println!(
                "You trust {who} through {path}, not yourself, so nothing changed. To stop \
                 trusting them at all, use `kremvax distrust {npub}`."
            ),
            None => println!("You don't trust {who}, so nothing changed."),
        },
    }
    if !namesakes.is_empty() {
        println!();
        println!(
            "Careful: you also trust {} called {}:",
            if namesakes.len() == 1 {
                "someone else".to_string()
            } else {
                format!("{} other people", namesakes.len())
            },
            clean(&before.name)
        );
        for other in &namesakes {
            match path_names(other) {
                Some(path) => println!(
                    "  {}  {}  (through {path})",
                    clean(&other.name),
                    other.npub()
                ),
                None => println!("  {}  {}", clean(&other.name), other.npub()),
            }
        }
        println!(
            "Anyone can copy a name and a profile. If {npub} is not the key \
             they gave you, undo with `kremvax untrust {npub}`."
        );
    }
    let muted = k.muted().await?;
    if on && muted.iter().any(|m| m.mute() == Mute::Author(pubkey)) {
        println!(
            "You also muted them, so their posts stay hidden. Unmute with \
             `kremvax unmute author {npub}`."
        );
    }
    if changed {
        send_now(k).await?;
    }
    Ok(())
}

async fn distrust_person(k: &Kremvax, on: bool, target: &str, json: bool) -> Res {
    let pubkey = k.resolve_author(target).await?;
    let before = k.author(&pubkey).await?;
    let npub = before.npub();
    let who = who(&before);
    let others_before = k.trusted_through_others().await?;
    let changed = if on {
        k.distrust(pubkey).await?
    } else {
        k.undistrust(pubkey).await?
    };
    if json {
        return print_json(&json::PersonChange {
            person: json::Person::from(&k.author(&pubkey).await?),
            changed,
            namesakes: Vec::new(),
        });
    }
    let others_after = k.trusted_through_others().await?;
    // People whose trust came through this person, and changed with them.
    let changed_people = |from: &[Author], to: &[Author]| -> Vec<String> {
        from.iter()
            .filter(|a| a.pubkey != pubkey && !to.iter().any(|b| b.pubkey == a.pubkey))
            .map(|a| clean(&a.name))
            .collect()
    };
    match (on, changed) {
        (true, true) => {
            println!(
                "You don't trust {who}. They aren't trusted through anyone now, and their \
                 own trust list doesn't count for you."
            );
            if before.trusted_directly() {
                println!(
                    "They were on your trust list, so they are off it now, and your public \
                     list changes. That you don't trust them is kept on this machine."
                );
            } else {
                println!("This is kept on this machine; nothing is published.");
                if let Some(path) = path_names(&before) {
                    println!("They were trusted through {path}.");
                }
            }
            let lost = changed_people(&others_before, &others_after);
            if !lost.is_empty() {
                println!(
                    "Trusted only through {}, and no longer trusted: {}.",
                    clean(&before.name),
                    name_list(&lost)
                );
            }
            println!("Undo with `kremvax undistrust {npub}`.");
            if before.trusted_directly() {
                send_now(k).await?;
            }
        }
        (true, false) => println!("You already don't trust {who}."),
        (false, true) => {
            println!("You no longer distrust {who}.");
            let after = k.author(&pubkey).await?;
            if let Some(path) = path_names(&after) {
                println!("They are trusted through {path} again.");
            }
            let regained = changed_people(&others_after, &others_before);
            if !regained.is_empty() {
                println!(
                    "Trusted through {} again: {}.",
                    clean(&before.name),
                    name_list(&regained)
                );
            }
        }
        (false, false) => println!("You didn't distrust {who}, so nothing changed."),
    }
    Ok(())
}

/// Names for a sentence: `a`, `a and b`, `a, b and c`, or the first few and
/// how many more.
fn name_list(names: &[String]) -> String {
    const SHOWN: usize = 5;
    match names {
        [] => String::new(),
        [one] => one.clone(),
        _ if names.len() <= SHOWN => format!(
            "{} and {}",
            names[..names.len() - 1].join(", "),
            names[names.len() - 1]
        ),
        _ => format!(
            "{} and {} more",
            names[..SHOWN].join(", "),
            names.len() - SHOWN
        ),
    }
}

/// `NAME (npub1…)`, or the whole npub for someone with no profile here,
/// whose name is only a short npub.
fn who(author: &Author) -> String {
    let npub = author.npub();
    if author.is_named() {
        format!("{} ({npub})", clean(&author.name))
    } else {
        npub
    }
}

async fn trusted(k: &Kremvax, all: bool, json: bool) -> Res {
    let entries = k.trusted().await?;
    let others = k.trusted_through_others().await?;
    let distrusted = k.distrusted().await?;
    let depth = k.trust_depth();
    if json {
        return print_json(&json::TrustedList::new(
            depth,
            &entries,
            &distrusted,
            &others,
        ));
    }
    if entries.is_empty() {
        println!("You don't trust anyone yet.");
        println!(
            "Trust someone with `kremvax trust PERSON`: their npub, one of their posts, or their name."
        );
    } else {
        println!("People you trust ({TRUSTED}):");
        let names: Vec<String> = entries.iter().map(|e| clean(&e.author.name)).collect();
        let width = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
        for (entry, name) in entries.iter().zip(&names) {
            let pad = width - name.chars().count();
            println!(
                "  {name}{:pad$}  {}  trusted {}",
                "",
                entry.author.npub(),
                utc_date(entry.trusted_at)
            );
        }
        println!();
        match (depth, others.len()) {
            (1, _) => println!(
                "Trust depth 1: you trust only these people, not the people they trust. \
                 Change it with `kremvax trust-depth N`."
            ),
            (_, 0) => println!(
                "Trust depth {depth}: you trust nobody else through them yet. Their trust \
                 lists are fetched at each `kremvax sync`."
            ),
            (_, n) if !all => println!(
                "Trust depth {depth}: through them you also trust {}. List them with \
                 `kremvax trusted --all`.",
                people(n)
            ),
            (_, _) => {
                println!("Trusted through them, at trust depth {depth} ({TRUSTED} via):");
                let names: Vec<String> = others.iter().map(|a| clean(&a.name)).collect();
                let width = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
                for (author, name) in others.iter().zip(&names) {
                    let pad = width - name.chars().count();
                    println!(
                        "  {name}{:pad$}  {}  via {}",
                        "",
                        author.npub(),
                        path_names(author).unwrap_or_default()
                    );
                }
            }
        }
    }
    if !distrusted.is_empty() {
        println!();
        println!("People you don't trust ({DISTRUSTED}), kept on this machine:");
        let names: Vec<String> = distrusted.iter().map(|e| clean(&e.author.name)).collect();
        let width = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
        for (entry, name) in distrusted.iter().zip(&names) {
            let pad = width - name.chars().count();
            println!(
                "  {name}{:pad$}  {}  since {}",
                "",
                entry.author.npub(),
                utc_date(entry.distrusted_at)
            );
        }
        println!("Undo with `kremvax undistrust PERSON`.");
    }
    if entries.is_empty() {
        return Ok(());
    }
    println!();
    let waiting = k.outbox()?.iter().any(|e| trust::is_trust_list(&e.event));
    if waiting {
        println!(
            "Your trust list is public. This version goes to your relays at the next `kremvax sync`."
        );
    } else {
        println!("Your trust list is public: your relays have it as it is here.");
    }
    println!("Stop trusting someone with `kremvax untrust PERSON`.");
    Ok(())
}

async fn trust_depth(k: &Kremvax, depth: Option<u8>, json: bool) -> Res {
    let old = k.trust_depth();
    if json {
        if let Some(depth) = depth {
            k.set_trust_depth(depth)?;
        }
        let now = depth.unwrap_or(old);
        return print_json(&json::Depth {
            depth: now,
            max: trust::MAX_TRUST_DEPTH,
            changed: now != old,
        });
    }
    let Some(depth) = depth else {
        println!("Trust depth {old}: you trust {}.", depth_meaning(old));
        println!(
            "Change it with `kremvax trust-depth N`, from 1 to {}.",
            trust::MAX_TRUST_DEPTH
        );
        return Ok(());
    };
    k.set_trust_depth(depth)?;
    if depth == old {
        println!(
            "The trust depth is already {depth}: you trust {}.",
            depth_meaning(depth)
        );
        return Ok(());
    }
    println!("Trust depth {depth}: you trust {}.", depth_meaning(depth));
    if depth > old {
        println!(
            "Their trust lists are fetched at the next `kremvax sync`; the people on them \
             are marked after that."
        );
    }
    Ok(())
}

/// Whom a trust depth trusts, for a sentence.
fn depth_meaning(depth: u8) -> &'static str {
    match depth {
        1 => "only the people on your trust list",
        2 => "the people on your trust list, and the people they trust",
        _ => "the people on your trust list, the people they trust, and the people those trust",
    }
}

/// For trust through others, the names it came through, cleaned:
/// `bob`, or `alice → bob`.
fn path_names(author: &Author) -> Option<String> {
    if !author.trusted || author.via.is_empty() {
        return None;
    }
    Some(
        author
            .via
            .iter()
            .map(|v| clean(&v.name))
            .collect::<Vec<_>>()
            .join(" → "),
    )
}

/// Where `post` and `reply` get their draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Editor,
    File,
    /// `--draft`: print the draft the editor would start from, and post
    /// nothing.
    Draft,
}

fn draft_source(file: Option<&str>, draft: bool, json: bool) -> Res<Source> {
    match (file, draft) {
        (Some(_), true) => usage("give --file or --draft, not both"),
        (None, true) => Ok(Source::Draft),
        (Some(_), false) => Ok(Source::File),
        (None, false) if json => usage("with --json, give --file PATH or --draft"),
        (None, false) => Ok(Source::Editor),
    }
}

fn print_draft(draft: String, json: bool) -> Res {
    if json {
        return print_json(&json::Draft { draft });
    }
    print!("{draft}");
    Ok(())
}

/// Get a draft from `--file` or the editor, then post it. `group` is the
/// GROUP of `kremvax post GROUP`: the editor's template has it already,
/// and a draft from `--file` gets it through [`group_from_argument`].
async fn write_post(
    k: &Kremvax,
    template: &str,
    file: Option<&str>,
    group: Option<&GroupName>,
    reply_to: Option<&kremvax_client::EventId>,
    retry: &str,
    json: bool,
) -> Res {
    let (text, draft_file) = match file {
        Some(path) => (read_input(path)?, None),
        None => {
            let path = draft_path(&k.paths().drafts_dir())?;
            std::fs::write(&path, template)?;
            run_editor(&path)?;
            let text = std::fs::read_to_string(&path)?;
            if text == template {
                std::fs::remove_file(&path)?;
                println!("The draft was not changed, so nothing was posted.");
                return Ok(());
            }
            (text, Some(path))
        }
    };
    let posted = match compose::parse(&text) {
        Ok(mut draft) => {
            if file.is_some() {
                group_from_argument(&mut draft, group)?;
            }
            k.post_draft(&draft, reply_to).await
        }
        Err(e) => Err(e.into()),
    };
    match posted {
        Ok(posted) => {
            let event = &posted.event;
            if let Some(path) = draft_file {
                std::fs::remove_file(path)?;
            }
            if json {
                let thread = k.thread(&event.id).await?;
                return print_json(&json::Posted::new(&posted, &thread, reply_to));
            }
            println!("Posted {} {}.", short_id(&event.id), describe(event));
            if !posted.mentioned.is_empty() {
                let names: Vec<String> = posted.mentioned.iter().map(author_name).collect();
                println!(
                    "Mentioned {}, who can find it once it is sent.",
                    and_list(&names)
                );
            }
            if !posted.unmatched.is_empty() {
                let words: Vec<String> = posted
                    .unmatched
                    .iter()
                    .map(|w| format!("@{}", clean(w)))
                    .collect();
                let (who, it) = match words.len() {
                    1 => ("isn't anyone", "it stays"),
                    _ => ("aren't anyone", "they stay"),
                };
                println!(
                    "{} {who} you trust, so {it} as text. To mention someone you don't trust, \
                     paste their npub.",
                    and_list(&words)
                );
            }
            send_now(k).await
        }
        Err(e) => match draft_file {
            Some(path) => fail(format!(
                "{e}\nYour draft is saved in {}.\nFix it, then run: {retry} {}",
                path.display(),
                path.display()
            )),
            None => Err(e.into()),
        },
    }
}

/// Give a draft read from `--file` the group named on the command line:
/// it fills in a missing or empty `Group:` header, and the two must agree
/// when both are there.
fn group_from_argument(draft: &mut Draft, arg: Option<&GroupName>) -> Res {
    let Some(arg) = arg else {
        return Ok(());
    };
    let header = draft.group.as_deref().unwrap_or("").trim();
    if header.is_empty() {
        draft.group = Some(arg.to_string());
        return Ok(());
    }
    let header = group(header)?;
    if header != *arg {
        return usage(format!(
            "the draft's Group header says {header} but the command line says {arg}; \
             remove one or make them match"
        ));
    }
    Ok(())
}

fn read_input(path: &str) -> Res<String> {
    if path == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text)?;
        Ok(text)
    } else {
        Ok(std::fs::read_to_string(path)?)
    }
}

fn draft_path(dir: &Path) -> Res<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = kremvax_client::Timestamp::now().as_secs();
    Ok(dir.join(format!("draft-{stamp}-{}.txt", std::process::id())))
}

fn run_editor(path: &Path) -> Res {
    let editor = ["VISUAL", "EDITOR"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|e| !e.trim().is_empty()))
        .unwrap_or_else(|| "vi".to_string());
    // Through the shell, so EDITOR may carry arguments ("code --wait").
    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("{editor} \"$1\""))
        .arg("sh")
        .arg(path)
        .status()?;
    if !status.success() {
        return fail(format!(
            "the editor ({editor}) failed; your draft is in {}",
            path.display()
        ));
    }
    Ok(())
}

async fn delete(k: &Kremvax, id: &str, yes: bool, json: bool) -> Res {
    let id = k.resolve(id).await?;
    let view = k.thread(&id).await?;
    let post = view.posts.iter().find(|p| p.id == id);
    if !post.is_some_and(|p| p.mine) {
        return Err(kremvax_client::Error::NotYourPost.into());
    }
    if !yes {
        if json {
            return usage("with --json, add --yes to delete");
        }
        if !std::io::stdin().is_terminal() {
            return usage("add --yes to delete without being asked");
        }
        print!(
            "Ask relays to delete {} in \"{}\"? Copies may survive elsewhere. [y/N] ",
            short_id(&id),
            clean(&view.subject)
        );
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim(), "y" | "Y" | "yes") {
            println!("Nothing was deleted.");
            return Ok(());
        }
    }
    let request = k.delete(&id).await?;
    if json {
        return print_json(&json::Deleted::new(&id, &request));
    }
    println!(
        "Deleted {} here. The request goes to your relays.",
        short_id(&id)
    );
    send_now(k).await
}

/// Like a post (`on`), or take that back.
/// `mark-read`: mark the posts named read, and no others. All of them are
/// found first, so a mistake in one marks none.
async fn mark_read(k: &Kremvax, args: Vec<String>, json: bool) -> Res {
    if let Some(option) = args.iter().find(|a| a.starts_with("--")) {
        return usage(format!("unknown option {option}"));
    }
    if args.is_empty() {
        return usage("missing post id");
    }
    let mut ids: Vec<EventId> = Vec::new();
    for arg in &args {
        let id = k.resolve_post(arg).await?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let marked = k.mark_read(&ids)?;
    if json {
        return print_json(&json::MarkedRead::new(&ids, marked > 0));
    }
    match (ids.len(), marked) {
        (1, 0) => println!("You had already read it."),
        (_, 0) => println!("You had already read them."),
        (all, new) if all == new => println!("Marked {} read.", plural(new, "post")),
        (_, new) => println!(
            "Marked {} read. You had already read the rest.",
            plural(new, "post")
        ),
    }
    Ok(())
}

/// `mentionable`: the people the user can mention by name.
async fn mentionable(k: &Kremvax, json: bool) -> Res {
    let people = k.mentionable().await?;
    if json {
        return print_json(&json::MentionableList::from(people.as_slice()));
    }
    print!("{}", render_mentionable(&people));
    Ok(())
}

fn render_mentionable(people: &[Mentionable]) -> String {
    if people.is_empty() {
        return "Nobody yet. You can mention the people you trust by name, once a sync has \
                fetched their profiles.\n"
            .to_string();
    }
    let mut out = String::from("What to write in a post to mention someone you trust:\n\n");
    let names: Vec<String> = people.iter().map(|p| author_name(&p.author)).collect();
    let width = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
    for (person, name) in people.iter().zip(&names) {
        let pad = width - name.chars().count();
        let _ = writeln!(out, "  {name}{:pad$}  {}", "", clean(&person.write));
    }
    out
}

async fn like(k: &Kremvax, on: bool, id: &str, json: bool) -> Res {
    let id = k.resolve(id).await?;
    let view = k.thread(&id).await?;
    let changed = if on {
        k.like(&id).await?
    } else {
        k.unlike(&id).await?
    };
    if json {
        let after = k.thread(&id).await?;
        return print_json(&json::LikeChange::new(&id, changed, &after));
    }
    let whose = view
        .posts
        .iter()
        .find(|p| p.id == id)
        .map(|p| clean(&p.author.name))
        .unwrap_or_default();
    let what = format!(
        "{} by {whose} in \"{}\"",
        short_id(&id),
        clean(&view.subject)
    );
    match (on, changed) {
        (true, true) => println!("You like {what}. Likes are public."),
        (true, false) => println!("You already like {what}."),
        (false, true) => println!(
            "You no longer like {what}. A request to delete your like goes to your relays."
        ),
        (false, false) => println!("You don't like {what}, so nothing changed."),
    }
    if changed {
        send_now(k).await?;
    }
    Ok(())
}

fn outbox(k: &Kremvax, json: bool) -> Res {
    let entries = k.outbox()?;
    let missed = k.missed()?;
    if json {
        let items = entries.iter().map(json::Queued::from).collect();
        let missed = missed.iter().map(json::Missed::from).collect();
        return print_json(&json::Outbox { items, missed });
    }
    if entries.is_empty() {
        println!("Nothing waiting to be sent.");
    }
    for e in entries {
        print!("{}  {}", short_id(&e.event.id), describe(&e.event));
        match &e.last_error {
            Some(why) => println!(
                "\n          tried {}; last problem: {}",
                plural(e.attempts as usize, "time"),
                clean(why)
            ),
            None => println!(),
        }
    }
    print_missed(&missed);
    Ok(())
}

/// The user's profile as it is now, as JSON.
async fn print_profile(k: &Kremvax) -> Res {
    let me = k.public_key();
    let profile = k.profile(&me).await?;
    print_json(&json::Profile::new(&me, profile.as_ref()))
}

async fn profile(k: &Kremvax, mut args: Vec<String>, json: bool) -> Res {
    if args.first().map(String::as_str) == Some("set") {
        args.remove(0);
        let update = ProfileUpdate {
            name: take_value(&mut args, "--name")?,
            display_name: take_value(&mut args, "--display-name")?,
            about: take_value(&mut args, "--about")?,
            picture: take_value(&mut args, "--picture")?,
        };
        positional(args, [])?;
        if update.name.is_none()
            && update.display_name.is_none()
            && update.about.is_none()
            && update.picture.is_none()
        {
            return usage("give at least one of --name, --display-name, --about, --picture");
        }
        k.set_profile(&update).await?;
        if json {
            return print_profile(k).await;
        }
        println!("Profile updated.");
        return send_now(k).await;
    }
    positional(args, [])?;
    if json {
        return print_profile(k).await;
    }
    println!("Public key:    {}", k.npub());
    let Some(p) = k.profile(&k.public_key()).await? else {
        println!("No profile yet. Set one with: kremvax profile set --name NAME");
        return Ok(());
    };
    let field = |label: &str, value: &Option<String>| {
        if let Some(v) = value {
            println!("{label:15}{}", clean(v));
        }
    };
    field("Name:", &p.name);
    field("Display name:", &p.display_name);
    field("About:", &p.about);
    field("Picture:", &p.picture);
    Ok(())
}

// --- Helpers -----------------------------------------------------------------

/// The mark beside people the user trusts.
const TRUSTED: &str = "✓";

/// The mark beside people the user chose not to trust.
const DISTRUSTED: &str = "✗";

/// The mark beside people who go by the name of someone the user trusts
/// more closely, but aren't them.
const NAMESAKE: &str = "!";

/// A person's name for lists, with their marks: trusted (and through
/// whom), not trusted, or a copy of a trusted person's name.
fn author_name(author: &Author) -> String {
    let mut out = clean(&author.name);
    if author.trusted {
        let _ = write!(out, " {TRUSTED}");
        if let Some(path) = path_names(author) {
            let _ = write!(out, " via {path}");
        }
    } else if author.distrusted {
        let _ = write!(out, " {DISTRUSTED}");
    }
    if author.shares_trusted_name {
        let _ = write!(out, " {NAMESAKE}");
    }
    out
}

/// A post's text as it is shown: each mention is `@` and the person's name
/// with their marks.
fn name_mentions(body: &str, mentions: &[Mention]) -> String {
    kremvax_client::text::name_mentions(body, |pubkey| {
        match mentions.iter().find(|m| m.person.pubkey == *pubkey) {
            Some(m) => format!("@{}", author_name(&m.person)),
            None => format!("@{}", kremvax_client::view::short_npub(pubkey)),
        }
    })
}

/// What the marks among `authors` mean, one line each, for the end of a
/// list.
fn legend<'a>(authors: impl Iterator<Item = &'a Author> + Clone) -> Vec<String> {
    let mut lines = Vec::new();
    if authors.clone().any(|a| a.trusted_directly()) {
        lines.push(format!("{TRUSTED} marks people you trust."));
    }
    if let Some(a) = authors.clone().find(|a| a.trusted && !a.via.is_empty()) {
        let first = clean(&a.via[0].name);
        lines.push(format!(
            "{TRUSTED} via marks people you trust through others: via {first} means you \
             trust {first}, and {first}'s trust list leads to them."
        ));
    }
    if authors.clone().any(|a| a.distrusted) {
        lines.push(format!(
            "{DISTRUSTED} marks people you chose not to trust (`kremvax undistrust PERSON` undoes it)."
        ));
    }
    if authors.clone().any(|a| a.shares_trusted_name) {
        lines.push(format!(
            "{NAMESAKE} has the name of someone you trust, but not their key: perhaps a copy."
        ));
    }
    lines
}

/// What an event is, for messages: `thread in comp.lang.lisp: "Subject"`.
fn describe(event: &Event) -> String {
    format!("({})", clean(&kremvax_client::view::describe_event(event)))
}

/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// `1 new reply`, `2 new replies`.
fn replies_new(n: usize) -> String {
    if n == 1 {
        "1 new reply".to_string()
    } else {
        format!("{n} new replies")
    }
}

/// `1 new mention`, `2 new mentions`.
fn plural_new(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 new {word}")
    } else {
        format!("{n} new {word}s")
    }
}

/// The parts that are there, joined with `and`.
fn sentence_start(parts: &[Option<String>]) -> String {
    let parts: Vec<String> = parts.iter().flatten().cloned().collect();
    and_list(&parts)
}

/// `1 more person`, `2 more people`.
fn people(n: usize) -> String {
    if n == 1 {
        "1 more person".to_string()
    } else {
        format!("{n} more people")
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// Remove control characters, so text from other people cannot move the
/// cursor, change colors, or reorder what the terminal shows.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|&c| c == '\t' || !text::is_control(c))
        .collect()
}

#[cfg(test)]
mod tests {
    use kremvax_client::{RelayUrl, Waiting};

    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn sending_says_where_it_went_and_why_not_everywhere() {
        let id = |n: u8| EventId::from_byte_array([n; 32]);
        let relay = |name: &str, accepted: usize| RelayReport {
            accepted,
            ..a_relay(name)
        };
        let down = || RelayReport {
            connected: false,
            problems: vec!["could not connect: refused".into()],
            ..a_relay("down")
        };
        let said = |sent: u8, unsent: &[&str], relays: Vec<RelayReport>| {
            let missed = [Missed {
                relay: a_relay("picky").url,
                items: 1,
                last_error: Some("blocked: no".into()),
            }];
            let report = SyncReport {
                sent: (1..=sent).map(id).collect(),
                unsent: unsent.iter().map(|why| (id(9), why.to_string())).collect(),
                relays,
                ..SyncReport::default()
            };
            describe_sending(&report, &missed)
        };
        let good = |n| relay("good", n);
        assert_eq!(said(1, &[], vec![good(1)]), "Sent to your relay.\n");
        assert_eq!(
            said(3, &[], vec![good(3), relay("other", 3)]),
            "Sent to your 2 relays, with 2 items that waited.\n"
        );
        assert_eq!(
            said(1, &[], vec![good(1), down(), relay("picky", 0)]),
            "Sent to 1 of your 3 relays. Later syncs offer it to the rest:\n  \
             wss://down.example: could not connect: refused\n  \
             wss://picky.example: blocked: no\n"
        );
        let waits = "Not sent yet. It goes out at the next `kremvax sync`:\n";
        assert_eq!(
            said(0, &["no relay is connected"], vec![down()]),
            format!("{waits}  wss://down.example: could not connect: refused\n")
        );
        let why = "wss://picky.example: blocked: no";
        assert_eq!(
            said(0, &[why], vec![relay("picky", 0)]),
            format!("{waits}  09090909 not taken: {why}\n")
        );
        // Something older that no relay wants doesn't hide that this went.
        assert_eq!(
            said(1, &[why], vec![good(1)]),
            format!("Sent to your relay.\n  09090909 not taken: {why}\n")
        );
        assert_eq!(
            said(0, &[], vec![good(0)]),
            "Another Kremvax has sent it already.\n"
        );
    }

    /// A relay that was reached and had nothing.
    fn a_relay(name: &str) -> RelayReport {
        RelayReport {
            url: RelayUrl::parse(&format!("wss://{name}.example")).unwrap(),
            connected: true,
            accepted: 0,
            received: 0,
            new: 0,
            duplicates: 0,
            invalid: 0,
            problems: vec![],
            cut_short: false,
            interrupted: 0,
            incomplete: 0,
            capped: false,
            whole: 0,
            only_whole: 0,
            waiting: None,
            traffic: Default::default(),
        }
    }

    #[test]
    fn a_sync_says_what_each_relay_was_asked_about() {
        let relay = RelayReport {
            received: 53,
            new: 1,
            duplicates: 52,
            ..a_relay("relay")
        };
        let first = "wss://relay.example: 1 new, 52 already here";
        let said = |r: &RelayReport, groups| -> Vec<String> {
            let text = describe_relay(r, groups);
            text.lines().map(str::to_string).collect()
        };
        assert_eq!(said(&relay, Some(8)), [format!("{first}, 0.0 s")]);
        // A scan says less.
        assert_eq!(said(&relay, None), [first]);

        let whole = RelayReport {
            whole: 8,
            only_whole: 1,
            ..relay.clone()
        };
        assert_eq!(
            said(&whole, Some(8)),
            [
                format!("{first}, 0.0 s, whole sync"),
                "  1 item came only with the whole sync".to_string(),
            ]
        );
        let waiting = Some(Waiting {
            groups: 6,
            you: true,
            people: false,
            until: None,
        });
        let strict = RelayReport {
            whole: 2,
            only_whole: 3,
            waiting,
            problems: vec!["asked Kremvax to slow down".into()],
            ..relay
        };
        assert_eq!(
            said(&strict, Some(8)),
            [
                &format!("{first}, 0.0 s, 2 of 8 groups in full"),
                "  asked Kremvax to slow down",
                "  3 items came only by asking in full",
                "  not asked about in full yet: 6 groups, replies to you. The next `kremvax \
                 sync` goes on with that",
            ]
        );
    }

    #[test]
    fn options_and_positionals() {
        let mut args = strings(&["--relay", "a", "x", "--relay=b", "--yes"]);
        assert_eq!(take_values(&mut args, "--relay").ok().unwrap(), ["a", "b"]);
        assert!(take_flag(&mut args, "--yes"));
        let [x] = positional(args, ["thing"]).ok().unwrap();
        assert_eq!(x, "x");

        assert!(matches!(
            positional(strings(&[]), ["group name"]),
            Err(Failure::Usage(m)) if m == "missing group name"
        ));
        assert!(matches!(
            positional(strings(&["a", "b"]), ["x"]),
            Err(Failure::Usage(_))
        ));
        assert!(matches!(
            positional(strings(&["--bogus"]), []),
            Err(Failure::Usage(_))
        ));
        assert!(matches!(
            take_values(&mut strings(&["--file"]), "--file"),
            Err(Failure::Usage(_))
        ));
    }

    #[test]
    fn post_group_argument_meets_the_drafts_group_header() {
        let lisp = GroupName::parse("comp.lang.lisp").unwrap();
        let merged = |text: &str, arg: Option<&GroupName>| {
            let mut draft = compose::parse(text).unwrap();
            group_from_argument(&mut draft, arg).map(|()| draft.group)
        };
        let subject_only = "Subject: Hi\n\nBody\n";

        // Header only: the draft keeps it.
        assert!(matches!(
            merged("Group: comp.lang.rust\nSubject: Hi\n\nBody\n", None),
            Ok(Some(g)) if g == "comp.lang.rust"
        ));
        // Neither: left for post_draft to refuse.
        assert!(matches!(merged(subject_only, None), Ok(None)));

        // Argument only, with no header or an empty one: the argument fills it.
        for text in [subject_only, "Group:\nSubject: Hi\n\nBody\n"] {
            assert!(matches!(
                merged(text, Some(&lisp)),
                Ok(Some(g)) if g == "comp.lang.lisp"
            ));
        }

        // Both, naming the same group (names are compared normalized).
        for header in ["comp.lang.lisp", "Comp.Lang.Lisp"] {
            let text = format!("Group: {header}\nSubject: Hi\n\nBody\n");
            assert!(matches!(
                merged(&text, Some(&lisp)),
                Ok(Some(g)) if g == header
            ));
        }

        // Both, naming different groups: a usage error that names both.
        assert!(matches!(
            merged("Group: comp.lang.rust\nSubject: Hi\n\nBody\n", Some(&lisp)),
            Err(Failure::Usage(m)) if m.contains("comp.lang.rust") && m.contains("comp.lang.lisp")
        ));
        // A header that is not a group name is refused as before.
        assert!(matches!(
            merged("Group: comp..lisp\nSubject: Hi\n\nBody\n", Some(&lisp)),
            Err(Failure::Error(_))
        ));
    }

    #[test]
    fn browse_shows_the_tree_with_branch_totals() {
        use kremvax_client::nostr_sdk::prelude::{Keys, PublicKey, Timestamp};
        let name = |s: &str| GroupName::parse(s).unwrap();
        let (alice, bob) = (Keys::generate().public_key(), Keys::generate().public_key());
        let posts = |n: usize, who: &[PublicKey]| Activity {
            threads: 1,
            recent_threads: 1,
            posts: n,
            recent_posts: n,
            authors: who.iter().copied().collect(),
            last_post_at: Some(Timestamp::from(1_765_000_000)),
            indexed: true,
        };
        let list = BrowseList {
            recent_days: 30,
            groups: kremvax_client::kremvax_core::hierarchy([
                (name("comp.lang.lisp"), posts(3, &[alice])),
                (name("comp.lang.rust"), posts(2, &[alice, bob])),
                (name("rec.music.bach"), posts(1, &[bob])),
            ]),
            subscribed: [name("comp.lang.rust")].into(),
            mode: ReadingMode::Everyone,
            unknown: Default::default(),
        };
        let out = render_browse(&list);
        let table: Vec<&str> = out.lines().skip(3).take(5).collect();
        assert_eq!(
            table,
            [
                "  GROUP                 THREADS  POSTS  PEOPLE  LATEST",
                "  comp.lang (2 groups)    2 / 2  5 / 5       2  2025-12-06",
                "    comp.lang.lisp        1 / 1  3 / 3       1  2025-12-06",
                "*   comp.lang.rust        1 / 1  2 / 2       2  2025-12-06",
                "  rec.music.bach          1 / 1  1 / 1       1  2025-12-06",
            ]
        );

        // Posts a reading mode hides get a column, and a branch counts
        // those under it.
        let list = BrowseList {
            mode: ReadingMode::Collapse,
            unknown: [(name("comp.lang.lisp"), 2)].into(),
            ..list
        };
        let out = render_browse(&list);
        let table: Vec<&str> = out.lines().skip(5).take(3).collect();
        assert_eq!(
            table,
            [
                "  GROUP                 THREADS  POSTS  HIDDEN  PEOPLE  LATEST",
                "  comp.lang (2 groups)    2 / 2  5 / 5       2       2  2025-12-06",
                "    comp.lang.lisp        1 / 1  3 / 3       2       1  2025-12-06",
            ]
        );
        assert!(out.contains("your reading mode (collapse) hides"));
    }

    #[test]
    fn muted_posts_are_one_line_unless_all() {
        use kremvax_client::PostView;
        use kremvax_client::nostr_sdk::prelude::{EventId, Keys, Timestamp};
        let post = |n: u8, name: &str, depth: usize, muted: bool, body: &str| PostView {
            id: EventId::from_byte_array([n; 32]),
            author: Author {
                name: name.to_string(),
                trusted: name == "alice",
                ..Author::new(Keys::generate().public_key(), None)
            },
            created_at: Timestamp::from(1_765_000_000),
            parent: None,
            depth,
            prefix: if depth == 0 { "" } else { "└─ " }.to_string(),
            continuation: if depth == 0 { "" } else { "   " }.to_string(),
            changed_subject: None,
            body: Some(body.to_string()),
            missing_parent: false,
            unread: false,
            mine: false,
            pending: false,
            muted,
            hidden: false,
            links: vec![],
            mentions: Vec::new(),
            likes: Likes::default(),
        };
        let mut view = ThreadView {
            id: EventId::from_byte_array([1; 32]),
            group: GroupName::parse("comp.lang.lisp").unwrap(),
            subject: "Macros".into(),
            posts: vec![
                post(1, "alice", 0, false, "Macros?"),
                post(2, "spammer", 1, true, "Cheap watches"),
            ],
            muted: None,
            mode: ReadingMode::Everyone,
        };
        let out = render_thread(&view, false);
        assert!(out.contains("comp.lang.lisp, 2 posts, 0 new, 1 from people you muted\n"));
        assert!(out.contains("\nalice ✓  2025-12-06 05:46 UTC  01010101\n"));
        assert!(out.ends_with("✓ marks people you trust.\n"));
        assert!(out.contains("└─ spammer  2025-12-06 05:46 UTC  02020202  (muted)\n"));
        assert!(
            out.contains("   (from someone you muted; `kremvax show 01010101 --all` shows it)\n")
        );
        assert!(!out.contains("Cheap watches"));
        assert!(render_thread(&view, true).contains("   Cheap watches\n"));

        view.muted = Some(Muted::Thread);
        assert!(
            render_thread(&view, false).contains(
                "You muted this thread. Unmute it with `kremvax unmute thread 01010101`."
            )
        );

        // A copy of alice, with her name but not her key.
        let mut copy = post(3, "alice", 1, false, "It's me, alice.");
        copy.author.trusted = false;
        copy.author.shares_trusted_name = true;
        view.posts.push(copy);
        let out = render_thread(&view, false);
        assert!(out.contains("└─ alice !  2025-12-06 05:46 UTC  03030303\n"));
        assert!(out.ends_with(
            "✓ marks people you trust.\n\
             ! has the name of someone you trust, but not their key: perhaps a copy.\n"
        ));
    }

    #[test]
    fn mentions_show_by_name_with_marks() {
        use kremvax_client::nostr_sdk::prelude::{EventId, Keys, Timestamp};
        use kremvax_client::{Mention, PostView};
        let person = |name: &str, trusted: bool, copy: bool| Author {
            name: name.to_string(),
            trusted,
            shares_trusted_name: copy,
            ..Author::new(Keys::generate().public_key(), None)
        };
        let (bob, fake) = (person("bob", true, false), person("bob", false, true));
        let link = |a: &Author| format!("nostr:{}", a.pubkey.to_bech32().unwrap());
        let body = format!(
            "Ask {} or {}?\n`{}` is code.",
            link(&bob),
            link(&fake),
            link(&bob)
        );
        let mentions = kremvax_client::text::mentions(&body)
            .into_iter()
            .zip([bob.clone(), fake.clone()])
            .map(|((range, _), person)| Mention { range, person })
            .collect();
        let view = ThreadView {
            id: EventId::from_byte_array([1; 32]),
            group: GroupName::parse("comp.lang.lisp").unwrap(),
            subject: "Macros".into(),
            posts: vec![PostView {
                id: EventId::from_byte_array([1; 32]),
                author: person("carol", false, false),
                created_at: Timestamp::from(1_765_000_000),
                parent: None,
                depth: 0,
                prefix: String::new(),
                continuation: String::new(),
                changed_subject: None,
                body: Some(body),
                missing_parent: false,
                unread: false,
                mine: false,
                pending: false,
                muted: false,
                hidden: false,
                links: vec![],
                mentions,
                likes: Likes::default(),
            }],
            muted: None,
            mode: ReadingMode::Everyone,
        };
        let out = render_thread(&view, false);
        assert!(out.contains("\nAsk @bob ✓ or @bob !?\n"), "{out}");
        assert!(
            out.contains(&format!("\n`{}` is code.\n", link(&bob))),
            "{out}"
        );
        // The marks are explained though only mentions carry them.
        assert!(out.ends_with(
            "✓ marks people you trust.\n\
             ! has the name of someone you trust, but not their key: perhaps a copy.\n"
        ));
    }

    #[test]
    fn likes_name_a_few_people_and_what_doesnt_count() {
        let person = |name: &str, trusted: bool| Author {
            name: name.to_string(),
            trusted,
            ..Author::new(
                kremvax_client::nostr_sdk::prelude::Keys::generate().public_key(),
                None,
            )
        };
        let alice = person("alice", true);
        let line = |likes: &Likes| likes_line(likes).unwrap();
        assert_eq!(likes_line(&Likes::default()), None);
        let mut likes = Likes {
            count: 1,
            people: vec![alice.clone()],
            ..Likes::default()
        };
        assert_eq!(line(&likes), "♥ 1: alice ✓");
        likes = Likes {
            count: 12,
            mine: true,
            people: ["me", "alice", "bob", "carol"]
                .iter()
                .map(|n| person(n, *n == "alice"))
                .collect(),
            ..Likes::default()
        };
        assert_eq!(line(&likes), "♥ 12: you, alice ✓, bob and 9 more");
        likes.unknown = 950;
        likes.muted = 1;
        assert_eq!(
            line(&likes),
            "♥ 12: you, alice ✓, bob and 9 more (not counting 950 from people you don't \
             know and 1 from someone you muted)"
        );
        likes = Likes {
            unknown: 1,
            ..Likes::default()
        };
        assert_eq!(
            line(&likes),
            "♥ 0 (not counting 1 from someone you don't know)"
        );
        // Keys without a name are only counted.
        let key = Author::new(alice.pubkey, None);
        likes = Likes {
            count: 1_755,
            people: vec![key; 10],
            ..Likes::default()
        };
        assert_eq!(line(&likes), "♥ 1755");
    }

    #[tokio::test]
    async fn likes_of_you_name_the_posts_and_what_isnt_counted() {
        use kremvax_client::{EventId, LikedPost, Timestamp};
        // A list of the library's own, to fill in.
        let dir = tempfile::tempdir().unwrap();
        let k = Kremvax::init(Paths::in_dir(dir.path()), &[]).await.unwrap();
        let mut found = k.likes_of_you().await.unwrap();
        assert!(render_likes_of_you(&found).starts_with("No likes of your posts yet."));

        let id = |n: u8| EventId::from_byte_array([n; 32]);
        let bob = Author {
            name: "bob".into(),
            ..Author::new(k.public_key(), None)
        };
        let post = |n: u8, new: usize| LikedPost {
            id: id(n),
            thread: id(1),
            group: GroupName::parse("test.kremvax").unwrap(),
            subject: "Terminals".into(),
            excerpt: format!("A VT220,\u{1b}[31m {}", "amber ".repeat(20)),
            created_at: Timestamp::from(1_766_000_000),
            liked_at: Timestamp::from(1_766_400_000),
            new,
            new_people: vec![],
            likes: Likes {
                count: 1,
                people: vec![bob.clone()],
                ..Likes::default()
            },
        };
        found.posts = vec![post(2, 1), post(1, 0)];
        found.unknown = 950;
        found.muted = 1;
        let out = render_likes_of_you(&found);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "People like 2 posts of yours, 1 with new likes.");
        assert_eq!(lines[2], "  ID        LATEST      GROUP         POST");
        let start = "* 02020202  2025-12-22  test.kremvax  A VT220,[31m amber";
        assert!(lines[3].starts_with(start), "{out}");
        assert!(lines[3].ends_with('…'));
        assert_eq!(lines[4], "            ♥ 1: bob");
        assert_eq!(lines[5], "  01010101  2025-12-22  test.kremvax  Terminals");
        assert!(out.ends_with(
            "Not counted: 950 likes from people you don't know, which your reading mode \
             (everyone) hides, and 1 like from people you muted or in threads you muted.\n"
        ));
    }

    #[test]
    fn posts_from_people_you_dont_know_fold_or_go() {
        use kremvax_client::PostView;
        use kremvax_client::nostr_sdk::prelude::{EventId, Keys, Timestamp};
        let post = |n: u8, name: &str, depth: usize, prefix: &str, hidden: bool| PostView {
            id: EventId::from_byte_array([n; 32]),
            author: Author {
                name: name.to_string(),
                ..Author::new(Keys::generate().public_key(), None)
            },
            created_at: Timestamp::from(1_765_000_000),
            parent: None,
            depth,
            prefix: prefix.to_string(),
            continuation: String::new(),
            changed_subject: None,
            body: Some(format!("By {name}.")),
            missing_parent: false,
            unread: !hidden,
            mine: false,
            pending: false,
            muted: false,
            hidden,
            links: vec![],
            mentions: Vec::new(),
            likes: Likes::default(),
        };
        let mut view = ThreadView {
            id: EventId::from_byte_array([1; 32]),
            group: GroupName::parse("test.kremvax").unwrap(),
            subject: "New here".into(),
            posts: vec![
                post(1, "nova", 0, "", false),
                post(2, "s1", 1, "├─ ", true),
                post(3, "s2", 1, "├─ ", true),
                post(4, "frankie", 1, "├─ ", false),
                post(5, "s3", 1, "└─ ", true),
            ],
            muted: None,
            mode: ReadingMode::Collapse,
        };
        let out = render_thread(&view, false);
        assert!(out.contains("test.kremvax, 5 posts, 2 new, 3 from people you don't know\n"));
        assert!(out.contains("\n├─ (2 posts from people you don't know)\n"));
        assert!(out.contains("\n├─ frankie  "));
        assert!(out.contains("\n└─ (1 post from someone you don't know)\n"));
        assert!(!out.contains("By s1."));

        view.mode = ReadingMode::Trusted;
        let out = render_thread(&view, false);
        assert!(out.contains("leaves out the 3 posts from people you don't know"));
        assert!(!out.contains("people you don't know)"));
        assert!(out.contains("\n└─ frankie  "));
    }

    #[test]
    fn trust_through_others_and_distrust_are_marked() {
        use kremvax_client::Voucher;
        use kremvax_client::nostr_sdk::prelude::Keys;
        let person = |name: &str| Author {
            name: name.to_string(),
            ..Author::new(Keys::generate().public_key(), None)
        };
        let voucher = |name: &str| Voucher {
            pubkey: Keys::generate().public_key(),
            name: name.to_string(),
        };
        let alice = Author {
            trusted: true,
            ..person("alice")
        };
        let carol = Author {
            trusted: true,
            via: vec![voucher("alice"), voucher("bob\u{1b}[31m")],
            ..person("carol")
        };
        let rex = Author {
            distrusted: true,
            ..person("rex")
        };
        let copy = Author {
            trusted: true,
            via: vec![voucher("bob")],
            shares_trusted_name: true,
            ..person("alice")
        };
        assert_eq!(author_name(&alice), "alice ✓");
        assert_eq!(author_name(&carol), "carol ✓ via alice → bob[31m");
        assert_eq!(author_name(&rex), "rex ✗");
        assert_eq!(author_name(&copy), "alice ✓ via bob !");
        assert_eq!(
            legend([&carol, &rex].into_iter()),
            [
                "✓ via marks people you trust through others: via alice means you trust \
                 alice, and alice's trust list leads to them.",
                "✗ marks people you chose not to trust (`kremvax undistrust PERSON` undoes it).",
            ]
        );
        assert_eq!(
            name_list(&["a".into(), "b".into(), "c".into()]),
            "a, b and c"
        );
        let many: Vec<String> = (0..7).map(|i| i.to_string()).collect();
        assert_eq!(name_list(&many), "0, 1, 2, 3, 4 and 2 more");
    }

    #[test]
    fn clean_strips_terminal_controls() {
        assert_eq!(clean("hi\u{1b}[31mred\u{7}\tok\u{202e}x"), "hi[31mred\tokx");
    }
}
