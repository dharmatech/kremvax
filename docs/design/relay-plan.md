# Asking relays for less: the plan

Date: 2026-12-31. Status: **ranked, and step 1 is built,** on `main` and not
released yet. What is built is under [Done](#done). No other step has a
branch.

This page keeps track of every idea for asking relays for less, one line
each, in the order we would take them.

- [The ranking](relay-ranking.md): the reasons for the order, and what each
  step saves
- [The short check](short-check.md): the design of steps 2 and 3, to review
- [What relays accept in one question](relay-limits.md), and what other
  clients do
- [What Kremvax asks of relays](relay-traffic.md), and
  [what we measured](relay-traffic-measured.md)

Numbers are for one relay and one quiet sync, with nothing new. "Today" is
a real sync on 2026-12-31, with 7 groups and 65 posts: 34 questions, 19.5 KB
up, about 36 KB down. The graphical client makes 288 a day.

## The goal

When nothing is new, a sync costs about the same with 7 groups or 1,000,
and with 60 stored posts or 10,000.

After the first three steps, that holds for the check every 5 minutes, though
each group still adds 78 bytes to what it sends. For the whole sync, groups
stop mattering only with step 7, and stored posts only where a relay offers
negentropy (step 6).

## First

| | Step | What it gets us | Work |
|---|---|---|---|
| 1 | **Tag likes and deletion requests with their group** | Step 2 can ask for them by the group's name. It helps only with what is sent from then on, so it goes first | **Built.** Changes [the protocol](../spec.md#43-group-index-tags) |
| 2 | **A short check between whole syncs:** "anything in my groups since I last asked?", by name, every 5 minutes. Today's sync stays as the **whole sync,** and runs about once a day | 7 questions, 2 KB up, 0.3 KB down, and the same with 10,000 posts. With 1,000 groups: 7 questions, 80 KB up. Likes of your own posts are [asked for by your key](relay-ranking.md#likes-of-your-posts), so they don't wait for the whole sync | Medium |
| 3 | **People: only what changed** since the last check, and someone new whole, once | 2.4 KB down for each person trusted: 2.4 MB with 1,000 | Small, inside step 2 |

With these three, a day of the graphical client is about 0.7 MB and 2,000
questions for each relay, instead of 16 MB and 9,800 (estimate, for 65
stored posts). Two relays would take 3 to 4 seconds to check, instead
of 14.

What they don't save: the whole sync still grows with stored posts, and what
is new comes twice ([more](relay-ranking.md#in-short)).

**After step 3 we stop,** watch `kremvax traffic` for some days, and go back
to [spreading posts](backup-relays.md).

Before step 2 is built, its design is reviewed once more: [the short
check](short-check.md), which has step 3 in it too. Where it differs from
this page, it says so.

## Later, when something calls for it

| | Step | When | What it gets us |
|---|---|---|---|
| 4 | **A cheaper first scan in Browse** | Before we invite many people, or read from more relays | Much of 3.7 MB from Ditto and 0.6 MB from Primal, which one person's took, for 3 new items. Every newcomer pays it, once for each relay. [Three ideas for how](relay-ranking.md#4-a-cheaper-first-scan-in-browse) |
| 5 | **Remembering which relay has which post** | With spreading posts | "Which relays have my posts?" without asking: 87 KB for 64 posts today |
| 6 | **Negentropy for the whole sync** | With spreading posts | "Do we have the same?" for about 1 KB, where a relay offers it. Finds posts that arrived late |
| 7 | **Whole sync: all groups in one question of each kind,** and reading the store once | Someone follows over 20 groups, or holds thousands of posts | 28 of 34 questions become 4. Kremvax's own work stops growing with groups: 43 seconds today, with 100 groups and 10,000 posts |
| 8 | **Staying connected,** with the short check's questions left open | Posts should arrive in seconds | No connecting 288 times a day. Graphical client only |
| 9 | **Not holding questions back** (Nagle's algorithm) | Any time | Time only: 40 ms a question on a local relay |
| 10 | **Asking by branch** when many groups are followed | Hundreds of groups | 80 KB up becomes 1.7. Posts of groups you don't follow come along, and the threads of every hashtag group: a count on Ditto first |
| 11 | **Showing traffic in the graphical client** | Any time | Nothing itself. [Described](relay-traffic.md#showing-it-in-the-graphical-client) |

## Not needed, if the first three are done

| Idea | Why not |
|---|---|
| **One combined question,** of several parts | What saves is asking by name, not combining. khatru counts each part, and answers come mixed |
| **Likes and deletions by kind** (`"#k": ["1111"]`) | Brings those of all of Nostr: 10 to 20 in a quiet check, by our estimate |
| **Likes only when a thread is opened** | With step 1 they come by name. Reading would no longer work offline |
| **Waiting longer** while nothing happens | A quiet check is 2 KB |
| **Sending without a whole sync** | Comes with step 2 in the graphical client: a post or a like is followed by a short check. From the command line it is one cure for [late posts](relay-ranking.md#late-posts) |
| **Asking about groups in turns** | One question can name 2,000 groups |

## What the short check leaves to the whole sync

Most of these were the gaps in the combined question. Now they arrive with
the next whole sync: late, and not never.

1. **Likes and deletions without group tags:** from older versions of
   Kremvax and from other clients. Not likes of your own posts, unless they
   don't say what kind of post they are for.
2. **Replies from other clients** that name their thread and not their
   group. None seen so far.
3. **Likes of your posts that were taken back,** in groups you don't follow.
4. **Posts that reach a relay more than 10 minutes late,** such as one
   written offline, or sent from the command line at the next sync. With the
   graphical client open, they show up to a day late. In a busy group, one
   that is later still can be missed for good, as it can today
   ([more, and what could help](relay-ranking.md#late-posts)).

## Decided

- **Likes and deletion requests are tagged with their group,** from the next
  version on, and with the names above it, as posts are (2026-12-31). Built
  the same day: a like in `comp.lang.lisp` grows by 54 bytes, and a sync
  asks what it asked before.

## For the user to decide

1. Release step 1 by itself, before step 2 is built? Recommended: yes. The
   more people have it by then, the fewer likes come late.
2. How often the whole sync runs by itself. Recommended: when the last one
   is more than a day old, and for the first weeks more than an hour. The
   same for the graphical client, when it starts too, and for `kremvax
   sync`. It also decides how late a post shows that was sent long after it
   was written. If a day is too long: send at once from the command line.
3. Stop there and go back to spreading posts? Recommended: yes, after step
   3, and step 4 before we invite many people, or read from more relays.

[More on each](relay-ranking.md#the-decisions-that-are-the-users).

## Further out

[A relay for Kremvax](relay-traffic.md#further-out-our-own-conventions-and-our-own-relay),
first with ordinary software, then with our own additions between client and
relay. We first want to go as far as we can with Nostr as it is. A draft
for Nostr proposes one of those additions, a number for each event:
[drafts worth watching](relay-limits.md#drafts-worth-watching).

## Done

| What | Where |
|---|---|
| Traffic statistics: `kremvax sync --traffic`, `kremvax traffic` | alpha.27 |
| Asking again what a relay refused, instead of taking it for an empty answer | alpha.26 |
| Older threads by number, for new readers | alpha.27 |
| Step 1: likes and deletion requests tagged with their group | `main`, after alpha.27 |

## How we measure

Every change is measured before and after in the same way, and has to find
the same posts, likes and deletions.

| Tool | What it is for |
|---|---|
| `kremvax sync --traffic`, `kremvax traffic --daily` | Real use |
| `kremvax sync --verbose` | Every question of one sync, in order, and how long its answer took |
| `tools/measure-sync.py` | Made-up groups, posts and people. `--check` counts again from outside |
| `tools/relay-proxy.py` | Every message between Kremvax and a relay |
| `tools/measure-traffic.py` | Kremvax beside other programs |
| Strict [local relays](../relay-testing.md): `khatru-relay -max-limit N`, and those in `tests/unanswered.rs` | What happens when a relay sends only so much, refuses or hangs up |

Tests run on local relays only. On a real relay, the user decides, and runs
the command.

## Related: keeping copies

These are about where posts are kept, not about how much we ask.

- [Backup relays](backup-relays.md), and an archive of all posts, which is
  number 7 there
- A read-only site to browse Kremvax: no page yet
- A third [default relay](../default-relays.md)
