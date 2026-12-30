# Testing against real relays

Date: 2026-12-13

## Question

Phase 1 was tested only against rust-nostr's own in-process relay. Does
Kremvax work with an independent relay implementation, and what do real
relays do differently?

## What was tested

[khatru](https://github.com/fiatjaf/khatru) v0.19.1, the Go relay
framework behind many newer public relays, with two of its storage
backends: LMDB (the default cap of 1,500 events per request, and a cap
of 200) and Badger. The relay program is in `tools/khatru-relay`.

The tests are in `crates/kremvax-client/tests/real_relay.rs`. They run
against any relay named by `KREMVAX_TEST_RELAY`, and post to a new group
under `test.kremvax` each run:

1. Every tag Kremvax queries is indexed: `#I`, `#E`, `#e` and `#t`.
2. Three people hold a nested discussion with a changed subject and a
   deletion, and a newcomer fetches it.
3. A 300-reply thread from two days ago arrives whole (several replies
   share each second), a reply in strict NIP-22 style pulls in its
   40-day-old parent and thread, and a second sync finds nothing new.
4. A group name of the longest allowed length can be queried.

All four pass on every configuration above.

## Findings

1. **Uppercase tags are indexed.** The `#I` and `#E` queries the spec
   relies on work on khatru, as on rust-nostr's relay.
2. **Relays answer a too-large `limit` with a much smaller page.** When a
   request's `limit` is above khatru's cap, its stores do not clamp it:
   they send a quarter of the cap. With a cap of 200, a request for 500
   got 50 events. Kremvax first paged only when a response had 100 or
   more events, so it got 50 of 300 replies and thought it was done. It
   now pages whenever a response has 20 or more (spec section 7).
3. **Long tag values are not indexed.** khatru's LMDB and Badger stores
   skip tag values longer than 100 characters. A group name of 128 bytes
   (the old limit) made its `#comp...` identifier 129 characters, and the
   group could not be queried at all. The limit is now 99 bytes (spec
   section 3.1).
4. **Relays rate-limit.** rust-nostr's standalone relay accepts 60 events
   a minute per connection by default and answers faster senders with
   `rate-limited: slow down`. Kremvax already keeps such posts in the
   outbox and retries at the next sync.
5. **Relays honor deletion requests.** After a deletion request, khatru no
   longer serves the post. People who already had it see a "deleted"
   placeholder; a newcomer never sees the post at all. Both fit the spec.

## Public relays

Tested the same day, with the user's OK, on three public relays. All
three run strfry. Only the small tests ran (1, 2 and 4 above, about ten
events per relay), from throwaway keys, in fresh `test.kremvax` groups;
the 300-reply test would look like spam. After each test, its
identities sent deletion requests for everything they had posted.

| Relay | Software | Result | After deletion requests |
|---|---|---|---|
| `nos.lol` | strfry 1.1.3 | all three tests pass | 0 test events served |
| `relay.primal.net` | strfry 1.1.3 | all three tests pass | 0 test events served |
| `relay.damus.io` | strfry 1.1.0 | longest-name test passes; the others could not connect | 0 test events served |

Findings:

1. **strfry indexes every tag Kremvax queries**, uppercase included, and
   99-byte group names. Threads, nested replies, changed subjects and
   deletion work end to end through public strfry relays.
2. **Public relays honor deletion requests.** Every test event they had
   received was gone afterwards.
3. **Busy relays refuse connections.** `relay.damus.io` answered most
   websocket connections with "503 Service Unavailable" (through
   Cloudflare), while its info document loaded normally, and accepted
   some. Kremvax treats such a relay as not reached for that sync: its
   posts stay in the outbox if no other relay accepts them.
4. **Limits differ.** All three cap requests at 500 events. `nos.lol`
   accepts messages up to 128 KiB, `relay.primal.net` allows only 20
   open subscriptions per connection (Kremvax uses one at a time).

Decision: `nos.lol` and `relay.primal.net` became the relays `kremvax
init` starts with when no relays are given (`DEFAULT_RELAYS` in
`kremvax-client`). The next section changes that.

## New default relays (2026-12-22)

`nos.lol` stopped answering one home network while it stayed up for
others, most likely because of an automatic ban of its address
([issue #9](https://github.com/dharmatech/kremvax/issues/9)). Someone
whose address is banned would meet an error at their first sync, so other
relays were tried in its place.

Read first, without posting. Each relay was connected to six times, then
asked for posts like Kremvax's (kind 1111, `K` is `#`, under `comp`,
`nostr` or `test`) from the last 90 days:

| Relay | Software | Connected | Posts |
|---|---|---|---|
| `relay.primal.net` | strfry 1.1.3 | 6 of 6 | 19 |
| `relay.ditto.pub` | ditto-relay 2.5.2 | 6 of 6 | 21 |
| `offchain.pub` | strfry 1.1.3 | 6 of 6 | 1 |
| `nostr.bitcoiner.social` | strfry 1.1.3 | 6 of 6 | 4 |
| `relay.nostr.net` | strfry 1.1.2 | 6 of 6 | 5 |
| `nostr.oxtr.dev` | strfry 1.0.4 | 6 of 6 | 1 |
| `relay.damus.io` | strfry 1.1.0 | 3 of 6 | 5 |

Then, with the user's OK, the small tests ran on two of them: tests 1, 2
and 4 above, and the one for likes, added since. That is ten posts for
each relay, with the profiles, likes, trust list and deletion requests
that go with them.

| Relay | Result | After deletion requests |
|---|---|---|
| `relay.ditto.pub` | all four tests pass | 0 test events served |
| `offchain.pub` | all four tests pass | 0 test events served |

Decision: `kremvax init` starts with `relay.primal.net`,
`relay.ditto.pub` and `offchain.pub`.

- **Three, so that losing one leaves two.** They have three operators.
  The first two are both behind Cloudflare, and `offchain.pub` is not.
- **Not `nostr.bitcoiner.social`:** it has the operator key of
  `offchain.pub`, on the same network. **Not `nostr.mom`:** it is on the
  same server as `nos.lol`, and stopped answering with it.
- **Identities made before this keep their relays.** They share
  `relay.primal.net` with new ones. `kremvax relay add` adds the others.
- **`nos.lol` can come back** once issue #9 is settled.

### `offchain.pub` removed (2026-12-22)

`offchain.pub` was a default in v0.1.0-alpha.15 only. It is up nearly all
the time, but it often refuses keys it doesn't know, with "pubkey is not
in our web of trust", and everyone new to Kremvax has such a key. Two
projects measured about 15 events from one address before that starts
([korri](https://github.com/korri-os/korri/issues/338),
[Splittio](https://github.com/HomoHabilis/Splittio/pull/7)).
`nostr.bitcoiner.social`, from the same operator, does the same.

The tests above missed it. They ran once and read everything back at
once, the refusals come and go, and the relay's info document doesn't
mention the rule. No post is lost by it, since a post goes to the other
relays too, but Kremvax doesn't say that one relay refused it.

Decision: `kremvax init` starts with `relay.primal.net` and
`relay.ditto.pub`. A search found no reports of `relay.ditto.pub`
refusing new keys. Both are behind Cloudflare, so a third relay
somewhere else would still help. [Default relays](default-relays.md) has
how we choose them since.

## Reproducing

```sh
cd tools/khatru-relay && go build && cd ../..
tools/khatru-relay/khatru-relay -path /tmp/khatru-db &
KREMVAX_TEST_RELAY=ws://127.0.0.1:7778 cargo test -p kremvax-client --test real_relay
```

`-store badger` selects the Badger backend, and `-max-limit N` sets the
cap. Building needs Go 1.24 or newer and a C compiler (for LMDB).
Without `KREMVAX_TEST_RELAY`, the tests are skipped.

To run against a public relay (this publishes test posts there, so ask
its operator first; [Default relays](default-relays.md) has a gentler
test):

```sh
KREMVAX_TEST_RELAY=wss://relay.example KREMVAX_TEST_TIMEOUT=10 \
  cargo test -p kremvax-client --test real_relay -- --nocapture --test-threads=1 --skip history
```

## Not yet tested

- **nostr-rs-relay**, which needs `protoc` to build.
- **Paging on a public relay.** The 300-reply test ran only locally.
- **Likes on `relay.primal.net`.** It was tested before they were added.
