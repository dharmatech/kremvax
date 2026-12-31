# kremvax-relays

An experiment, started 2026-12-30: which of your relays have the posts
Kremvax holds on this computer? It is a separate program, so that ideas
can be tried without touching `kremvax` or `kremvax-gui`. It isn't in the
releases or in CI.

```
cargo run -p kremvax-relays -- status
cargo run -p kremvax-relays -- check relay.example
```

- `status` shows what earlier checks found. It asks no relay anything.
- `check` asks one relay in your Kremvax settings. It first says what that
  costs the relay, and waits for your yes.

It never sends a post, never tries again by itself, and only reads
Kremvax's files. It doesn't read the secret key. Results are kept in
`~/.local/share/kremvax-relays/checks.json`, or in `relay-checks.json`
under `--home DIR`.

## How it asks

1. **Negentropy** (NIP-77), if the relay offers it: the two sides compare
   fingerprints. It takes a few KB, and also finds posts the relay has and
   you lack.
2. **By id**, if not: 200 ids to a request, and the relay sends back the
   posts it has. For 64 posts that is one request and about 87 KB. Up to 5
   requests go out a second apart, more go out ten seconds apart.

A relay that turned out not to offer negentropy is asked by id from then
on. A relay that refuses either question is left alone.

Many relays send at most 500 posts to a request, and some fewer, without
saying so. So posts that don't come are asked about once more before they
are called missing.

## What counts

- Threads and replies in the groups you follow, and in groups under them.
  One-word groups are left out: most of what relays have there isn't from
  Kremvax.
- Not posts deleted by their author, nor posts and threads you muted.
- "Has all" means all that *you* have. It says nothing about posts you
  never saw, except where negentropy finds some.
- An answer is about that moment. A relay can drop posts later.
- Which posts are yours is known only once someone has replied to you.

## The code

`local` reads Kremvax's files, `ask` asks a relay, `results` keeps the
answers and `report` puts them into words. `local` and `ask` don't depend
on the other two, so they could move into `kremvax-client`.

```
cargo test -p kremvax-relays
```

The tests use relays on this machine only, one of them scripted to refuse,
hang up and cut answers short.
