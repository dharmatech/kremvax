//! `kremvax`: the command-line tool.
//!
//! A thin layer over `kremvax-client`: it parses arguments, runs the
//! editor, and prints. All behavior lives in the library.

use std::fmt::Write as _;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use kremvax_client::view::{short_id, utc_date, utc_datetime};
use kremvax_client::{
    Event, GroupName, Kremvax, Paths, ProfileUpdate, ThreadView, compose, config, kremvax_core,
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
  subscribe GROUP             Follow a group, such as comp.lang.lisp
  unsubscribe GROUP           Stop following a group
  groups                      List the groups you follow

Reading (works offline):
  sync                        Send your queued posts, then fetch new ones
  threads GROUP               List the threads in a group
  show POST                   Show a thread and mark it read

Writing (posts are sent at the next sync):
  post [GROUP] [--file PATH]  Start a new thread
  reply POST [--file PATH]    Reply to a post
  delete POST [--yes]         Ask relays to delete one of your posts
  outbox                      List posts waiting to be sent
  profile                     Show your profile
  profile set [--name NAME] [--display-name NAME] [--about TEXT] [--picture URL]

POST is an id from `threads` or `show`: the first 8 or more hex digits,
a full hex id, or a note1/nevent1 id.

`post` and `reply` open your editor ($VISUAL, $EDITOR, or vi) on a draft:
header lines (Group:, Subject:), a blank line, then the body. With
--file, the draft is read from PATH instead (- for standard input).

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
    let home = home.or_else(|| std::env::var("KREMVAX_HOME").ok().filter(|h| !h.is_empty()));
    match home {
        Some(dir) => Ok(Paths::in_dir(dir)),
        None => match Paths::standard() {
            Some(p) => Ok(p),
            None => fail("cannot find your home directory; use --home DIR"),
        },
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

    let mut k = Kremvax::open(paths).await?;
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
        "sync" => {
            positional(args, [])?;
            sync(&k).await?;
        }
        "threads" => {
            let [name] = positional(args, ["group name"])?;
            threads(&k, &group(&name)?).await?;
        }
        "show" => {
            let [id] = positional(args, ["post id"])?;
            let id = k.resolve(&id).await?;
            let view = k.thread(&id).await?;
            print!("{}", render_thread(&view));
            let ids: Vec<_> = view.posts.iter().map(|p| p.id).collect();
            k.mark_read(&ids)?;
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
            write_post(&k, &template, file.as_deref(), None, retry).await?;
        }
        "reply" => {
            let file = take_value(&mut args, "--file")?;
            let [id] = positional(args, ["post id"])?;
            let parent = k.resolve(&id).await?;
            let template = k.reply_draft(&parent).await?;
            let retry = format!("kremvax reply {} --file", short_id(&parent));
            write_post(&k, &template, file.as_deref(), Some(&parent), &retry).await?;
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
        "profile" => profile(&mut k, args).await?,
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
    if relays.is_empty() && k.relays() == kremvax_client::default_relays().as_slice() {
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
    for r in &report.relays {
        if r.connected {
            println!("{}: {} new, {} already here", r.url, r.new, r.duplicates);
        } else {
            println!("{}: not reached", r.url);
        }
        for problem in &r.problems {
            println!("  {}", clean(problem));
        }
        if r.invalid > 0 {
            println!(
                "  dropped {} (bad signature, future date, or not what was asked for)",
                plural(r.invalid, "event")
            );
        }
    }
    if k.subscriptions()?.is_empty() {
        println!("You are not subscribed to any groups, so nothing was fetched.");
    }
    if report.relays.iter().all(|r| !r.connected) {
        return fail("no relay could be reached");
    }
    Ok(())
}

async fn threads(k: &Kremvax, group: &GroupName) -> Res {
    let threads = k.threads(group).await?;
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
    let new = threads.iter().filter(|t| t.unread > 0).count();
    println!(
        "{group}: {}, {new} with new posts",
        plural(threads.len(), "thread")
    );
    println!();
    let names: Vec<String> = threads.iter().map(|t| clean(&t.author.name)).collect();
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
        let mark = if t.unread > 0 { '*' } else { ' ' };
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
    Ok(())
}

fn render_thread(view: &ThreadView) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", clean(&view.subject));
    let _ = writeln!(
        out,
        "{}, {}, {} new",
        view.group,
        plural(view.posts.len(), "post"),
        view.unread()
    );
    let _ = writeln!(out);
    for post in &view.posts {
        let mut header = format!(
            "{}{}  {}  {}",
            post.prefix,
            clean(&post.author.name),
            utc_datetime(post.created_at),
            short_id(&post.id)
        );
        if post.unread {
            header.push_str("  new");
        }
        if post.pending {
            header.push_str("  (not sent yet)");
        }
        let _ = writeln!(out, "{header}");
        let cont = &post.continuation;
        let mut line = |text: &str| {
            let _ = writeln!(out, "{}", format!("{cont}{text}").trim_end());
        };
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
    out
}

/// Get a draft from `--file` or the editor, then post it.
async fn write_post(
    k: &Kremvax,
    template: &str,
    file: Option<&str>,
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
        Ok(draft) => k.post_draft(&draft, reply_to).await,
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

async fn profile(k: &mut Kremvax, mut args: Vec<String>) -> Res {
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

/// What an event is, for messages: `thread in comp.lang.lisp: "Subject"`.
fn describe(event: &Event) -> String {
    use kremvax_client::nostr_sdk::prelude::Kind;
    use kremvax_core::Post;
    match event.kind {
        Kind::Comment => match kremvax_core::classify(event) {
            Some(Post::Thread { group }) => format!(
                "(thread in {group}: \"{}\")",
                clean(&kremvax_core::display_subject(event))
            ),
            _ => "(reply)".to_string(),
        },
        Kind::Metadata => "(profile)".to_string(),
        Kind::EventDeletion => "(deletion request)".to_string(),
        other => format!("(kind {})", other.as_u16()),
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
    fn clean_strips_terminal_controls() {
        assert_eq!(clean("hi\u{1b}[31mred\u{7}\tok\u{202e}x"), "hi[31mred\tokx");
    }
}
