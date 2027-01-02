# Working on the code

Where things live in this repository, and how to build and test them.

## The programs and their library

- `crates/kremvax-core`: protocol rules (groups, threads, replies, trees),
  with no storage or networking
- `crates/kremvax-client`: the client library shared by the command-line
  tool and the graphical client: identity, the local stores, reading,
  writing, the outbox, sync, scanning and browsing groups, muting, and
  trust. Events are kept in a `nostr-sqlite` file; subscriptions, read
  marks, the outbox, sync positions, mutes, trust and distrust in a
  separate SQLite file, and [traffic
  statistics](using/command-line.md#what-a-sync-asks-of-your-relays), if
  the user wants them, in a third. Its tests run two people through rust-nostr's
  in-process relay.
- `crates/kremvax-cli`: the `kremvax` command, a thin layer over the
  library. `src/json.rs` is its `--json` output; its tests run the
  command against rust-nostr's in-process relay
- `crates/kremvax-gui`: the graphical client, `kremvax-gui`, built with
  GPUI Kit. It only draws state and sends commands; see
  [Inside the graphical client](gui.md). It bundles the Noto Sans fonts
  (SIL Open Font License, `crates/kremvax-gui/assets/fonts/OFL.txt`).

The client library also has the example programs for
[practice on a private relay](using/practice.md), in
`crates/kremvax-client/examples`:

- `local-relay.rs` runs a relay on your machine, which can start with the
  posts of an archive
- `sample-groups.rs` fills it with sample groups
- `sample-showcase.rs` fills it with the fuller sample in the README's
  screenshot
- `sample-bad-actors.rs` plays spammers, impersonators, a chain of trust
  and a bad vouch against it

## Building

Building needs Rust 1.100.1, pinned in `rust-toolchain.toml` (rustup
installs it automatically). The GPUI Kit crates also need
`libxkbcommon-x11-dev` and `libfontconfig-dev` on Debian and Ubuntu, so
plain `cargo build` and `cargo test` leave them out; build them with
`-p`. On a Mac, building anything needs the Xcode Command Line Tools.
[Building from source](installing/from-source.md) has the commands to
install all that.

```sh
cargo run -p kremvax-cli -- help
cargo run --release -p kremvax-gui
```

## Testing

```sh
cargo test                     # all but the graphical client
cargo test -p kremvax-gui
cargo clippy -p kremvax-gui
```

CI runs clippy and the tests on Linux and macOS for every push and pull
request, and checks formatting.

[Testing against real relays](relay-testing.md#reproducing) says how to
run the tests against another relay.

## Tools, CI and downloads

- `tools/install.sh`: installs `kremvax`, `kremvax-relays` and
  `kremvax-gui` from this checkout, in one go
- `tools/khatru-relay`: a khatru relay for testing (Go)
- `tools/capture-x11.py`, `tools/drive-x11.py`: capture an X11 window
  to a PNG, and click and type into one, for
  [checking the graphical client in
  screenshots](gui.md#checking-it-in-screenshots)
- `tools/measure-sync.py`: what a sync takes, for so many groups, posts
  and people, on a relay it starts itself. `tools/relay-proxy.py` counts
  the same from outside
- `.github/workflows/ci.yml`: CI on Linux and macOS (Apple Silicon, and
  an Intel build), and screenshots of the graphical client on a Mac,
  taken by `.github/scripts/gui-screenshots.sh`
- `packaging` and `.github/workflows/release.yml`: the downloads, built
  when a version tag is pushed, and tried on several distributions

## Experiments

- `spikes/relays`: `kremvax-relays`, which checks whether your relays have
  your posts ([how to use it](../spikes/relays/README.md)). The only one
  that is still being worked on, and that CI tests
- `spikes/protocol`: the protocol spike program
  ([results](spike-protocol.md))
- `spikes/sample-thread`, `spikes/gui-egui`, `spikes/gui-gpui`: the GUI
  spike (the same thread screen in egui and in GPUI Kit;
  [results](spike-gui.md)). `gui-egui` is its own Cargo workspace: run it
  from its directory
- `spikes/discovery`: the Phase 3 survey program, which only reads from
  relays. It is its own Cargo workspace: run it from its directory with
  `cargo run --release -- survey wss://relay.primal.net`

```sh
cargo run -p protocol-spike -- /path/to/spike.db
cargo run --release -p gui-gpui
```

## Read more

- [The protocol](spec.md)
- [Inside the graphical client](gui.md)
- [All documentation](README.md), with the design notes
