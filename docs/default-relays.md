# Default relays

A new Kremvax identity starts on two public relays:

- `wss://relay.primal.net`, run by Primal
- `wss://relay.ditto.pub`, run by Ditto

You can change yours at any time in Settings, or with `kremvax relay add`
and `kremvax relay remove`. When the defaults change, identities that
already exist keep the relays they have.

This page is how we choose them. If you run a relay and we asked you
about it, this is why.

## What a default has to do

It has to work for someone on their first day, with a brand-new key, on
an ordinary home connection. They haven't chosen the relay, so if it
turns them away, they will think Kremvax is broken.

- **It takes posts from new keys,** without payment, sign-in or a "web
  of trust".
- **It doesn't easily ban ordinary addresses,** including those that an
  internet provider shares among many homes.
- **It keeps posts.** Some relays hold them only in memory.
- **It is separate from the other defaults:** another operator, and
  better still another server and network.
- **It is up nearly all the time,** and its operator can be reached.

We aim for three relays, and at most four. Every relay makes each sync
longer. [NIP-65](https://github.com/nostr-protocol/nips/blob/master/65.md)
suggests two to four of each kind, and the clients we looked at in
December 2026 mostly start people on two to five.

## Adding one

1. **Find out what others know.** See which relays other clients use,
   and above all which they dropped, and why. Search GitHub and Nostr for
   the relay's name with words like "refused", "banned" and "web of
   trust". Uptime pages and the relay's own info document don't say how
   it treats new people.
2. **Ask the operator.** The info document
   ([NIP-11](https://github.com/nostr-protocol/nips/blob/master/11.md))
   gives a public key for direct messages, or another contact. Say what
   Kremvax is, how many people use it and what it sends. For a small
   relay, wait for a yes: no answer isn't one. A large public relay gets
   a friendly note.
3. **Test gently.** Use one new key, and post a thread, a reply and a
   like in `test.kremvax`. Say in the post that it is a Kremvax test,
   with a link, and let it expire after a day. Check after ten minutes
   that everything is still there. Repeat on two other days, delete the
   posts, and stop if the relay refuses one.
4. **Write down the decision,** with the date and the reasons, in
   [Testing against real relays](relay-testing.md).

Everything else is tested on a local relay, as the [Nostr developer
guide](https://nostrcg.github.io/devguide/guides/testing) asks.

## Removing one

Once a month, look for new reports about the current defaults. Take one
out if it turns new people away, if it is down for days, or if its
operator asks. Don't wait to be certain: it is a small change, and nobody
who already uses the relay loses it.

It can come back when:

- the cause is known, and fixed for everyone, not only for whoever
  reported it;
- ordinary use of Kremvax is well within the relay's limits;
- a month or two has passed without new reports.

## Why these rules

Two relays taught us most of this in December 2026:

- **`nos.lol`** is a default in many clients, and uptime pages showed it
  at 100% while it didn't answer one of our home networks
  ([issue #9](https://github.com/dharmatech/kremvax/issues/9)). Being up
  isn't the same as being reachable for everyone.
- **`offchain.pub`** passed our tests and was a default for one version.
  Then we found that many projects had seen it refuse new keys, on and
  off ([what we found](relay-testing.md#offchainpub-removed-2026-12-22)).
  One short test isn't enough, and we should have searched first.
