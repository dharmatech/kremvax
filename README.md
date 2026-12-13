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

## Status

Phase 1 is done: a client library and a command-line tool. Two people
can hold a threaded discussion through a relay and read it offline. It
has been tested against rust-nostr's relay, khatru, and the strfry relays
nos.lol and relay.primal.net
([docs/relay-testing.md](docs/relay-testing.md)). Nothing here is stable
yet.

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
2. Graphical flagship client on Linux
3. Group hierarchy, discovery and spam defense
4. Robustness and scale
5. Windows and Mac builds, and maybe a web client

## Trying it

The command-line tool is `kremvax`. It is the testing and scripting tool;
the graphical client comes in Phase 2.

Posting to a public relay publishes your post to anyone, so to try
Kremvax privately, run a relay on your own machine. This one is
rust-nostr's; it keeps everything in memory until you stop it:

```sh
cargo run -p kremvax-client --example local-relay 7777
```

Then, in another terminal:

```sh
cargo install --path crates/kremvax-cli    # or use cargo run -p kremvax-cli --
kremvax init --relay ws://127.0.0.1:7777
kremvax profile set --name alice
kremvax subscribe comp.lang.lisp
kremvax post comp.lang.lisp                # opens your editor
kremvax sync                               # sends your post, fetches new ones
kremvax threads comp.lang.lisp
kremvax show 3fa9c1d2                      # an id from the list
kremvax reply 3fa9c1d2
```

Without `--relay`, `kremvax init` starts you on two public relays,
`wss://nos.lol` and `wss://relay.primal.net`, which passed every test in
[docs/relay-testing.md](docs/relay-testing.md). Anything you post there
can be read by anyone. Change the list with `kremvax relay add` and
`kremvax relay remove`.

`kremvax help` lists every command. Reading never needs the network:
`threads` and `show` read the local store, and `post` and `reply` queue
posts in an outbox that `sync` sends.

`post` and `reply` open `$VISUAL` or `$EDITOR` on a plain-text draft:

```text
Group: comp.lang.lisp
Subject: Macros vs. functions for DSLs

Do you reach for macros or plain functions when building a DSL?
```

A reply has only the `Subject:` header, and quotes the post it answers.
For scripts, `--file PATH` reads the same format from a file (`-` for
standard input).

Your identity lives in `~/.local/share/kremvax/` (the secret key is in
`secret.key`, readable only by you) and your relay list in
`~/.config/kremvax/config.toml`. To keep a second identity apart, for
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
- `crates/kremvax-core`: protocol rules (groups, threads, replies, trees),
  with no storage or networking
- `crates/kremvax-client`: the client library shared by the command-line
  tool and the coming GUI: identity, the local stores, reading, writing,
  the outbox, and sync. Events are kept in a `nostr-sqlite` file;
  subscriptions, read marks, the outbox and sync positions in a separate
  SQLite file. Its tests run two people through rust-nostr's in-process
  relay.
- `crates/kremvax-cli`: the `kremvax` command, a thin layer over the
  library
- `tools/khatru-relay`: a khatru relay for testing (Go)
- `spikes/protocol`: the protocol spike program
- `docs/spike-gui.md`: results of the Phase 0 GUI framework spike
- `spikes/sample-thread`, `spikes/gui-egui`, `spikes/gui-gpui`: the GUI
  spike (the same thread screen in egui and in GPUI Kit)

Building needs Rust 1.100.1, pinned in `rust-toolchain.toml` (rustup
installs it automatically). The GPUI Kit crates also need
`libxkbcommon-x11-dev` on Debian and Ubuntu, so plain `cargo build` and
`cargo test` leave them out; build them with `-p`.

```sh
cargo test
cargo run -p kremvax-cli -- help
cargo run -p protocol-spike -- /path/to/spike.db
cargo run --release -p gui-gpui
```

## The name

In 1984, an April Fools' post on Usenet announced that the Soviet Union
had joined the network. It claimed to come from a machine called
`kremvax`.
