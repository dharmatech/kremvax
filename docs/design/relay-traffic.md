# What Kremvax asks of relays

Date: 2026-12-30. Status: measured; nothing decided or built yet.

We want Kremvax to be a good guest on other people's relays, and to stay
one as people follow more groups and keep more posts. This page has what a
sync asks today, how that compares, and what could be better.
[Backup relays](backup-relays.md) is about keeping copies of posts.

## What a sync asks today

The graphical client syncs when it starts, every 5 minutes, and after each
post. Each time it connects again, asks one question after another, and
hangs up. Per relay that is:

- **4 questions for each group:** new threads, new replies to the threads
  it knows, likes, and deletion requests;
- **6 more:** replies to you, posts in your threads, profiles (2) and
  trust lists (2).

With 7 groups that is 34 questions. A quiet sync, with nothing new, on a
relay on the same computer (alpha.25):

| Posts stored | Questions | KB up | KB down |
|---|---|---|---|
| 64 | 34 | 19 | 32 |
| 1,000 | 34 | 169 | 24 |
| 3,000 | 59 | 498 | 25 |

- **The upload grows with every post ever stored.** Each sync lists the
  ids of all of them, once to ask for likes and again for deletions. At
  3,000 posts those lists are 95% of the upload.
- **The download is repetition.** Each question looks back 10 minutes
  before the newest answer, so the same posts and likes come every time.
- **It is slow.** With two real relays a sync took 12 seconds, nearly all
  of it waiting for one answer after another.

## What relays limit

| Relay software | Limit |
|---|---|
| khatru's recommended defaults | 100 questions at once, then 20 a minute; 100 new connections, then one every 5 minutes |
| nostream's defaults | 240 messages a minute |
| Noteguard's example | 5 MB of downloads a minute |

We are well inside these today. With 24 groups, one sync asks more than 100
questions.

## Beside another client

Amethyst 1.22.2 and Kremvax, opened together and left alone for 10.5
minutes, on one computer with one person's accounts:

| | Kremvax | Amethyst |
|---|---|---|
| KB up, in all | 130 | 389 |
| KB down, in all | 241 | 8,940, pictures included |
| Connections opened | 6 | 200 |
| One relay in 5 quiet minutes, KB up | 22 | 0.5 |
| One relay in 5 quiet minutes, KB down | 40 | 0.3 |

Amethyst kept about 37 connections open, probably most of them to relays.
It asks once and leaves the question open, and the relay sends new posts as
they come: that is how Nostr is meant to work
([NIP-01](https://github.com/nostr-protocol/nips/blob/master/01.md)). It
loads likes only for what is on screen. Primal's apps read mostly from
Primal's own server. We found no published figures for any client.

So Kremvax asks little in all, and a lot of each relay when nothing is
happening.

## What we could do

1. **Traffic statistics in Kremvax.** An option that shows, for each relay,
   how many questions a sync asked, of which kind, and the data each way.
   Every question goes through one function
   (`RelayPass::request` in `sync.rs`), and the library already counts
   bytes. It lets us prove that a change helps, and anyone can check us.
2. **One combined question.** A question can have several parts, and a part
   can name several groups. Likes and deletions can be asked for by the
   kind of post they are about (`"#k": ["1111"]`) and a date, instead of by
   the id of every post. A sketch of this was one question of 779 bytes,
   whatever the number of posts, tried on khatru only.
   - The `k` tag is optional for likes (NIP-25). All 46 likes in one
     person's store had it. Likes without it could be asked for when a
     thread is opened.
   - It brings likes of other clients' comments too. How many is not known,
     and needs a look at a real relay.
   - Kremvax remembers a position per group, so that a new group can look
     back 30 days. A combined question needs another way to do that.
3. **Staying connected.** Ask once, and leave the question open. New posts
   arrive in seconds, and quiet relays are left in peace. The command-line
   tool would go on syncing as now.
4. **Asking by hierarchy.** Every Kremvax post is tagged with the names
   above its group, so `comp` finds everything under it, however many
   groups that is. It also finds groups you don't follow, and posts of
   other clients with that hashtag. So: name the groups when few are
   followed, and the branch when most of it is.
5. **Negentropy** (NIP-77) compares two sets, and answers "do we have the
   same?". It suits "did I miss anything?", such as a post that reached a
   relay late, better than "anything new?": the two sets must be the same,
   and a relay has likes and posts we don't want. "Anything since 15:40?"
   is as short, and every relay understands it. Primal's relay has
   negentropy switched off.
6. **Older threads for new readers.** The first sync of a group looks back
   30 days, and Browse 90. Kremvax's first posts are from 2026-12-14, so
   from about 2027-01-13 someone who subscribes misses the oldest threads.
   Not about traffic, but it is the same code as 2.
7. **Remembering who has what.** A sync sees which relay each post came
   from, and forgets it. Keeping it would answer most of "which of my
   relays have my posts?" for free.

Not needed: asking about groups in turns, a few each time. One question can
name hundreds of groups.

## Further out: our own conventions, and our own relay

The options above use Nostr and its relays as they are, and come first. If
they aren't enough, there is more to gain in steps, each asking more of
others than the last:

1. **Better tags, on any relay.** Likes and deletion requests name a post,
   but not its group. If Kremvax tagged them with the group and the names
   above it, as it does posts, then one short question, "anything new under
   `comp`?", would bring posts, likes and deletions together. Relays need no
   change, and clients ignore tags they don't know. Events can't be changed
   once published, so older likes would stay as they are.
2. **A relay for Kremvax, with ordinary software.** It holds only Kremvax's
   events, keeps them for good, and has negentropy on. There, "do we have
   the same?" has a useful answer, since nothing else is in the way.
3. **Something new between Kremvax and its relays.** Usenet's servers had
   good answers to the same questions:
   - *A number for each event, in the order it arrived.* "Anything after
     4,812?" is exact and tiny, and misses nothing that came late.
   - *Headers without bodies,* to list a large group quickly.
   - *A summary of all groups* for Browse, instead of a scan.

What must hold for 2 and 3:

- **Optional.** Kremvax works on any Nostr relay, and is only faster on
  one that offers more. The relay says so in its info page.
- **Ordinary events.** Posts stay plain Nostr events, so they can be copied
  anywhere and read by other clients.
- **Not the only one.** Anyone can run such a relay. If everyone needed
  ours, we would have a central server again.
- **Shared.** What helps others too is proposed as a NIP.

When: after 1 to 3 of the list above, and when the numbers show what still
costs too much. A combined question that stays open may leave little to
gain while nothing is happening. Coming back after weeks away, and Browse
with thousands of groups, are likelier to need more.

## How to measure

- `spikes/relay-proxy.py` counts the questions of each kind between
  Kremvax and a relay on this computer.
- `cargo run -p kremvax-relays --example fill-relay` fills that relay with
  made-up posts.
- `spikes/measure-traffic.py` counts what whole programs send and receive,
  Kremvax or any other.
- Measure a sync with nothing new, with 64, 1,000 and 3,000 posts. Then
  check that the old and the new way find the same posts, likes and
  deletions.

Only relays on this computer are used for this. Anything on a real relay is
tried by hand, by whoever decides to.
