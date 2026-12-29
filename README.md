# Kremvax

Kremvax is an experimental, local-first system for threaded discussion,
built on [Nostr](https://github.com/nostr-protocol/nips).

It is inspired by Usenet, [Org Social](https://org-social.org/) and
[9social](https://github.com/dharmatech/9social):

- discussion, not microblogging
- conversations shown as real, nested thread trees
- groups arranged in a hierarchy you can explore, such as `comp.lang.lisp`
- text first, using light Markdown conventions
- local first: everything you have fetched can be read and answered offline
- no central server: signed events are carried by many independent relays

![The graphical client: subscribed groups on the left, the threads of
comp.lang.lisp in the middle, and a nested thread on the
right](docs/images/kremvax-gui.png)

*The graphical client reading a thread in `comp.lang.lisp`. The posts
are a made-up sample, from the `sample-showcase` example on a local
relay. Its names are a tribute to some computing pioneers, who never
wrote any of it.*

**[Documentation](docs/README.md)**: how to use Kremvax, how to build on
it, and why it is the way it is.

## Status: alpha

Kremvax is an experimental alpha. It works well enough for real
discussions. It's shared this early so that people can try it and say
what works and what doesn't, rather than have the whole system designed
in advance. Expect rough edges, and expect things to change.

What works today (Phase 2): subscribe to groups, read and write threaded
discussions in the graphical client or the command-line tool, read
offline, and sync through public relays or your own. New in Phase 3:
browse the groups on your relays, with how active each one is, and look
inside a group before subscribing; mute a person or a thread; mark the
people you trust, and the people they trust in turn; mark people you
don't trust; and choose a reading mode that collapses or hides the
posts of people you don't know. The library has been tested against rust-nostr's relay, khatru, and the public relays
relay.primal.net, relay.ditto.pub, offchain.pub and nos.lol
([docs/relay-testing.md](docs/relay-testing.md)).

**What may change:** anything in the programs: commands, screens, the
config file and the local stores. A new version may ask you to delete
the local stores in `~/.local/share/kremvax/` (on a Mac,
`~/Library/Application Support/kremvax/`): `events.db` and `state.db`,
never `secret.key`. Then sync again. Posts come back from the
relays; your subscriptions, read marks, mutes, the people you trust or
don't trust, and anything not sent yet would not.

**What we'll try hard to keep:** the post format
([docs/spec.md](docs/spec.md), section 4). Posts are signed Nostr events
that stay on public relays, so later versions will keep reading the
posts you write now.

Good to know before you start:

- **Linux and macOS.** Download it for Linux ([Installing](docs/installing/README.md)),
  or build it from source (see [Trying it](#trying-it)).
  The Mac build is new: it passes the tests on GitHub's Mac machines,
  but nobody has tried it on a real Mac yet.
  [docs/macos.md](docs/macos.md) says how to build it and what to check.
  Windows is not supported yet.
- **A new identity, or the one you have.** Kremvax can make a new
  Nostr key for you, or use the key you already have from another
  client: paste its `nsec` on the first screen, or run
  `kremvax init --import`. Using your existing key is fine. Kremvax
  leaves your follows, mute list and relay list alone. It changes your
  profile only when you edit it, starting from the version on your
  relays, and not before it has fetched that version; the same goes for
  a trust list you made with Kremvax elsewhere. It looks only on the
  relays in your Kremvax list, so include one where your profile is.
  What you post in Kremvax is public under that key. Either way the key
  is a plain file readable only by you,
  `~/.local/share/kremvax/secret.key` (on a Mac, in
  `~/Library/Application Support/kremvax/`; in the Flatpak, in
  `~/.var/app/io.github.dharmatech.kremvax/data/kremvax/`), and it isn't
  encrypted: while Kremvax is in alpha, a new identity keeps any bug
  here away from a key that matters to you. Back the file up if you want
  to keep a new identity. A proposal for encrypted keys and remote
  signers (NIP-46) is in [docs/key-handling.md](docs/key-handling.md).
- **Posts are public.** On the default relays, relay.primal.net and
  relay.ditto.pub, anyone can read what you post. `kremvax delete` asks
  relays to drop a post, but copies may survive.
- **Muting, trust and reading modes, but no spam filtering on the
  relays.** You can mute a person or a thread; muting is kept on your
  computer and publishes nothing. You can also trust people, which
  marks their posts; your trust list is public (a NIP-51 follow set,
  never your kind 3 follow list), so that trust spreads: by default
  Kremvax also marks the people on the trust lists of the people you
  trust. Marking someone as not trusted is kept on your computer. The
  reading mode decides what you see of everyone else: show everyone
  (the default), collapse the people you don't know, or show only the
  people you trust and the people they reply to. That is the answer to
  one person with a thousand keys: a thousand new keys are a thousand
  people you don't know. [Web of trust](docs/web-of-trust.md) explains
  how it works.
- **Where to post.** Talk about Kremvax itself in `nostr.apps.kremvax`:
  groups about Nostr go under `nostr`, and the systems built on it under
  `nostr.apps`. Put test posts in `test.kremvax` or a group under it, so
  they don't clutter real discussions.

### Feedback

Please report bugs, rough edges and ideas as
[GitHub issues](https://github.com/dharmatech/kremvax/issues), or post
them in `nostr.apps.kremvax`. Say which commit you're running
(`git describe --tags --always`), or for a download, what
`kremvax version` prints. Fixes are welcome as pull requests;
for anything bigger, open an issue first so we can talk it over.

Features are added one at a time, each tried out for a while before the
next, so feedback on the newest one is especially useful.

## Design decisions so far

The protocol is specified in [docs/spec.md](docs/spec.md).

- **Protocol:** Nostr. Posts stay compatible with NIP-22 so other Nostr
  clients can read them.
  - A group is a NIP-73 topic identifier. Dotted names form the hierarchy.
  - A new thread is a kind 1111 event rooted at its group, with a
    `subject` tag (NIP-14).
  - A reply is a kind 1111 event pointing to the thread root (`E`) and its
    direct parent (`e`), following the open topical communities draft.
- **Relays:** existing public relays. Running our own is optional.
- **Language:** Rust, using rust-nostr.
- **Clients:** a command-line tool for testing and scripting, and one
  graphical flagship client built with [GPUI Kit](https://gpui-kit.com),
  starting on Linux.

## Plan

0. Spec, a protocol spike, and a GUI framework spike (done: GPUI Kit chosen)
1. Core library and command-line tool (done)
2. Graphical flagship client on Linux (done)
3. Group hierarchy, discovery and spam defense, one feature at a time
4. Robustness and scale
5. Windows and Mac builds, and maybe a web client (Mac: built and tested
   in CI, waiting to be tried on a real Mac)

## Trying it

There are two programs: `kremvax-gui`, the graphical client, and
`kremvax`, the command-line tool for testing and scripting. They share
the library, the files and the identity, so either can pick up where the
other left off.

Posting to a public relay publishes your post to anyone, so to try
Kremvax privately, run a relay on your own machine. This one is
rust-nostr's; it keeps everything in memory until you stop it:

```sh
cargo run -p kremvax-client --example local-relay 7777
```

### The graphical client

It needs `libxkbcommon-x11-dev` to build on Debian and Ubuntu
(`sudo apt install libxkbcommon-x11-dev`). On a Mac it needs the Xcode
Command Line Tools (`xcode-select --install`); see
[docs/macos.md](docs/macos.md).

```sh
cargo run --release -p kremvax-gui
cargo run --release -p kremvax-gui -- --home /tmp/alice   # a separate identity
```

The first time, it asks for your name and shows the relays it will use:
relay.primal.net and relay.ditto.pub to start with. They are public, and
the screen says so; to stay private, remove them and add
`ws://127.0.0.1:7777`. To use a key you already have, choose **Use a
key I already have** and paste its `nsec` (or choose a file that holds
it): the screen shows its public key and looks up its profile on the
relays listed, so you can check it is yours before anything is saved.
Then:

- **Replies to you** (top left) lists the threads where someone answered
  one of your posts, posted in a thread you started, or mentioned you, in
  any group, whether you subscribe to it or not, with how many you
  haven't read.
  Opening one shows the whole thread. Your reading mode and mutes apply
  to them, since anyone can tag you.
- **Likes** (under it) lists your posts that people like, in any group,
  with who likes them. The small number is how many of your posts have
  new likes; opening the list clears it, and choosing a post opens its
  thread there.
- **Groups** (left): **Subscribed** lists your groups; subscribe by
  typing a name such as `comp.lang.lisp`. The count is how many posts
  you haven't read. **Browse** shows every group seen on your relays as
  a tree, with its posts and people in the last 30 days. Branches such
  as `comp` start folded and count everything under them; the chevron
  unfolds one. Browse scans your relays the first time you open it
  (scanning only reads), and **Scan relays** looks again. Top-level
  names such as `comp` are only headings, and new threads go in a group
  under one. A single word such as `asknostr` is a hashtag of other Nostr
  clients: Browse leaves those out, but you can subscribe to one by typing
  it. Choosing a group shows its threads without subscribing, with
  **Subscribe**, and **Scan** to look again in that group and the groups
  under it. Sync doesn't keep such a group up to date, and its header
  says so; replies to you arrive either way.
- **Threads** (middle): newest activity first. A dot marks threads with
  posts you haven't read, a check mark the people you trust, and a
  crossed circle the people you don't.
  Threads you muted, or started by someone you muted, wait behind a line
  at the end that shows them. Above the list, **People you don't know:
  Show, Collapse, Hide** is the reading mode. Collapse folds each run
  of posts by people you don't know into one line with **Show**; Hide
  leaves them out, and the thread's header counts them, with **Show
  them**. People you trust, and the people they (or you) reply to in a
  thread, are always shown, so a newcomer someone answered stays. In
  both, threads started by people you don't know wait behind a line at
  the end of the list, a number beside Replies counts what is hidden,
  and a crossed eye in the groups list and in Browse counts it too.
- **The thread** (right): the whole discussion as a tree. Posts are
  marked read as they scroll into view. A reply that changes the subject
  shows the new one; a deleted post keeps its place as a placeholder;
  quotes inside a quote are folded behind **Show older quotes**;
  your own posts say "not sent yet" until a relay has them. The heart
  on a post likes it, publicly, and clicking it again takes that back;
  the tooltip says who likes the post. People you muted don't count, nor
  do people you don't know when the reading mode hides them. The **⋯**
  menu on a post trusts, doesn't trust or mutes its author, or mutes
  the thread. People you trust are marked **trusted** beside their
  name, and people you trust through them **trusted via bob**, with the
  whole path (you → alice → bob → carol) in a tooltip. **Don't trust**
  marks someone **not trusted**: nobody's vouch counts for them, and
  their own trust list stops counting for you. The marks go by key, so
  someone who copies a trusted person's name and profile doesn't get
  them: their posts say **not the NAME you trust** instead, and the
  thread list puts a warning sign beside them. Trusting a second person
  by a name you already trust warns you. A muted person's replies
  shrink to one line that keeps its place, with **Show**. The notice at
  the top can undo a trust, a don't-trust or a mute.
  Settings lists everyone you trust, with a field to paste the `npub`
  someone gave you; how far trust spreads (1, 2 or 3 hops); the reading
  mode; everyone you trust through others, each with **Don't trust**;
  the people you don't trust; and everything you muted.
- **All posts** and **Tree** (top right of the thread) are two ways to
  read it. The tree has one line for each post, showing who answers whom
  and how the post starts, over the one you are reading. Click a line, or
  press the up and down keys. There, a post is marked read when you get
  to it. Kremvax remembers which you used last.
- **New thread** and **Reply** open a form in the right-hand column. A
  reply starts with the post it answers quoted.
- **Sync** sends what you wrote and fetches new posts. The client also
  syncs at startup, every five minutes, and right after you post;
  Settings turns that off. The line at the bottom says how the last sync
  went and what it covered (it says so when you aren't subscribed to any
  groups), and **Details** shows each relay's result, anything not
  sent yet, and anything one of your relays missed while another took
  it. Kremvax keeps offering that relay what it missed for a week.

To try Browse without public relays, fill the local relay with sample
groups (it refuses any relay that isn't on your machine):

```sh
cargo run -p kremvax-client --example sample-groups ws://127.0.0.1:7777
```

For the fuller sample in the screenshot above, about twenty groups in
the classic hierarchies and a long thread in `comp.lang.lisp`, run
`sample-showcase` the same way. It prints the keys of two people to
trust, so the trust marks show:

```sh
cargo run -p kremvax-client --example sample-showcase ws://127.0.0.1:7777
```

To see muting at work, let a made-up spammer loose on the same local
relay. It starts threads in several groups and replies to the threads
already there, then prints how to mute it:

```sh
cargo run -p kremvax-client --example sample-bad-actors -- spammer ws://127.0.0.1:7777
```

To see trust at work, let a made-up impersonator copy a real person's
profile, name and all. It copies whoever wrote the most posts on the
relay (or the person named with `--copy NAME`), replies in their busiest
thread asking to be trusted in their place, and starts a thread saying
the same:

```sh
cargo run -p kremvax-client --example sample-bad-actors -- impersonator ws://127.0.0.1:7777
```

Both of them now have the same name and profile; trust the real one by
their `npub`, which the example prints, and only their posts are marked.

Two more scenarios show trust spreading. Each starts a thread of its
own in `test.kremvax` and prints what to do next:

```sh
cargo run -p kremvax-client --example sample-bad-actors -- chain ws://127.0.0.1:7777
cargo run -p kremvax-client --example sample-bad-actors -- bad-vouch ws://127.0.0.1:7777
```

In the chain, Avery trusts Blake, Blake trusts Casey and Casey trusts
Drew. Trust Avery, and the trust depth decides who else is marked. In
the bad vouch, Frankie vouches for Gale and for Rex, a troll whose own
list vouches for two sock puppets. Trust Frankie, and Rex is marked
"via Frankie"; don't trust Rex, and Rex and the puppets lose the mark
while Gale keeps it.

The flood shows reading modes: a thousand new keys each post once, 700
of them starting threads in `test.kremvax` and the rest replying in the
threads already on the relay. Nova, a newcomer, asks a question there
that the flood piles into, and Frankie (the same Frankie as in the bad
vouch: the people in these scenarios keep their keys) answers:

```sh
cargo run -p kremvax-client --example sample-bad-actors -- flood ws://127.0.0.1:7777
```

Trust Frankie and sync, then switch the reading mode. Collapse turns
each run of the flood into one line and moves its threads to the end;
Hide leaves only Frankie, Nova and the people Frankie vouches for. Nova
stays in both, because Frankie answered them.

These examples refuse any relay that isn't on your machine: never point
simulated spam at a public relay.

Post bodies follow the plain-text conventions of the spec (section 4.4):
`*emphasis*`, `**strong**`, `` `code` ``, `>` quotes, fenced code blocks
and bare links. Nothing else is interpreted: HTML, headings and lists
show as typed. Image links are not loaded, because loading an image
tells its host who is reading.

### The command-line tool

With the local relay running, in another terminal:

```sh
cargo install --path crates/kremvax-cli    # or use cargo run -p kremvax-cli --
kremvax init --relay ws://127.0.0.1:7777
kremvax profile set --name alice
kremvax subscribe comp.lang.lisp
kremvax post comp.lang.lisp                # opens your editor
kremvax sync                               # sends your post, fetches new ones
kremvax threads comp.lang.lisp
kremvax replies                            # replies to you and mentions, in any group
kremvax likes                              # your posts that people like, in any group
kremvax show 3fa9c1d2                      # an id from the list; --peek leaves it unread
kremvax reply 3fa9c1d2
kremvax like 3fa9c1d2                      # unlike takes it back
```

Without `--relay`, `kremvax init` starts you on two public relays,
`wss://relay.primal.net` and `wss://relay.ditto.pub`.
[docs/default-relays.md](docs/default-relays.md) has how we choose them.
Anything you post there can be read by anyone. Change the list with
`kremvax relay add` and `kremvax relay remove`.

To use a key you already have instead of a new one, give its secret
key (`nsec1...` or hex) on standard input. It is never an argument,
which would leave it in your shell history:

```sh
kremvax init --import --relay ws://127.0.0.1:7777   # asks for it, without showing it
pass show nostr/nsec | kremvax init --import        # or pipe it in
```

`init --import` then syncs once to fetch your profile and trust list.
Until a sync has reached a relay, `kremvax profile set` and the trust
commands refuse, since they would replace the versions on your relays.

To find groups, `kremvax browse --scan` looks on your relays and shows
what it found as a tree: threads and posts in the last 30 days and in
all, people, and the latest post, with each branch counting the groups
under it. `kremvax browse comp` shows only the branch under `comp`, and
`kremvax threads GROUP` shows a group's threads
before you subscribe. Scanning only reads; it never sends your outbox.

You don't need to subscribe to a group to hear back from it. Whatever
you subscribe to, `sync` also fetches the replies to your posts, the
new posts in threads you started, and posts that mention you, in any
group. It says how many of them are new, and how many new posts there are
to read in all. `kremvax replies` lists them, newest
first, with `*` on the ones you haven't read; `kremvax show ID` shows one
in its thread. It fetches the likes of your posts too: `kremvax likes`
lists the posts and who likes them, with `*` on those with new likes. A
group you only looked into isn't otherwise kept up to date: `browse GROUP
--scan` looks again.

To mute someone, name them by their `npub` or by any of their posts;
to mute a thread, name any post in it. Muting is kept on your computer
and publishes nothing:

```sh
kremvax mute author 7f3e78f7               # the author of this post
kremvax mute thread 3fa9c1d2
kremvax muted                              # what you muted
kremvax unmute author npub1...
kremvax threads comp.lang.lisp --all       # muted threads too
kremvax show 3fa9c1d2 --all                # muted people's posts too
```

To trust someone, name them by the `npub` they gave you, by one of their
posts, or by their name. `threads` and `show` mark the people you trust
with ✓. Anyone can copy a name and a profile, so the mark goes by key:
someone with a trusted person's name but another key is marked `!`
instead. A name that two people use is refused, with both keys, so you
can pick the right one. Trusting someone who goes by the same name as
someone you already trust warns you, with both keys. Your trust list is
public: `sync` publishes it to your relays as a NIP-51 follow set (kind
30000, `d` tag `kremvax-trust`), never as your kind 3 follow list.

Trust spreads through trust lists. At trust depth 2, the default, the
people on the trust lists of the people you trust are marked too, as
`carol ✓ via bob`; at depth 3, the most, so are the people on their
lists (`✓ via alice → bob`). Each sync fetches the lists that takes.
When a vouch goes wrong, `distrust` the person: nobody's vouch counts
for them, and their own list stops counting for you, so everyone
trusted only through them loses the mark. `distrust` is kept on your
computer and never published; they are marked `✗`. Muting someone stops
their list counting too.

```sh
kremvax trust npub1...                     # a key someone gave you
kremvax trust 7f3e78f7                     # the author of this post
kremvax trust alice                        # a name, if only one person uses it
kremvax trusted                            # whom you trust, and don't
kremvax trusted --all                      # also whom you trust through them
kremvax untrust npub1...
kremvax trust-depth 3                      # 1, 2 (the default) or 3
kremvax distrust 7f3e78f7                  # undo a bad vouch, privately
kremvax undistrust npub1...
```

The reading mode decides what you see of the people you don't know:
everyone but the people you trust, within your trust depth, and the
people they or you replied to in that thread. `everyone`, the default,
shows them. `collapse` folds each run of their posts in a thread into
one line, such as `(3 posts from people you don't know)`, and `trusted`
leaves them out. In both, the threads they start aren't listed but
counted, `threads` counts the replies hidden in a HIDDEN column, and
`groups` and `browse` say how many posts are hidden. People you chose
not to trust count as people you don't know, even where someone you
trust replied to them. The mode is kept in `config.toml`
(`reading_mode`):

```sh
kremvax reading-mode                       # the mode, and what it does
kremvax reading-mode collapse              # everyone, collapse or trusted
```

To try this with a friend before inviting anyone, keep two identities
on one machine, each in its own home, and swap `npub`s:

```sh
KREMVAX_HOME=/tmp/alice kremvax init --relay ws://127.0.0.1:7777
KREMVAX_HOME=/tmp/bob kremvax init --relay ws://127.0.0.1:7777
KREMVAX_HOME=/tmp/alice kremvax trust BOBS_NPUB
KREMVAX_HOME=/tmp/bob kremvax trust ALICES_NPUB
```

`kremvax help` lists every command. Reading never needs the network:
`threads` and `show` read the local store, and `post` and `reply` queue
posts in an outbox that `sync` sends to all your relays. If one of them
is down or refuses a post, later syncs offer it that post again.

`post` and `reply` open `$VISUAL` or `$EDITOR` on a plain-text draft:

```text
Group: comp.lang.lisp
Subject: Macros vs. functions for DSLs

Do you reach for macros or plain functions when building a DSL?
```

A reply has only the `Subject:` header, and quotes the post it answers.
For scripts, `--file PATH` reads the same format from a file (`-` for
standard input). `kremvax post GROUP --file PATH` uses GROUP when the
draft has no `Group:` header, and refuses a draft that names another
group.

For scripts and other front ends, `--json` makes any command print one
JSON object instead of sentences, and an error is a JSON object too,
with a `kind` a program can act on, such as `not_found` or
`several_people`. `--draft` prints the draft the editor would start
from, so a front end can open it in its own buffer and send it back
with `--file -`. The output is described in
[docs/json-output.md](docs/json-output.md):

```sh
kremvax --json threads comp.lang.lisp | jq -r '.threads[].subject'
kremvax --json show 3fa9c1d2 | jq '.posts[] | {name: .author.name, body}'
kremvax --json reply 3fa9c1d2 --draft | jq -r .draft
```

Your identity lives in `~/.local/share/kremvax/` (the secret key is in
`secret.key`, readable only by you) and your relay list in
`~/.config/kremvax/config.toml`. On a Mac, both are in
`~/Library/Application Support/kremvax/`. `kremvax whoami` shows where
yours are. To keep a second identity apart, for
example to talk to yourself while testing, set `KREMVAX_HOME`:

```sh
KREMVAX_HOME=/tmp/bob kremvax init --relay ws://127.0.0.1:7777
```

### Testing against another relay

The tests in `crates/kremvax-client/tests/real_relay.rs` run against any
relay you name, and are skipped otherwise. Each run posts to a new group
under `test.kremvax`:

```sh
KREMVAX_TEST_RELAY=ws://127.0.0.1:7778 cargo test -p kremvax-client --test real_relay
```

`tools/khatru-relay` is a small khatru relay for this (it needs Go):

```sh
cd tools/khatru-relay && go build && ./khatru-relay -path /tmp/khatru-db
```

## Layout

- `docs/spec.md`: the protocol spec
- `docs/spike-protocol.md`: results of the Phase 0 protocol spike
- `docs/relay-testing.md`: what testing against khatru and public relays
  found
- `docs/default-relays.md`: how the default relays are chosen
- `docs/phase-3-design.md`: the Phase 3 design (exploring the
  hierarchy, curated directories, subscriptions across devices, spam
  defense), the survey of public relays behind it, and the decisions
  made and still open
- `docs/key-handling.md`: how other Nostr clients keep the private key
  (key files, keychains, passphrases, remote signers), and a proposal
  for encrypted keys and remote signers in Kremvax
- `docs/macos.md`: building and trying Kremvax on a Mac, what is known
  so far, and what to check
- `docs/json-output.md`: what `kremvax --json` prints, for scripts and
  front ends such as an Emacs client, and how it stays stable
- `docs/walkthroughs/`: step-by-step sessions for trying a feature by
  hand on a local relay, each dated and written for one commit, kept as
  a journal rather than updated
- `crates/kremvax-core`: protocol rules (groups, threads, replies, trees),
  with no storage or networking
- `crates/kremvax-client`: the client library shared by the command-line
  tool and the graphical client: identity, the local stores, reading, writing,
  the outbox, sync, scanning and browsing groups, muting, and trust.
  Events are kept in a `nostr-sqlite` file; subscriptions, read marks,
  the outbox, sync positions, mutes, trust and distrust in a separate
  SQLite file.
  Its tests run two people through rust-nostr's in-process relay.
  `examples/local-relay.rs` runs a relay on your machine,
  `examples/sample-groups.rs` fills it with sample groups, and
  `examples/sample-bad-actors.rs` plays spammers, impersonators, a
  chain of trust and a bad vouch against it.
- `crates/kremvax-cli`: the `kremvax` command, a thin layer over the
  library. `src/json.rs` is its `--json` output; its tests run the
  command against rust-nostr's in-process relay
- `crates/kremvax-gui`: the graphical client, `kremvax-gui`, built with
  GPUI Kit. It only draws state and sends commands; see
  [docs/gui.md](docs/gui.md). It bundles the Noto Sans fonts (SIL Open
  Font License, `crates/kremvax-gui/assets/fonts/OFL.txt`).
- `tools/khatru-relay`: a khatru relay for testing (Go)
- `.github/workflows/ci.yml`: CI on Linux and macOS (Apple Silicon, and
  an Intel build), and screenshots of the graphical client on a Mac,
  taken by `.github/scripts/gui-screenshots.sh`
- `packaging` and `.github/workflows/release.yml`: the downloads, built
  when a version tag is pushed, and tried on several distributions
- `spikes/protocol`: the protocol spike program
- `docs/spike-gui.md`: results of the Phase 0 GUI framework spike
- `spikes/sample-thread`, `spikes/gui-egui`, `spikes/gui-gpui`: the GUI
  spike (the same thread screen in egui and in GPUI Kit). `gui-egui` is
  its own Cargo workspace: run it from its directory
- `spikes/discovery`: the Phase 3 survey program, which only reads from
  relays. It is its own Cargo workspace: run it from its directory with
  `cargo run --release -- survey wss://relay.primal.net`
- `spikes/capture-x11.py`, `spikes/drive-x11.py`: capture an X11 window
  to a PNG, and click and type into one, for checking the graphical
  client in screenshots (see [docs/gui.md](docs/gui.md))

Building needs Rust 1.100.1, pinned in `rust-toolchain.toml` (rustup
installs it automatically). The GPUI Kit crates also need
`libxkbcommon-x11-dev` on Debian and Ubuntu, so plain `cargo build` and
`cargo test` leave them out; build them with `-p`. On a Mac, building
anything needs the Xcode Command Line Tools. CI runs clippy and the tests
on Linux and macOS for every push and pull request, and checks
formatting.

```sh
cargo test
cargo run -p kremvax-cli -- help
cargo run --release -p kremvax-gui
cargo clippy -p kremvax-gui
cargo run -p protocol-spike -- /path/to/spike.db
cargo run --release -p gui-gpui
```

## License

Kremvax is licensed under either the
[Apache License, Version 2.0](LICENSE-APACHE) or the
[MIT license](LICENSE-MIT), at your option. The bundled Noto Sans fonts
are under the SIL Open Font License
(`crates/kremvax-gui/assets/fonts/OFL.txt`).

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in Kremvax by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms
or conditions.
