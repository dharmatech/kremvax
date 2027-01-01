# Asking relays for less: the plan

Date: 2026-12-31. Status: a list of candidates, **not ranked yet**. Only
what is under [Done](#done) is built. None of the rest has a branch.

This page keeps track of every idea for asking relays for less, one line
each. [What Kremvax asks of relays](relay-traffic.md) explains them, and
[what we measured](relay-traffic-measured.md) has the numbers.

"New" marks an idea that isn't on those pages yet, or only in passing.
Numbers are for one relay and one quiet sync, unless the line says
otherwise. "Today" is a real sync on 2026-12-31, with 7 groups: 34
questions, 19.5 KB up, about 35 KB down.

## Making a quiet sync cheaper

| Candidate | What it saves | What it needs first | Status |
|---|---|---|---|
| **One combined question** for all groups | 28 of today's 34 questions are 4 for each group. They become one, and the ids of stored posts no longer go up | An answer to [three gaps](#gaps-in-the-combined-question), and how large a question relays take | Brief written, not started |
| **Likes only when a thread is opened** | Part of the 13.9 KB up that likes and deletions take today | How likes of your own posts still arrive, and what you see offline | New |
| **Asking less about people** you trust | Most of 2.4 KB down for each person: 2.4 MB with 1,000 | A choice: ask less often, or only for what changed since a date | New |
| **Asking by hierarchy** when many groups are followed | Names a branch instead of every group in it. Browse finds what is new in 1,000 groups with 10 questions | The combined question, and how much comes along that we don't want | Not started |
| **Tagging likes and deletions with their group** | One short question could bring posts, likes and deletions | A change to [the protocol](../spec.md). Helps only with what is sent from then on | Not started |

## Syncing less often

| Candidate | What it saves | What it needs first | Status |
|---|---|---|---|
| **Staying connected,** with the question left open | The 12 syncs an hour. Posts arrive in seconds | The combined question. Graphical client only | Not started |
| **Waiting longer** while nothing happens | Some of the 12 syncs an hour. New posts show up later | How many syncs are quiet: `kremvax traffic --daily` | New, not discussed |
| **Sending without a whole sync** | A whole sync each time you post, like, or change whom you trust | Nothing | New, not discussed |

## Checking that nothing is missing

| Candidate | What it saves | What it needs first | Status |
|---|---|---|---|
| **Negentropy now and then** | No traffic. Finds missed posts for about 1 KB | A relay that offers it. Primal's doesn't | Not started |
| **Remembering which relay has which post** | Asking a relay for it: 87 KB for 64 posts | Nothing | Not started |

## Kremvax itself

| Candidate | What it saves | What it needs first | Status |
|---|---|---|---|
| **Reading the store once,** not once for each group | No traffic, but Kremvax's own work: 43 seconds with 100 groups and 10,000 posts | Nothing, but it is the same code as the combined question | New |
| **Showing traffic in the graphical client** | Nothing itself. People can see what they use | Nothing | [Described](relay-traffic.md#showing-it-in-the-graphical-client), not started |
| **A cheaper first scan in Browse** | Much of 10 MB, once for each relay, with 10,000 posts there. They come whole, only to be counted | An idea for how | New, not discussed |

## Further out

[A relay for Kremvax](relay-traffic.md#further-out-our-own-conventions-and-our-own-relay),
first with ordinary software, then with our own additions between client and
relay. We first want to go as far as we can with Nostr as it is.

## Gaps in the combined question

The first sketch asks for likes and deletions by `"#k": ["1111"]`, and for
replies by their group. It would miss:

1. **Likes taken back.** They are deletion requests with `k` = `7`, not
   `1111`, and asking for `7` brings those of all of Nostr.
2. **Replies from other clients** that don't name their group. Today they
   are found by the id of their thread.
3. **Likes without a `k` tag,** which is optional. In one person's store all
   likes of Kremvax posts had it, but only 1,557 of 2,496 reactions of all
   kinds did ([Likes](../likes.md)).

## Done

| What | Where |
|---|---|
| Traffic statistics: `kremvax sync --traffic`, `kremvax traffic` | alpha.27 |
| Asking again what a relay refused, instead of taking it for an empty answer | alpha.26 |
| Older threads by number, for new readers | alpha.27 |

## Turned down

- **Asking about groups in turns,** a few at each sync. One question can
  name hundreds of groups.

## How we measure

Every change is measured before and after in the same way, and has to find
the same posts, likes and deletions.

| Tool | What it is for |
|---|---|
| `kremvax sync --traffic`, `kremvax traffic --daily` | Real use |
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
