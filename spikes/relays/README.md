# kremvax-relays

An experiment, started 2026-12-30: which of your relays have the posts
Kremvax holds on this computer? It is a separate program, so that ideas
can be tried without touching `kremvax` or `kremvax-gui`. CI tests it, but
it isn't in the releases. Once we know what is worth keeping, that moves
into `kremvax`, probably starting with `check`, beside `kremvax relay add`.

```
cargo run -p kremvax-relays -- status
cargo run -p kremvax-relays -- check relay.example
cargo run -p kremvax-relays -- add ws://127.0.0.1:7777
cargo run -p kremvax-relays -- send ws://127.0.0.1:7777 comp.lang.lisp
```

- `status` shows what earlier checks found. It asks no relay anything.
- `check` asks one relay in your Kremvax settings, or a backup relay. It
  first says what that costs the relay, and waits for your yes.
- `add` and `remove` keep a list of backup relays. Only this program uses
  them, so adding one doesn't make Kremvax post to it.
- `send` sends a backup relay your posts in one group, those it lacks. It
  asks twice: before it finds out what is missing, and before it sends.
  For now it sends only to relays on this computer and to the few named in
  `OPEN_TO` in `src/send.rs`: `nostr.data.haus`, since 2026-12-30.

It never tries again by itself, and only reads Kremvax's files. It doesn't
read the secret key. Results are kept in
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
on. One that gave no answer at all to it is asked by id for a day, since it
may only have been busy: `check RELAY --negentropy` tries again, and waits
up to 30 seconds. A relay that refuses either question is left alone.

Many relays send at most 500 posts to a request, and some fewer, without
saying so. So posts that don't come are asked about once more before they
are called missing.

## How it sends

One post at a time, waiting for the relay's answer: 5 at once, then one
every 2 minutes. 13 posts take about 16 minutes, and 64 about 2 hours.

- **Why so slowly:** Nostr has no message for several posts, and relays
  limit how many posts an address sends, whatever their size. The
  strictest default we found is khatru's: 10 at once, then 2 every 3
  minutes. Relays that sync with each other go much faster, but their
  operators know each other.
- **It stops at the first refusal,** or when no answer comes, and the next
  post then waits 12 minutes. Some relays ban an address that goes on after
  being refused.
- **Stopping it is safe.** It asks again what is missing, so running it
  again goes on from there, and no faster than before.
- **Only your own posts,** unless you say `--everyone`.
- **Not sent:** expired posts, and those marked for their author alone to
  send (NIP-70).
- **Deletions follow.** If the relay still has a post whose author deleted
  it, it is sent the request to delete it.

`--most N` sends at most N posts, the oldest first. Run it again later for
the next ones.

`--every SECONDS` changes the 2 minutes, for trying things out. Only relays
on this computer are sent posts faster.

To try it, start a relay on this computer that forgets everything when it
stops:

```
cargo run -p kremvax-client --example local-relay
```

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

`local` reads Kremvax's files, `ask` asks a relay, `send` sends to one,
`results` keeps the answers and `report` puts them into words. The first
three don't depend on the other two, so they could move into
`kremvax-client`.

```
cargo test -p kremvax-relays
```

The tests use relays on this machine only, one of them scripted to refuse,
hang up, stay silent and cut answers short.
