# Backup relays

Date: 2026-12-30. Status: an experiment, in a separate program,
`kremvax-relays` ([its README](../../spikes/relays/README.md)). Nothing in
Kremvax itself has changed.

Kremvax's posts live on a few public relays that promise nothing about how
long they keep them, and Kremvax never checked. We want people to see where
their posts are, and to be able to keep copies in more places.

## What we learned

- **Asking which posts a relay has.** Negentropy (NIP-77) takes about 1 KB
  and works both ways, but not every relay offers it. The other way is to
  list the ids, 200 to a request; the relay sends back the posts it has. 64
  posts are about 87 KB.
- **More than 500 ids in a request makes posts look missing,** since many
  relays send at most 500 back. And without a `limit`, some send only 100.
- **A relay's info page doesn't settle whether negentropy works.** 77 must
  be in its list of features; the version number beside it means nothing.
  khatru 0.19.1 lists it and doesn't understand the question.
- **Sending is one post at a time.** Nostr has no message for several, and
  relays limit how many posts an address sends, not how large they are.
  khatru's recommended defaults are 10 at once, then 2 every 3 minutes. We
  send 5, then one every 2 minutes, and stop at the first refusal.
- **What not to pass on:** posts tagged `-` (NIP-70: only their author may
  send them), expired posts, and those of people you muted. Requests to
  delete a post go along, or a deleted post lives on in the copy.
- **Others do this too:** `amy sync --up` from Amethyst, `strfry sync`,
  `nak sync`, and Primal for paying users. The [Nostr developer
  guide](https://nostrcg.github.io/devguide/relays/sync-tools) calls
  pushing posts to every relay spam, so: a few chosen ones.
- **A relay for Kremvax only** must also take profiles (kind 0), deletion
  requests (5), likes (7) and trust lists (30000), not just posts (1111).
- **A home relay behind Cloudflare Tunnel** shares Cloudflare with both
  default relays, so it adds less independence than it seems.

## What was tried

- `relay.primal.net` and `relay.ditto.pub` each had all 64 posts that one
  person's Kremvax held.
- `nostr.data.haus` took 11 posts by their own author, a few at a time, and
  had them when asked. Its operator wasn't asked first, as the number was
  so small. Whether it keeps them will show in the weeks to come.

## What we could do

1. **See whether posts are kept:** `check nostr.data.haus` on 2026-12-31
   and about 2027-01-06. It should have at least those 11.
2. **Send the rest of one's own posts** there, and ask other authors
   whether they want theirs copied.
3. **Check one group, or the last 30 days.** Of no use yet: 200 posts still
   fit in one request.
4. **Show it in Kremvax:** for each relay in Settings, how many of your
   posts it has. Easier once syncs remember who has what
   ([Relay traffic](relay-traffic.md)).
5. **Backup relays in Kremvax,** filled slowly by themselves.
6. **A guide to running your own relay,** and a list of relays whose
   operators are glad to have copies.
7. **Exporting everything** to a file that anyone can load. Built:
   [`kremvax export`](post-archive.md).
8. **A check that anyone can run,** to compare notes: "this is what my
   relays have, what do yours say?" Someone who missed posts would see it.
   `check` is close, but:
   - It says how many posts a relay has that you lack only where negentropy
     works, so on `relay.ditto.pub` and not on `relay.primal.net`. There,
     it could ask for everything in your groups since a date, as a first
     sync does.
   - It gives a number. It should say which posts, and offer to fetch them.
   - Numbers compare only between people who follow the same groups, so it
     should count for each group.
   - It isn't in the downloads.

Before 5, many people's clients would ask the same relays the same things.
They should wait a day before copying a new post, start at random times, and
ask first, so that the first one does the work.
