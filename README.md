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

Early design. Nothing here is stable yet.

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
  graphical flagship client, starting on Linux.

## Plan

0. Spec, a protocol spike, and a GUI framework spike (GPUI Kit vs. egui)
1. Core library and command-line tool
2. Graphical flagship client on Linux
3. Group hierarchy, discovery and spam defense
4. Robustness and scale
5. Windows and Mac builds, and maybe a web client

## Layout

- `docs/spec.md`: the protocol spec
- `docs/spike-protocol.md`: results of the Phase 0 protocol spike
- `crates/kremvax-core`: protocol rules (groups, threads, replies, trees)
- `spikes/protocol`: the protocol spike program

```sh
cargo test -p kremvax-core
cargo run -p protocol-spike -- /path/to/spike.db
```

## The name

In 1984, an April Fools' post on Usenet announced that the Soviet Union
had joined the network. It claimed to come from a machine called
`kremvax`.
