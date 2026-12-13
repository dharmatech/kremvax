# Phase 0: protocol spike

Date: 2026-12-13

## Question

Can we write threads and replies exactly as `docs/spec.md` describes,
send them through a relay, fetch them back with the spec's queries, keep
them in a local store, and rebuild the thread tree offline?

Answer: yes.

## What was built

- `crates/kremvax-core`: the protocol rules, with no networking.
  - `group`: group names, NIP-73 identifiers, ancestors.
  - `post`: building threads and replies, and classifying events from any
    client.
  - `tree`: arranging a thread's posts into a tree.
  - 16 unit tests. They check the exact tags of threads and replies, and
    cover replies that arrive out of order, missing parents, duplicates,
    replies to other threads, and replies written in strict NIP-22 style.
- `spikes/protocol`: a program that runs the whole round trip.

Run it with:

```sh
cargo test -p kremvax-core
cargo run -p protocol-spike -- /path/to/spike.db
```

## What the spike does

1. Starts an in-process relay (`MockRelay` from `nostr-sdk`'s
   `local-relay` feature).
2. Publishes ten events by three people: a thread in `comp.lang.lisp`
   with four nested replies, one reply written the way a strict NIP-22
   client would, threads in `comp.lang.scheme`, `comp.lang` and
   `sci.math.lean`, and an unrelated web-page comment that reuses the
   `comp.lang` hashtag.
3. Fetches them with the three queries from spec section 6, checks every
   signature, and saves them to a SQLite file.
4. Shuts the relay down and runs the same three queries against the SQLite
   file.
5. Lists the groups under `comp.lang` and rebuilds the thread tree from the
   offline store.

## Results

| Query | Filter | Results |
|---|---|---|
| Threads in `comp.lang.lisp` | `{"kinds":[1111],"#I":["#comp.lang.lisp"]}` | 2: the thread, plus the strict NIP-22 reply |
| Replies to the thread | `{"kinds":[1111],"#E":["<thread-id>"]}` | 4: every reply that names the thread |
| Everything under `comp.lang` | `{"kinds":[1111],"#t":["comp.lang"]}` | 8: three threads, four replies, and the unrelated comment |

The offline queries against SQLite returned the same counts. The
`sci.math.lean` thread correctly appeared in none of them.

The tree rebuilt offline:

```text
alice: Macros vs. functions for DSLs
├─ bob: Functions first, macros when evaluation order matters.
│  └─ alice: Agreed. Do you test macros by expanding them?
│     └─ bob: Yes, with macroexpand-1 in the REPL.
└─ carol: Hygiene is the real question here.  [Hygiene (was: Macros vs. functions)]
   └─ bob: Written by a strict NIP-22 client.
```

The strict NIP-22 reply has no `E` tag, yet it landed in the right place
by following its parent. The changed subject on carol's branch shows up
where it differs from the thread's.

## Findings

1. **rust-nostr 0.45 covers what we need.** Event building, signing,
   filters on uppercase tags (`#I`, `#E`), and an in-process relay for
   tests. Key generation needs the `os-rng` feature of the `nostr` crate.
2. **Classification is required on every query result.** The threads query
   also returns strict NIP-22 replies, and the hierarchy query returns
   unrelated posts that reuse a hashtag. The spec now says so (section 6).
3. **A reply to a thread written by another client needs derived `t`
   tags**, since that thread may have none. The spec now says so (section
   4.2).
4. **We build tags by hand rather than with rust-nostr's
   `CommentBuilder`.** The library can set an explicit root, but writing
   the tags ourselves keeps them identical to the spec's tables, and the
   tests check them tag for tag.

## Storage decision

Use **`nostr-sqlite`** (rust-nostr's SQLite store) for events.

- It indexes single-letter tags in an `event_tags` table, so the same
  filters used with relays work locally.
- It's one ordinary SQLite file with a plain schema (`events`,
  `event_tags`, and tables for deletions), easy to inspect with `sqlite3`.
- It can apply NIP-09 deletion requests itself.

Keep Kremvax's own state (subscriptions, read marks, the outbox, sync
positions) in a **separate SQLite file** that we own. `nostr-sqlite` manages
its schema version with `PRAGMA user_version` and migrations, so adding our
own tables to its file could collide with future upgrades.

LMDB was not tried. SQLite meets the needs and is easier to inspect.

## Not yet tested

Since tested: khatru and public strfry relays. See
`docs/relay-testing.md`.

- **A real relay implementation** such as strfry or nostr-rs-relay.
  `MockRelay` is rust-nostr's own, so a real relay may differ, for example
  in how it indexes uppercase tags or in how many ids it accepts per filter.
- **Public relays.** That means publishing test posts publicly, so it
  waits for an explicit decision.
- **Large threads**, for performance.

## Next

The GUI framework spike (GPUI Kit vs. egui), the other half of Phase 0.
