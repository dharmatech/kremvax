# What we measured of Kremvax's traffic

Date: 2026-12-30, on relays on one computer. The numbers behind
[What Kremvax asks of relays](relay-traffic.md), which has what they mean.

## The short check

Measured on 2026-12-31. Since alpha.28, a quiet sync is a [short
check](short-check.md): **8 questions in every case,** and the same data
with 64 stored posts or 10,000.

| A quiet sync, one relay | Before: questions, KB up, KB down | Now |
|---|---|---|
| 7 groups, 64 posts | 32, 16, 24 | 8, 2.1, 0.3 |
| 7 groups, 10,000 posts | 143, 1,651, 49 | 8, 2.1, 0.3 |
| 100 groups, 1,000 posts | 404, 228, 338 | 8, 9.4, 0.3 |
| 1,000 groups, 10,000 posts | 4,004, 2,276, 3,365 | 8, 79.8, 0.3 |
| 7 groups, 10 people trusted | 37, 172, 61 | 8, 4.1, 1.5 |
| 7 groups, 1,000 people trusted | 54, 440, 2,424 | 18, 138, 0.8 |

Kremvax's own work in those is less than a second, also with 1,000 groups and
10,000 posts, where it took 9 minutes.

**The whole sync,** once a day, asks what every sync asked before, and the 8
questions more. Each of these finds the same new items as before:

| What (3,000 posts, 7 groups) | Before: questions, KB down | Now | New items |
|---|---|---|---|
| The first sync | 90, 5,011 | 98, 5,011 | 4,020 |
| After 1 day away | 61, 224 | 71, 429 | 141 |
| After 7 days | 73, 1,433 | 83, 1,638 | 1,105 |
| After 20 days | 90, 4,041 | 101, 4,320 | 3,196 |

After a day or more, what the last day brought comes twice: once by name, and
once with the group.

The rest of this page is from before.

## A quiet sync

One quiet sync, with nothing new, and one relay. The graphical client made
12 an hour. Now this is the whole sync, once a day.

**Questions**

| Posts stored | 7 groups | 100 groups | 1,000 groups |
|---|---|---|---|
| 64 | 32 | 296 | 1,196 |
| 1,000 | 34 | 404 | 4,004 |
| 3,000 | 59 | 404 | 4,004 |
| 10,000 | 143 | 404 | 4,004 |

**KB up**

| Posts stored | 7 groups | 100 groups | 1,000 groups |
|---|---|---|---|
| 64 | 16 | 59 | 210 |
| 1,000 | 169 | 228 | 809 |
| 3,000 | 498 | 554 | 1,135 |
| 10,000 | 1,651 | 1,696 | 2,276 |

**KB down**

| Posts stored | 7 groups | 100 groups | 1,000 groups |
|---|---|---|---|
| 64 | 24 | 96 | 135 |
| 1,000 | 24 | 332 | 1,472 |
| 3,000 | 25 | 336 | 2,830 |
| 10,000 | 49 | 336 | 3,304 |

**Kremvax's own work, in seconds,** apart from waiting for the relay. Up to
six of these ran at the same time, so they are rougher than the rest.

| Posts stored | 7 groups | 100 groups | 1,000 groups |
|---|---|---|---|
| 64 | 0.03 | 0.3 | 1.9 |
| 1,000 | 0.4 | 3.9 | 27 |
| 3,000 | 2.1 | 22 | 94 |
| 10,000 | 6.9 | 43 | 383 |

**People trusted** (7 groups, 1,000 posts, each trusting 10 others)

| People | Questions | KB up | KB down |
|---|---|---|---|
| 0 | 34 | 169 | 24 |
| 10 | 37 | 172 | 61 |
| 100 | 38 | 196 | 265 |
| 1,000 | 54 | 440 | 2,423 |

## When there is something new

| What (3,000 posts, 7 groups) | Questions | KB up | KB down | New items |
|---|---|---|---|---|
| Quiet sync | 59 | 498 | 25 | 0 |
| After 1 day away | 61 | 501 | 222 | 141 |
| After 7 days | 73 | 590 | 1,416 | 1,105 |
| After 20 days | 90 | 724 | 3,992 | 3,196 |
| The first sync | 90 | 724 | 4,951 | 4,020 |

This part is healthy: 1.3 KB for each new item, most of which is the item.
It grows with what is new.

**Browse,** looking for groups:

| Groups / posts on the relay | First scan: questions, KB down | Again: questions, KB down |
|---|---|---|
| 7 / 1,000 | 11, 1,568 | 4, 5 |
| 1,000 / 1,000 | 22, 2,223 | 10, 11 |
| 7 / 10,000 | 29, 15,408 | 4, 14 |
| 1,000 / 10,000 | 40, 16,145 | 10, 15 |

- **The first scan** fetches every post of the last 90 days, whole, only to
  count them: 1.6 KB each. It grows with everything anyone writes, so it
  doesn't scale. Since [older threads](relay-traffic.md#older-threads) it
  takes the newest 2,000 posts for each question instead, however old: with
  7 groups and 10,000 posts, 19 questions and 10,233 KB.
- **Later scans** ask one question for each top-level name, 8 here, and get
  what is new in every group. They do scale.

## Two things found on the way

- **A refused question could lose posts.** Until alpha.25, Kremvax took a
  relay's "slow down", or a connection lost in the middle of an answer, for
  the end of the answer, and said nothing. Replies and older threads could
  stay missing, unless another relay had them. Alpha.26 fixed it: such
  questions are asked again at the next sync, and the statistics count them
  as unanswered.
- **40 milliseconds lost per question.** Before each question, Kremvax tells
  the relay that it is done with the last one. The system then holds the
  question back until the relay's computer confirms that message
  (Nagle's algorithm). On this computer a quiet sync with 7 groups takes
  1.4 seconds with that, and 0.6 without. How much it costs on a real relay
  isn't measured.

## How to measure

- `kremvax sync --traffic` shows what one sync asked, and `kremvax traffic`
  what a day of them did.
- `tools/measure-sync.py` measured everything on this page. It starts a
  khatru relay, fills it, and syncs a throwaway identity. `--all` takes two
  minutes, `--largest` five, and `--check` counts everything twice. `--whole`
  adds a whole sync with nothing new.
- `tools/relay-proxy.py` is the second count, from outside. It agreed on
  every question, item and byte.
- `tools/measure-traffic.py` counts what whole programs send and receive,
  Kremvax or any other, with what connections and encryption add.
- After a change, compare the tables, and check that the old and the new
  way find the same posts, likes and deletions.

The made-up posts are the size of the real ones on 2026-12-30: 1.1 KB for a
post, 0.6 for a like, 1.2 for a profile. One post in ten starts a thread,
and one in three has a like.

Only relays on this computer are used for this. Anything on a real relay is
tried by hand, by whoever decides to.
