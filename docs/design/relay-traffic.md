# What Kremvax asks of relays

Date: 2026-12-30. Status: measured, and Kremvax can now show its own
traffic. [Older threads](#older-threads) are built, and since alpha.28 most
syncs are [short checks](short-check.md) of 8 questions. What this page calls a
sync is the whole sync now, which runs once a day.

We want Kremvax to be a good guest on other people's relays, and to stay
one as people follow more groups and keep more posts. This page has what a
sync asks today, what that grows with, how it compares, and what could be
better. [Backup relays](backup-relays.md) is about keeping copies of posts.

## In short

A quiet sync, with nothing new, should cost next to nothing. Today it
costs more with every group, every post ever stored and every person
trusted. **It works for tens of groups, not for thousands.**

| A quiet sync, one relay | Questions | KB up | KB down |
|---|---|---|---|
| 7 groups, 64 posts, about what we have | 32 | 16 | 24 |
| 7 groups, 10,000 posts | 143 | 1,651 | 49 |
| 100 groups, 1,000 posts | 404 | 228 | 332 |
| 1,000 groups, 10,000 posts | 4,004 | 2,276 | 3,304 |
| 7 groups, 1,000 posts, 1,000 people trusted | 54 | 440 | 2,423 |

- **24 groups** are 100 questions a sync, the most that some relays accept
  at once.
- **1,000 groups** would take over 10 minutes for each real relay, at about
  0.2 seconds a question. The graphical client syncs every 5 minutes.
- **Browse** asks by hierarchy, and finds the new posts of the same 1,000
  groups with 10 questions.

[What we measured](relay-traffic-measured.md) has every table, what a sync
takes after some days away, and how to measure again.

## What a sync asks today

The graphical client syncs when it starts, every 5 minutes, and after each
post. Each time it connects again, asks one question after another, and
hangs up. Per relay that is:

- **4 questions for each group:** new threads, new replies to the threads
  it knows, likes, and deletion requests. A group without any posts takes 1;
- **4 more:** replies to you, posts in your threads, your profile and your
  trust list;
- **more for people:** the trust lists of those you trust, and the
  profiles of everyone trusted;
- **more for long lists:** a question names at most 200 posts or people.

## What each cost grows with

| Cost of a quiet sync | Grows with | How much | Scales? |
|---|---|---|---|
| Questions | groups | 4 each | **No** |
| Upload | **posts ever stored** | 165 bytes each | **No** |
| Upload | groups | 0.6 KB each | **No** |
| Upload | people trusted | 0.3 KB each | **No** |
| Download | groups | 3.3 KB each | **No** |
| Download | people trusted | 2.4 KB each | **No** |
| Waiting | questions | one answer's time each | **No** |
| Kremvax's own work | groups times posts | 0.03 to 0.1 ms each | **No** |
| Connections | nothing | 1 | Yes |
| Replies to you | nothing | 2 questions | Yes |

- **Upload:** a sync lists the ids of all posts, once to ask for likes and
  again for deletions, and those of threads and likes besides.
- **Download:** nothing in it is new. Each question looks back 10 minutes
  before the newest answer, so the newest thread, reply and like of every
  group come again. So do the profile and the trust list of everyone
  trusted, whole.
- **Waiting:** two real relays took 12 seconds for 68 questions.
- **Kremvax's own work** isn't traffic, but it sets a limit too: for each
  group, a sync reads every stored post of all groups. With 10,000 posts and
  nothing new, that took 43 seconds for 100 groups, and over 6 minutes for
  1,000.

**A strict relay refuses the last groups.** From about 24 groups on, one
sync can ask more than such a relay takes. Since alpha.26, Kremvax then
stops, says so, and asks again at the next sync, but it starts with the same
groups every time. Until alpha.25 it took a refusal for an empty answer
([more](relay-traffic-measured.md#two-things-found-on-the-way)).

## What relays limit

| Relay software | Limit |
|---|---|
| khatru's recommended defaults | 100 questions at once, then 20 a minute; 100 new connections, then one every 5 minutes |
| nostream's defaults | 240 messages a minute |
| Noteguard's example | 5 MB of downloads a minute |

We are well inside these with 7 groups. With 24, one sync asks 100
questions. With 1,000, khatru's defaults would take over 3 hours to answer
them.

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

These were the ideas on 2026-12-30. [The plan](relay-plan.md) has them in the
order we would take them, and [the ranking](relay-ranking.md) says why one
combined question, and asking by kind, are no longer first.

1. **Traffic statistics in Kremvax.** Done on 2026-12-30, on the command
   line: `kremvax sync --traffic`, and `kremvax traffic`
   ([how to use them](../using/command-line.md#what-a-sync-asks-of-your-relays)).
   They let us prove that a change helps, and anyone can check us. What is
   left is [showing them in the graphical
   client](#showing-it-in-the-graphical-client).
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
     back. A combined question can have one position for all of them:
     [how](#what-it-means-for-one-combined-question).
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
6. **Older threads for new readers.** Done on 2026-12-30:
   [below](#older-threads). Not about traffic, but it is the same code as
   2.
7. **Remembering who has what.** A sync sees which relay each post came
   from, and forgets it. Keeping it would answer most of "which of my
   relays have my posts?" for free.

Not needed: asking about groups in turns, a few each time. One question can
name hundreds of groups.

## Older threads

Until alpha.26, the first sync of a group looked back 30 days, and Browse 30
or 90. Kremvax's first posts are from 2026-12-14, so from about 2027-01-13
someone new would have missed the oldest threads, without a word.

Now Kremvax goes by number as well:

- **Following a group** asks each relay for everything from the last 30 days,
  and for at least its newest 100 threads, however old. If there may be more,
  the thread list says so, and **Get more** or `kremvax threads GROUP
  --older` fetches the next 100.
- **Browse** takes the newest 2,000 posts for each question.
- **Groups followed with an older version** are asked about in the same way
  once, with one extra question for each group and relay.

The everyday sync is the same as before, to the byte. What changes is the
first one:

| The first sync, 7 groups, one relay | Before: questions, KB up, KB down | Now |
|---|---|---|
| 64 posts from the last 25 days | 34, 19, 128 | the same |
| 1,000 posts from the last 25 days | 51, 248, 1,672 | the same |
| 10,000 posts from the last 25 days | 223, 2,535, 16,435 | 230, 2,547, 16,535 |
| 1,000 posts, all older than 40 days | 11, 2, 0.5: no posts | 51, 248, 1,672: all of them |

So a quiet group is no longer empty, and a busy one costs a relay what it did.
Stopping at 100 threads would cost a third in the third row (97, 911, 5,772).
But then a flood of 700 threads, which is what `sample-bad-actors flood`
makes, hid a question from the same day behind several rounds of **Get more**.
Later syncs do list the older posts too, 165 bytes each like all others. That
cost is [the one to end](#what-each-cost-grows-with) with option 2.

### What it means for one combined question

Kremvax now remembers two things for each relay and group: the newest it has
seen, in `sync_positions`, and how far back it has asked, in `reached`. The
second stands on its own, so a combined question can keep it as it is:

- One position can serve all groups. A new group first gets its own look
  back, from now to 30 days ago or its 100th thread, and then joins the
  others.
- That leaves no gap, as long as the look back starts from now and the
  combined position is never later than that.
- **Get more** never moves a position, and the everyday sync never moves how
  far back Kremvax has asked.

### Left for later

- **An old thread that comes alive.** In a group with more than 100 threads,
  a new reader doesn't see an older one that still gets replies until they
  ask for more. Asking for the newest replies in the group by its `t` tag
  would find it.
- **A flood more than 30 days old.** A hundred threads by a spammer fill an
  answer to **Get more**, and the others come with the next. For likes, Kremvax then asks again for those
  of the people you trust, and could do the same for threads.
- **Replies to you** still look back 30 days on a new computer. Those in
  groups you follow come with the threads.

## Further out: our own conventions, and our own relay

The options above use Nostr and its relays as they are, and come first. If
they aren't enough, there is more to gain in steps, each asking more of
others than the last:

1. **Better tags, on any relay.** Likes and deletion requests name a post,
   but not its group. If Kremvax tagged them with the group and the names
   above it, as it does posts, then one short question, "anything new under
   `comp`?", would bring posts, likes and deletions together. Relays need no
   change, and clients ignore tags they don't know. Events can't be changed
   once published, so older likes would stay as they are. The tags are now
   step 1 of [the plan](relay-plan.md).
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

## Showing it in the graphical client

A suggestion, not built. **Details**, at the bottom of the window, already
has a line for each relay after a sync:

- That line could also say `34 questions, 17 KB up, 24 KB down`, always, as
  counting costs nothing.
- Under the relays, a switch: **Keep traffic statistics on this computer**,
  off at first. It is the same as `kremvax traffic on`.
- When it is on, a line for today: `96 syncs, 3,264 questions, 1.6 MB up,
  2.3 MB down`. A click opens the tables of `kremvax traffic`.

## Still to find out, to rank the options

1. **How many syncs are quiet?** A few days of `kremvax traffic --daily`:
   syncs, and how many items were new. It says how much of the traffic a
   better quiet sync would save.
2. **What a question costs on Primal and Ditto:** time for each, from
   `kremvax sync --traffic`, and how many they take before they refuse.
3. **What connecting costs:** bytes and time for each connection, from
   `tools/measure-traffic.py` beside our own count. It is what staying
   connected saves.
4. **How large a combined question may be:** the most parts, names and bytes
   that relays accept in one.
5. **What asking by kind or hierarchy brings that we don't want:** likes of
   other clients' comments, and posts under `comp` that aren't Kremvax's, a
   day.
6. **How late posts arrive.** It decides how far back each question must
   look, which is all of the download of a quiet sync.
7. **What people really have:** groups followed, posts a day in a group,
   likes for each post, people on a trust list.
8. **The same tables for each option,** made with `tools/measure-sync.py`,
   and whether it finds the same as today.
