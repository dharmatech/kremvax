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
relay.*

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
  or [build it from source](docs/installing/from-source.md).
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
`kremvax`, the command-line tool for testing and scripting.
[Install them](docs/installing/README.md), then start the graphical
client:

```sh
kremvax-gui
```

It starts with public relays, where anyone can read what you post. To
try Kremvax privately, [run a relay on your own
machine](docs/using/practice.md).

- [Getting started](docs/using/README.md): your first start, with a new
  key or one you have
- [The graphical client](docs/using/graphical-client.md): a tour of the
  screens
- [The command-line tool](docs/using/command-line.md): reading, posting,
  muting, trust and scripts
- [Practice on a private relay](docs/using/practice.md): sample groups,
  and made-up spammers and impersonators

## Layout

- `docs/spec.md`: the protocol spec
- `docs/spike-protocol.md`: results of the Phase 0 protocol spike
- `docs/relay-testing.md`: what testing against khatru and public relays
  found, and how to run those tests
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
`libxkbcommon-x11-dev` and `libfontconfig-dev` on Debian and Ubuntu, so
plain `cargo build` and `cargo test` leave them out; build them with
`-p`. On a Mac, building anything needs the Xcode Command Line Tools. CI
runs clippy and the tests on Linux and macOS for every push and pull
request, and checks formatting.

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
