//! `kremvax`: the command-line tool.
//!
//! A thin layer over `kremvax-client`: it parses arguments, runs the
//! editor, and prints. All behavior lives in the library.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use kremvax_client::nostr_sdk::prelude::ToBech32;
use kremvax_client::view::{short_id, utc_date, utc_datetime};
use kremvax_client::{
    Activity, Author, BrowseList, Draft, Event, GroupName, GroupNode, Kremvax, Mute, Muted,
    MutedEntry, Paths, ProfileUpdate, RelayReport, ScanReport, ThreadView, compose, config, trust,
};

const USAGE: &str = "\
Usage: kremvax [--home DIR] COMMAND [ARGUMENTS]

Getting started:
  init [--relay URL]...       Create your identity and config. Without
                              --relay, it uses public relays (nos.lol,
                              relay.primal.net)
  whoami                      Show your public key (npub)
  relays                      List your relays
  relay add URL               Add a relay
  relay remove URL            Remove a relay

Groups:
  browse [PREFIX] [--scan] [--days N] [--other]
                              List the groups seen so far, or those under
                              PREFIX: threads and posts in the last 30 days
                              and in all, people, and the latest post.
                              --scan first looks for groups on your relays
                              (it only reads). --days N counts the last N
                              days instead of 30. --other also lists the
                              groups of other Nostr clients
  subscribe GROUP             Follow a group, such as comp.lang.lisp
  unsubscribe GROUP           Stop following a group
  groups                      List the groups you follow

Reading (works offline):
  sync                        Send your queued posts, then fetch new ones
  threads GROUP [--all]       List the threads in a group. --all also lists
                              the threads you muted. ✓ marks people you trust
  show POST [--all]           Show a thread and mark it read. --all also
                              shows the posts of people you muted

Writing (posts are sent at the next sync):
  post [GROUP] [--file PATH]  Start a new thread
  reply POST [--file PATH]    Reply to a post
  delete POST [--yes]         Ask relays to delete one of your posts
  outbox                      List posts waiting to be sent
  profile                     Show your profile
  profile set [--name NAME] [--display-name NAME] [--about TEXT] [--picture URL]

Muting (kept on this machine; nothing is published or deleted):
  mute author PERSON          Hide everything PERSON writes
  mute thread POST            Hide a thread from thread lists
  unmute author PERSON        Show PERSON's posts again
  unmute thread POST          Show the thread again
  muted                       List what you muted

Trust (your trust list is public: it is published at the next sync):
  trust PERSON                Mark PERSON as someone you trust (✓)
  untrust PERSON              Stop trusting PERSON
  trusted                     List the people you trust

POST is an id from `threads` or `show`: the first 8 or more hex digits,
a full hex id, or a note1/nevent1 id. PERSON is an npub1 key, a POST,
which names its author, or a name from someone's profile. Anyone can
copy a name: when you trust someone, check their npub.

`post` and `reply` open your editor ($VISUAL, $EDITOR, or vi) on a draft:
header lines (Group:, Subject:), a blank line, then the body. With
--file, the draft is read from PATH instead (- for standard input), and
the GROUP of `post` stands in for a missing Group: header.

Files live in ~/.config/kremvax and ~/.local/share/kremvax. With --home
DIR or KREMVAX_HOME=DIR, everything is kept under DIR instead.
";

/// A failure, and whether it was the command line's fault.
enum Failure {
    Usage(String),
    Error(Box<dyn std::error::Error>),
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

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(msg)) => {
            eprintln!("kremvax: {msg}\nRun `kremvax help` for usage.");
            ExitCode::from(2)
        }
        Err(Failure::Error(e)) => {
            eprintln!("kremvax: {e}");
            ExitCode::FAILURE
        }
    }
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

fn paths(home: Option<String>) -> Res<Paths> {
    match Paths::resolve(home.as_deref().map(std::path::Path::new)) {
        Some(p) => Ok(p),
        None => fail("cannot find your home directory; use --home DIR"),
    }
}

// --- Commands ----------------------------------------------------------------

async fn run(mut args: Vec<String>) -> Res {
    let home = take_value(&mut args, "--home")?;
    if args.is_empty()
        || matches!(args[0].as_str(), "help" | "-h" | "--help")
        || take_flag(&mut args, "--help")
    {
        print!("{USAGE}");
        return Ok(());
    }
    let command = args.remove(0);
    let paths = paths(home)?;

    if command == "init" {
        let relays = take_values(&mut args, "--relay")?
            .iter()
            .map(|r| config::parse_relay_url(r))
            .collect::<Result<Vec<_>, _>>()?;
        positional(args, [])?;
        return init(paths, &relays).await;
    }

    let k = Kremvax::open(paths).await?;
    match command.as_str() {
        "whoami" => {
            positional(args, [])?;
            println!("{}", k.npub());
        }
        "relays" => {
            positional(args, [])?;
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
            match action.as_str() {
                "add" if k.add_relay(&url)? => println!("Added {url}."),
                "add" => println!("{url} is already in your list."),
                "remove" if k.remove_relay(&url)? => println!("Removed {url}."),
                "remove" => println!("{url} is not in your list."),
                other => {
                    return usage(format!("unknown relay action {other:?}; use add or remove"));
                }
            }
        }
        "subscribe" => {
            let [name] = positional(args, ["group name"])?;
            let g = group(&name)?;
            if k.subscribe(&g)? {
                println!("Subscribed to {g}. Run `kremvax sync` to fetch its threads.");
            } else {
                println!("You are already subscribed to {g}.");
            }
        }
        "unsubscribe" => {
            let [name] = positional(args, ["group name"])?;
            let g = group(&name)?;
            if k.unsubscribe(&g)? {
                println!("Unsubscribed from {g}. Its posts stay in your local store.");
            } else {
                println!("You are not subscribed to {g}.");
            }
        }
        "groups" => {
            positional(args, [])?;
            groups(&k).await?;
        }
        "browse" => {
            let scan = take_flag(&mut args, "--scan");
            let other = take_flag(&mut args, "--other");
            let days = match take_value(&mut args, "--days")? {
                None => 30,
                Some(d) => match d.parse::<u64>() {
                    Ok(n) if n > 0 => n,
                    _ => return usage(format!("--days needs a number of days, not {d:?}")),
                },
            };
            let prefix = match args.len() {
                0 => None,
                _ => {
                    let [name] = positional(args, ["group name"])?;
                    Some(group(&name)?)
                }
            };
            browse(&k, prefix.as_ref(), scan, days, other).await?;
        }
        "sync" => {
            positional(args, [])?;
            sync(&k).await?;
        }
        "threads" => {
            let all = take_flag(&mut args, "--all");
            let [name] = positional(args, ["group name"])?;
            threads(&k, &group(&name)?, all).await?;
        }
        "show" => {
            let all = take_flag(&mut args, "--all");
            let [id] = positional(args, ["post id"])?;
            let id = k.resolve(&id).await?;
            let view = k.thread(&id).await?;
            print!("{}", render_thread(&view, all));
            // Posts of muted people are marked read only when shown.
            let ids: Vec<_> = view
                .posts
                .iter()
                .filter(|p| all || !p.muted)
                .map(|p| p.id)
                .collect();
            k.mark_read(&ids)?;
        }
        "mute" | "unmute" => {
            let [what, target] = positional(args, ["author or thread", "who or which post"])?;
            mute(&k, command == "mute", &what, &target).await?;
        }
        "muted" => {
            positional(args, [])?;
            muted(&k).await?;
        }
        "trust" | "untrust" => {
            let [target] = positional(args, ["who (a name, a post or an npub)"])?;
            trust_person(&k, command == "trust", &target).await?;
        }
        "trusted" => {
            positional(args, [])?;
            trusted(&k).await?;
        }
        "post" => {
            let file = take_value(&mut args, "--file")?;
            let group = match args.len() {
                0 => None,
                _ => {
                    let [name] = positional(args, ["group name"])?;
                    Some(group(&name)?)
                }
            };
            let template = k.thread_draft(group.as_ref());
            let retry = "kremvax post --file";
            write_post(&k, &template, file.as_deref(), group.as_ref(), None, retry).await?;
        }
        "reply" => {
            let file = take_value(&mut args, "--file")?;
            let [id] = positional(args, ["post id"])?;
            let parent = k.resolve(&id).await?;
            let template = k.reply_draft(&parent).await?;
            let retry = format!("kremvax reply {} --file", short_id(&parent));
            write_post(&k, &template, file.as_deref(), None, Some(&parent), &retry).await?;
        }
        "delete" => {
            let yes = take_flag(&mut args, "--yes");
            let [id] = positional(args, ["post id"])?;
            delete(&k, &id, yes).await?;
        }
        "outbox" => {
            positional(args, [])?;
            outbox(&k)?;
        }
        "profile" => profile(&k, args).await?,
        other => return usage(format!("unknown command {other:?}")),
    }
    Ok(())
}

async fn init(paths: Paths, relays: &[kremvax_client::RelayUrl]) -> Res {
    let k = Kremvax::init(paths, relays).await?;
    let p = k.paths();
    println!("Created a new identity.");
    println!();
    println!("  Public key:  {}", k.npub());
    println!(
        "  Secret key:  {} (only you can read it; keep a backup)",
        p.secret_key_file().display()
    );
    println!("  Config:      {}", p.config_file.display());
    let list: Vec<String> = k.relays().iter().map(|r| r.to_string()).collect();
    println!("  Relays:      {}", list.join(", "));
    println!();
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
    Ok(())
}

async fn groups(k: &Kremvax) -> Res {
    let groups = k.groups().await?;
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
    for g in groups {
        println!(
            "{:width$}  {}, {}, {} new",
            g.group.as_str(),
            plural(g.threads, "thread"),
            plural(g.posts, "post"),
            g.unread
        );
    }
    Ok(())
}

async fn sync(k: &Kremvax) -> Res {
    let report = k.sync().await?;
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
    print_relays(&report.relays);
    if k.subscriptions()?.is_empty() {
        println!("You are not subscribed to any groups, so nothing was fetched.");
    }
    if report.relays.iter().all(|r| !r.connected) {
        return fail("no relay could be reached");
    }
    Ok(())
}

/// What each relay did in a sync or a scan.
fn print_relays(relays: &[RelayReport]) {
    for r in relays {
        if r.connected {
            println!("{}: {} new, {} already here", r.url, r.new, r.duplicates);
        } else {
            println!("{}: not reached", r.url);
        }
        for problem in &r.problems {
            println!("  {}", clean(problem));
        }
        if r.capped {
            println!("  stopped at its limit; older posts were left out");
        }
        if r.invalid > 0 {
            println!(
                "  dropped {} (bad signature, future date, or not what was asked for)",
                plural(r.invalid, "event")
            );
        }
    }
}

async fn browse(
    k: &Kremvax,
    prefix: Option<&GroupName>,
    scan: bool,
    days: u64,
    other: bool,
) -> Res {
    let mut unreached = false;
    if scan {
        let report = k.scan(prefix).await?;
        print_scan(&report);
        unreached = report.relays.iter().all(|r| !r.connected);
        println!();
    }
    let list = k.browse(prefix, days).await?;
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
        print!("{}", render_browse(&list, prefix.is_some() || other));
        let shown = |tree: &[GroupNode]| {
            tree.iter()
                .flat_map(|n| n.walk())
                .any(|n| list.subscribed.contains(&n.group))
        };
        if shown(&list.groups) || (prefix.is_some() || other) && shown(&list.other_clients) {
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
        print!("Scanned every group rooted at a hashtag (the last 30 days)");
        match names.as_slice() {
            [] => println!("."),
            _ => println!(", then everything under {}.", names.join(", ")),
        }
    } else {
        println!("Scanned everything under {}.", names.join(", "));
    }
    print_relays(&report.relays);
}

/// One line of the Browse table: a group, or a branch with everything
/// under it.
struct BrowseRow<'a> {
    label: String,
    activity: &'a Activity,
    subscribed: bool,
}

/// The lines for `tree`, indented by depth. A branch counts everything
/// under it, and says how many groups that is.
fn browse_rows<'a>(
    tree: &'a [GroupNode],
    depth: usize,
    subscribed: &BTreeSet<GroupName>,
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
            subscribed: subscribed.contains(&node.group),
        });
        browse_rows(&node.children, depth + 1, subscribed, out);
    }
}

/// How many groups are in `tree`.
fn count_groups(tree: &[GroupNode]) -> usize {
    tree.iter().map(|n| n.groups).sum()
}

/// The groups as a tree, then the other clients' groups, listed when
/// `other` is true and counted otherwise.
fn render_browse(list: &BrowseList, other: bool) -> String {
    let mut out = String::new();
    let mut groups = Vec::new();
    browse_rows(&list.groups, 0, &list.subscribed, &mut groups);
    let mut others = Vec::new();
    if other {
        browse_rows(&list.other_clients, 0, &list.subscribed, &mut others);
    }
    let shown = || groups.iter().chain(&others);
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
    let header = || {
        format!(
            "  {:width$}  {:>threads_w$}  {:>posts_w$}  PEOPLE  LATEST\n",
            "GROUP", "THREADS", "POSTS"
        )
    };
    let row = |r: &BrowseRow| {
        let a = r.activity;
        let latest = a.last_post_at.map(utc_date).unwrap_or_else(|| "-".into());
        format!(
            "{} {:width$}  {:>threads_w$}  {:>posts_w$}  {:>6}  {latest}\n",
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
    let _ = writeln!(out);
    if !groups.is_empty() {
        out.push_str(&header());
        groups.iter().for_each(|r| out.push_str(&row(r)));
        let _ = writeln!(out);
    }
    let n = count_groups(&list.other_clients);
    if n > 0 && other {
        let _ = writeln!(
            out,
            "Other clients: {} with posts only from other Nostr clients.",
            plural(n, "group")
        );
        let _ = writeln!(out);
        out.push_str(&header());
        others.iter().for_each(|r| out.push_str(&row(r)));
        let _ = writeln!(out);
    } else if n > 0 {
        let _ = writeln!(
            out,
            "Other clients: {} with posts only from other Nostr clients. List them with --other.",
            plural(n, "group")
        );
        let _ = writeln!(out);
    }
    out
}

async fn threads(k: &Kremvax, group: &GroupName, all: bool) -> Res {
    let mut threads = k.threads(group).await?;
    let muted = threads.iter().filter(|t| t.muted.is_some()).count();
    let hidden: usize = threads
        .iter()
        .filter(|t| t.muted.is_none())
        .map(|t| t.hidden)
        .sum();
    if !all {
        threads.retain(|t| t.muted.is_none());
    }
    if threads.is_empty() && muted > 0 {
        println!(
            "{group}: {} you muted, and nothing else. List them with --all.",
            plural(muted, "thread")
        );
        return Ok(());
    }
    if threads.is_empty() {
        if k.subscriptions()?.contains(group) {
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
    println!(
        "  {:8}  {:10}  {:width$}  {:>7}  SUBJECT",
        "ID", "LATEST", "AUTHOR", "REPLIES"
    );
    for (t, name) in threads.iter().zip(&names) {
        let mark = match (t.muted, t.unread) {
            (Some(_), _) => 'm',
            (None, 0) => ' ',
            (None, _) => '*',
        };
        let pad = width - name.chars().count();
        println!(
            "{mark} {}  {}  {name}{:pad$}  {:>7}  {}",
            short_id(&t.id),
            utc_date(t.last_post_at),
            "",
            t.replies,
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
    if hidden > 0 {
        println!(
            "Not counted: {} by people you muted.",
            if hidden == 1 {
                "1 reply".to_string()
            } else {
                format!("{hidden} replies")
            }
        );
    }
    if !k.subscriptions()?.contains(group) {
        println!("You don't follow {group}. Subscribe with `kremvax subscribe {group}`.");
    }
    Ok(())
}

/// A thread as text. Posts by people the user muted are one line each,
/// unless `all` is true.
fn render_thread(view: &ThreadView, all: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", clean(&view.subject));
    let muted = view.posts.iter().filter(|p| p.muted).count();
    let mut counts = format!(
        "{}, {}, {} new",
        view.group,
        plural(view.posts.len(), "post"),
        view.unread()
    );
    if muted > 0 {
        let _ = write!(counts, ", {muted} from people you muted");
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
    let _ = writeln!(out);
    for post in &view.posts {
        let mut header = format!(
            "{}{}  {}  {}",
            post.prefix,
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
        let cont = &post.continuation;
        let mut line = |text: &str| {
            let _ = writeln!(out, "{}", format!("{cont}{text}").trim_end());
        };
        if post.muted && !all {
            line(&format!(
                "(from someone you muted; `kremvax show {root} --all` shows it)"
            ));
            line("");
            continue;
        }
        if let Some(subject) = &post.changed_subject {
            line(&format!("Subject: {}", clean(subject)));
        }
        if post.missing_parent {
            line("(a reply to a post that is not available here)");
        }
        match &post.body {
            Some(body) => body.lines().for_each(|l| line(&clean(l))),
            None => line("(deleted by its author)"),
        }
        line("");
    }
    for line in legend(view.posts.iter().map(|p| &p.author)) {
        let _ = writeln!(out, "{line}");
    }
    out
}

async fn mute(k: &Kremvax, on: bool, what: &str, target: &str) -> Res {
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

async fn muted(k: &Kremvax) -> Res {
    let entries = k.muted().await?;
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

async fn trust_person(k: &Kremvax, on: bool, target: &str) -> Res {
    let pubkey = k.resolve_author(target).await?;
    let author = k.author(&pubkey).await?;
    let npub = author.npub();
    // Without a profile, the name is a short npub: show the whole key.
    let who = if author.is_named() {
        format!("{} ({npub})", clean(&author.name))
    } else {
        npub.clone()
    };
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
    match (on, changed) {
        (true, true) => {
            println!("You trust {who}. Their posts are marked {TRUSTED}.");
            println!(
                "Your trust list is public; it goes to your relays at the next `kremvax sync`."
            );
            if namesakes.is_empty() {
                println!("Undo with `kremvax untrust {npub}`.");
            }
        }
        (true, false) => println!("You already trust {who}."),
        (false, true) => {
            println!("You no longer trust {who}.");
            println!("Your trust list changes on your relays at the next `kremvax sync`.");
        }
        (false, false) => println!("You don't trust {who}, so nothing changed."),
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
            clean(&author.name)
        );
        for other in &namesakes {
            println!("  {}  {}", clean(&other.name), other.npub());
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
    Ok(())
}

async fn trusted(k: &Kremvax) -> Res {
    let entries = k.trusted().await?;
    if entries.is_empty() {
        println!("You don't trust anyone yet.");
        println!(
            "Trust someone with `kremvax trust PERSON`: their npub, one of their posts, or their name."
        );
        return Ok(());
    }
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
        Ok(event) => {
            if let Some(path) = draft_file {
                std::fs::remove_file(path)?;
            }
            println!(
                "Posted {} {}. It will be sent at the next `kremvax sync`.",
                short_id(&event.id),
                describe(&event)
            );
            Ok(())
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

async fn delete(k: &Kremvax, id: &str, yes: bool) -> Res {
    let id = k.resolve(id).await?;
    let view = k.thread(&id).await?;
    let post = view.posts.iter().find(|p| p.id == id);
    if !post.is_some_and(|p| p.mine) {
        return fail("you can only delete your own posts");
    }
    if !yes {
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
    k.delete(&id).await?;
    println!(
        "Deleted {} here. The request goes to relays at the next `kremvax sync`.",
        short_id(&id)
    );
    Ok(())
}

fn outbox(k: &Kremvax) -> Res {
    let entries = k.outbox()?;
    if entries.is_empty() {
        println!("Nothing waiting to be sent.");
        return Ok(());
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
    Ok(())
}

async fn profile(k: &Kremvax, mut args: Vec<String>) -> Res {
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
        println!("Profile updated. It will be sent at the next `kremvax sync`.");
        return Ok(());
    }
    positional(args, [])?;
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

/// The mark beside people who go by the name of someone the user trusts,
/// but aren't them.
const NAMESAKE: &str = "!";

/// A person's name for lists, with the trusted mark or the namesake mark
/// if they have one.
fn author_name(author: &Author) -> String {
    if author.trusted {
        format!("{} {TRUSTED}", clean(&author.name))
    } else if author.shares_trusted_name {
        format!("{} {NAMESAKE}", clean(&author.name))
    } else {
        clean(&author.name)
    }
}

/// What the marks among `authors` mean, one line each, for the end of a
/// list.
fn legend<'a>(authors: impl Iterator<Item = &'a Author> + Clone) -> Vec<String> {
    let mut lines = Vec::new();
    if authors.clone().any(|a| a.trusted) {
        lines.push(format!("{TRUSTED} marks people you trust."));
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
        .filter(|&c| {
            c == '\t'
                || !(c.is_control()
                    || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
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
            other_clients: kremvax_client::kremvax_core::hierarchy([(
                name("asknostr"),
                Activity::default(),
            )]),
            subscribed: [name("comp.lang.rust")].into(),
        };
        let out = render_browse(&list, false);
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
        assert!(
            out.contains("Other clients: 1 group with posts only from other Nostr clients. List")
        );
        assert!(!out.contains("asknostr"));
        assert!(render_browse(&list, true).contains("  asknostr "));
    }

    #[test]
    fn muted_posts_are_one_line_unless_all() {
        use kremvax_client::PostView;
        use kremvax_client::nostr_sdk::prelude::{EventId, Keys, Timestamp};
        let post = |n: u8, name: &str, depth: usize, muted: bool, body: &str| PostView {
            id: EventId::from_byte_array([n; 32]),
            author: Author {
                pubkey: Keys::generate().public_key(),
                name: name.to_string(),
                trusted: name == "alice",
                shares_trusted_name: false,
            },
            created_at: Timestamp::from(1_765_000_000),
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
    fn clean_strips_terminal_controls() {
        assert_eq!(clean("hi\u{1b}[31mred\u{7}\tok\u{202e}x"), "hi[31mred\tokx");
    }
}
