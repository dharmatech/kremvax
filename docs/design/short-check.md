# The short check: design

Date: 2026-12-31. Status: **a design to review.** Nothing here is built.

This is step 2 of [the plan](relay-plan.md), together with step 3, people.
[The ranking](relay-ranking.md#2-a-short-check-between-whole-syncs) says why
we want it. This page says how it would work. Where it says "tried", a
throwaway program did it on relays on this computer.

## In short

- **Every sync starts with a short check:** eight questions to each relay,
  all at once, "anything new since I last asked?" For each relay that is
  about 2.5 KB up and 0.3 KB down, with 65 stored posts or 10,000.
- **Then it asks in full about whatever is due:** each group, and each
  person, that a relay hasn't been asked about in full for a day. Those are
  today's questions, by today's code.
- **Nobody has to choose.** `kremvax sync` and the graphical client both do
  this. `kremvax sync --whole` asks about everything in full.

For one person's 8 groups and 3 relays, a sync with nothing new took 42
seconds and 105 questions. It would take 24 questions and **2 to 4 seconds
(estimate)**: 1.4 to connect, then the slowest relay's slowest answer.

## Where this differs from the plan

| The plan | Here | Why |
|---|---|---|
| A whole sync runs **in place of** a check | The check always runs, **and** what is due after it | The check finds something today's sync doesn't: a new reply in an old thread that isn't here (tried). And whatever the whole sync still finds is then exactly what checks miss |
| Whole syncs are counted **for each relay** | For each relay **and group** | A strict relay stops us part way, and today each sync starts over with the same groups. With 30 groups and 100 questions a sync, 25 groups had threads after one sync, and still 25 after four (tried) |
| 7 questions | 8: profiles and trust lists apart | In one question, every other list those people keep in other clients comes along. One of 500 people is 37 KB |
| The same interval everywhere | The graphical client more often at first | From the command line you wait for it. See [decision 1](#decisions-for-you) |

## The eight questions

```text
{"kinds":[1111,5], "#t":[group names]}        posts and deletion requests
{"kinds":[7],      "#t":[group names]}        likes
{"kinds":[1111],   "#I":[group ids]}          threads from other clients
{"kinds":[1111],   "#p":[me]}                 replies to you
{"kinds":[1111],   "#P":[me]}                 posts in your threads
{"kinds":[7],      "#p":[me], "#k":["1111"]}  likes of your posts
{"kinds":[30000],  "authors":[people], "#d":["kremvax-trust"]}
{"kinds":[0],      "authors":[people]}
```

Each asks from 10 minutes before the last time this relay answered it in
full. Without groups, the first three are left out.

| One quiet check, one relay | KB up | KB down |
|---|---|---|
| 7 groups, 5 people | 2.5 | 0.3 |
| 100 groups, 5 people | 9.8 | 0.3 |
| 1,000 groups, 5 people | 80 | 0.3 |
| 7 groups, 1,000 people: 16 questions | 137 | 0.7 |

Sizes are worked out from the text of the questions. For seven questions that
gives what we measured before.

## 1. When something is asked about in full

**A group or a person is due on a relay** when one of these is true:

- the relay was never asked about it in full;
- you followed the group after that, also if you had followed it before;
- the last time is more than a day ago (an hour for groups, [at
  first](#decisions-for-you));
- a [flood](#3-floods) cut a check short since.

What is left of today's sync counts as one more group, "you": replies to you,
your own profile, and likes of your posts in groups you don't follow.

| What happens | What is asked |
|---|---|
| You follow a group | That group in full, and nothing else |
| You trust someone | Their list and profile in full, then those of the people they trust |
| You add a relay | Everything, there only |
| `kremvax sync --whole`, or **Whole sync** under **Details** in the window | Everything, everywhere |

**Only a full answer counts.** If a relay refuses, hangs up or is too slow,
what it was asked about stays due, and is tried again after an hour. What it
wasn't asked about yet is next, at the next sync. So a strict relay gets
through all groups in a few syncs, and one that never answers in full is asked
once an hour, not every 5 minutes.

## 2. What it remembers

One new table in `state.db`:

```text
asked (relay, what, at, tried)
```

- `what` is one of the eight questions, a group, a person, or "you".
- `at`: for a question, the time to ask from next. For the others, when the
  last full answer began.
- `tried`: when it was last asked, answered or not.

**Each question has its own time,** so one that a relay always refuses doesn't
hold back the other seven.

**The whole sync's positions don't move in a check.** That keeps its wide look
back for [late posts](#6-late-posts).

**A time later than now counts as never.** Otherwise a clock that was once a
day fast would silence the checks for a day. While a clock is more than 10
minutes fast, checks miss things, and the whole sync finds them.

**An older Kremvax** can still open the file: the table is added without a new
schema version, as `missed` and `reached` were. It ignores the table and
syncs as always. Back in the new version, the check goes on from its own last
time. Nothing is lost either way.

## 3. Floods

A check takes at most the newest 2,000 items for each question, as today's
sync does for likes. If there were more:

1. It asks once more for those of the people you trust, as for likes today.
2. The next check starts from this one, without the 10 minutes, so the flood
   doesn't come again.
3. All groups become due on that relay. Each is then asked about by itself, so
   the flood can't hide the others. That happens in the same sync, but at most
   once an hour.

Anyone can write any group's name on a like or a post. The most they can
cause this way is one whole sync an hour.

Tried with 5,000 new posts in one group: the newest 2,000 are 2.6 MB. Today's
sync takes 5.4 MB, and **takes them again at every sync**, until someone
writes something 10 minutes newer. The whole sync would still do that, but
once a day.

## 4. What comes along, and what is kept

Asking by name also brings what we don't want. The rule is to keep what a
whole sync would have brought:

| What arrives | Kept if |
|---|---|
| A post | its thread is in a group you follow, or it answers the questions about replies to you |
| A like | the post it is for is stored here |
| A deletion request | it names something stored here, by the same author |
| A profile or trust list | always |

- **Posts in the groups below** one you follow are dropped: following
  `comp.lang` doesn't show `comp.lang.lisp` today either. Browse fetches them.
- **Dropped items don't count** as new or as "already here".
- **A like that comes before its post** is dropped, and comes with the next
  whole sync, which asks for it by the post.
- **An old thread that wasn't here** is fetched with all its replies, likes
  and deletion requests, once, when a new reply points to it.

Posts are stored before likes, and likes before deletion requests, from all
relays together. So it doesn't matter which relay has which.

## 5. People

- **The check** asks for changed profiles and trust lists of you, everyone
  trusted, and those you chose not to trust. Trust lists are asked only of
  people whose list counts.
- **Someone new** is asked about in full, once for each relay: a person you
  have just trusted, the people on their list, or the author of a new post.
  Having no profile is an answer too, so they aren't asked about again at
  every check.
- **Once a day,** everyone in full. Also in the first weeks: 2.4 KB a person is
  too much for every hour.
- **Trust lists before profiles.** A new list can name new people, whose
  profiles are then asked for in the same sync.

## 6. Late posts

A post has the date when it was written. The check finds one only if it
reached the relay within about 10 minutes. The whole sync finds most others,
up to a day late.

| Cure | Costs | Leaves |
|---|---|---|
| **Send at once from the command line** | One connection for each post, no questions | Posts written offline |
| A margin of an hour, not 10 minutes | Each new post comes about 12 more times: 16 KB for each relay | Anything later than an hour |
| Looking back over the last days, now and then | Everything from those days again | Little |

**We recommend the first.** `kremvax post` keeps a post until the next
`kremvax sync`, and that is where most late posts come from. If no relay can be
reached, the post waits, as it does now. The other two can be added later, if
whole syncs go on finding late posts.

## 7. Time

- **All relays at the same time, and all eight questions together.** On a
  relay on this computer, eight small answers took 326 ms one after another,
  and 10 ms together.
- **What is found is stored when all have answered,** or run out of time, which
  is 10 seconds as now.
- **What is due is asked as today:** one relay after another, one question
  after another. That part still takes as long as now: for the sync above, 42
  seconds once a day. Side by side would be about 26, and can come later.

What changes because of it:

- **Our Nostr library can lose items without a word.** It keeps 2,048 messages
  for whoever reads them, and if the reader falls behind, it ends the answer as
  if it were complete. We saw that happen with room for 64, and never with
  2,048. Eight full pages are up to 8,000 messages, so we would make room for
  16,384.
- **Refusals:** each question keeps its own notes, put together at the end. If
  a relay says "slow down" to one, it is asked nothing more in this sync.
  Answers already on their way still count.
- **`progress.rs`:** "the answer is the next step after its question" no longer
  holds in a check. Each answer already says which question it belongs to.
- **The live lines:** a relay's clock runs while any answer is open, and its
  line says `checking, 5 of 8 answered`.
- **Waiting time** is from the first question to the last answer, and not the
  eight added up.

## 8. The graphical client

| When | What it does |
|---|---|
| At the start, and every 5 minutes | A sync. If another program has checked in the last 2 minutes and nothing waits to be sent, it only shows what that one brought |
| After a post, a like, or a change of trust | A sync, always |
| **Sync** | A sync, always |
| **Whole sync,** new, under **Details** | Everything in full |

Today, posts that `kremvax sync` fetched in a terminal show up in the window
only after its own next sync.

## 9. The library, and what the reports say

- **`sync()` stays as it is:** everything in full, no check. So its tests stay
  too. It also notes the times in `asked`.
- **`catch_up()` is new:** the check, then what is due. Both programs use it.
  `SyncOptions` says how old is too old.
- **`SyncReport`** says for each relay how many groups were asked about in
  full, and how many items only that found. A group's first time doesn't count.
- **`kremvax sync`** says so in words:

  ```text
  wss://relay.ditto.pub: 0 new, 0 already here, 0.4 s
  wss://nostr.data.haus: 1 new, 52 already here, 26.8 s, whole sync
    1 item came only with the whole sync
  ```

- **`--json`** gets the same two numbers as new fields. Nothing else changes.
- **`--traffic`** and `kremvax traffic` get one new line, `short check`. The
  check says what it is, and isn't guessed from the filter: `Question::of`
  would call the first question "deletions". One line for all eight, because
  bytes can't be told apart when they travel together.
- **`--verbose`** lists all eight, each with its own time.

With that, `kremvax traffic` shows by itself what whole syncs still find: the
new items on all other lines.

## 10. How we prove it finds the same

**One test with two readers:** the same local relays, the same things
happening, one reader using only `sync()` and the other only short checks. Then
we compare what each shows, case by case:

| Case | Short check | Whole sync |
|---|---|---|
| Posts, likes, likes taken back, and deleted posts, from Kremvax | Yes | Yes |
| A thread from another client, without our tags | Yes | Yes |
| Likes of your posts, from any client that says `k` | Yes | Yes |
| A reply that doesn't name the group | Only if it is to you | Yes |
| Likes and deletion requests without tags | Only likes of your posts | Yes |
| A like of your post taken back, in a group you don't follow | No | Yes |
| A post that arrived an hour late | No | Yes, in a quiet group |
| A new reply in an old thread that isn't here | **Yes** | **No,** unless you get older threads |

Every "No" in the middle must become a "Yes" after one whole sync. Then the
same with a flood of posts, a flood of likes, a relay that refuses one
question, one that says "slow down", one that hangs up after a few items, and
three relays that each have a part.

**Before and after,** with `tools/measure-sync.py`: 7, 100 and 1,000 groups,
and 64, 1,000 and 10,000 posts. We expect 8 questions in every case, and the
same bytes for any number of posts. `relay-proxy.py` has to learn the new
questions, and `--check` compares their totals.

**On real relays,** you run `kremvax sync --verbose` before and after.

## For the review, not for now

**Our own replies can lack the group's name.** A reply copies the tags of its
thread. In a thread from another client, tagged `nix` but posted in
`asknostr`, our replies carry only `nix`. The check finds them only if they are
to you, and the whole sync finds them all. It is mostly about one-word groups.
The cure would be a small change to [the protocol](../spec.md#42-reply), and
would help only with what is written from then on. Decided on 2026-12-31:
leave it for now.

## Decisions for you

1. **How often is everything asked about in full?** We recommend once a day.
   For the first weeks, every hour in the graphical client only, to see what
   the checks miss. It costs about 2 MB a day for each relay instead of 0.9.
   From the command line, every hour would mean that someone who syncs twice a
   day always waits the full 42 seconds.
2. **Should the command line send at once?** We recommend yes, for posts,
   replies, likes, deletions and trust, as a last piece of its own.

Two more follow from the above, unless you object: posts in groups below the
one you follow are not kept, and the button for a whole sync is under
**Details**.

## The order to build it

Each piece is a commit with its own tests. Nothing changes for anyone before
piece 5.

| | Piece | Tested by |
|---|---|---|
| 1 | The table, and the rule for what is due | Made-up times: a day old, followed again, a clock that was fast, an older Kremvax |
| 2 | Asking all eight together, at all relays | Full answers lose nothing, one refused, "slow down", hanging up, two slow relays |
| 3 | What is kept, old threads, and people | One test for each row of the tables in 4 and 5 |
| 4 | `catch_up()`: check, then what is due; floods | The two readers, and a strict relay with 30 groups |
| 5 | The command line: reports, live lines, `--whole` | Its own tests, and you try it |
| 6 | The graphical client | Its own tests, and you try it |
| 7 | Measuring, [the protocol](../spec.md) and the other pages | `measure-sync.py`, before and after |
| 8 | Sending at once, if you want it | Its own tests, with no relay in reach too |
