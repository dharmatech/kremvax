# The short check: design

Date: 2026-12-31. Status: **built,** in [the order
below](#the-order-to-build-it), and in Kremvax since alpha.28. The design was
reviewed once, and what was open is [decided](#decided). [The
protocol](../spec.md#61-short-check) has the rules.

This is step 2 of [the plan](relay-plan.md), together with step 3, people.
[The ranking](relay-ranking.md#2-a-short-check-between-whole-syncs) says why
we want it. This page says how it would work. Where it says "tried", a
throwaway program did it on relays on this computer.

## In short

- **Every sync starts with a short check:** eight questions to each relay,
  all at once, "anything new since I last asked?" For each relay that is
  about 2.5 KB up and 0.3 KB down, with 65 stored posts or 10,000.
- **Then it asks in full about whatever is due:** each group that a relay
  hasn't been asked about in full for a day, and the same for people. Those
  are today's questions, by today's code.
- **Nobody has to choose.** `kremvax sync` and the graphical client both do
  this. `kremvax sync --whole` asks about everything in full.

For one person's 8 groups and 3 relays, a sync with nothing new took 42
seconds and 105 questions. It takes 24 questions and **2.1 seconds** now: 1.0 to
connect, then the slowest relay's slowest answer.

## Where this differs from the plan

| The plan | Here | Why |
|---|---|---|
| A whole sync runs **in place of** a check | The check always runs, **and** what is due after it | The check finds something today's sync doesn't: a new reply in an old thread that isn't here (tried). And whatever the whole sync still finds is then exactly what checks miss |
| Whole syncs are counted **for each relay** | For each relay **and group** | A strict relay stops us part way, and today each sync starts over with the same groups. With 30 groups and 100 questions a sync, 25 groups had threads after one sync, and still 25 after four (tried) |
| 7 questions | 8: profiles and trust lists apart | In one question, every other list those people keep in other clients comes along. One of 500 people is 37 KB |
| The same interval everywhere | The graphical client more often at first | From the command line you wait for it. See [decision 1](#decided) |

## The eight questions

```text
{"kinds":[1111],   "#p":[me]}                 about you: replies to you
{"kinds":[1111],   "#P":[me]}                 about you: posts in your threads
{"kinds":[7],      "#p":[me], "#k":["1111"]}  about you: likes of your posts
{"kinds":[1111,5], "#t":[group names]}        posts and deletion requests
{"kinds":[7],      "#t":[group names]}        likes
{"kinds":[1111],   "#I":[group ids]}          threads from other clients
{"kinds":[30000],  "authors":[people], "#d":["kremvax-trust"]}
{"kinds":[0],      "authors":[people]}
```

- **From when:** 10 minutes before the last time this relay answered that
  question in full. The first time, 10 minutes ago: everything is due then
  anyway. That time is noted before asking, so that a question refused the
  first time is asked from there on too.
- **Until when:** 15 minutes from now. Posts dated further ahead are dropped,
  as in every sync. Without this, anyone could send 500 of them, and they
  would take the places of all others at every check.
- **Never from more than a day ago.** After a longer break everything is due,
  and it would all come twice.
- **Never more than eight open at once.** A question names at most 200 people,
  so with many there are more questions. Those go in a second round, since
  some relays take only 10 at once.
- Without groups, the three about groups are left out.

| One quiet check, one relay | KB up | KB down |
|---|---|---|
| 7 groups, 5 people | 2.5 | 0.3 |
| 100 groups, 5 people | 9.8 | 0.3 |
| 1,000 groups, 5 people | 80 | 0.3 |
| 7 groups, 1,000 people: 18 questions | 138 | 0.8 |

Measured since, but for 5 people, where it is worked out from the text of the
questions ([all of it](relay-traffic-measured.md#the-short-check)).

## 1. When something is asked about in full

**A group is due on a relay** when one of these is true:

- the relay was never asked about it in full;
- you followed the group after that, also if you had followed it before;
- the last time is more than a day ago (an hour in the window, [until
  the end of January 2027](#decided));
- a [flood](#3-floods) cut a check short since.

Two more things are due in the same way, each as one: **"you"**, which is
replies to you, your own profile, and likes of your posts in groups you don't
follow; and [**people**](#5-people), always once a day.

| What happens | What is asked |
|---|---|
| You follow a group | That group in full, and nothing else |
| You trust someone | Their list and profile in full, then those of the people they trust |
| You add a relay | Everything, there only |
| `kremvax sync --whole`, or **Whole sync** under **Details** in the window | The check, and then everything, everywhere |

**Only a full answer counts.** If a relay refuses, hangs up or is too slow,
what it was asked about stays due:

- **A sync that a timer starts** leaves it alone for an hour. What wasn't asked
  about yet is next, at the next sync. So a strict relay gets through all
  groups in a few syncs, and one that never answers in full is asked once an
  hour, not every 5 minutes.
- **A sync that you start** tries everything that is due. If the Wi-Fi drops,
  running `kremvax sync` again is enough.
- **After importing a key,** your profile and trust list don't wait either,
  since you can't change them until they have been fetched.

On each relay, the groups it was asked about longest ago go first. So one that
a relay never answers about can't hold up the others.

The report says what is still waiting, and until when.

## 2. What it remembers

One new table in `state.db`:

```text
asked (relay, what, at, tried)
```

- `what` is one of the eight questions, a group, "you" or "people". Besides,
  for each person, `list` and `profile`: whether the relay was ever asked for
  them in full.
- `at`: for a question, the time to ask from next. For the others, when the
  last full answer began.
- `tried`: when it was last asked, written before asking. So the window leaves
  alone what a terminal is just doing.

**Each question has its own time,** so one that a relay always refuses doesn't
hold back the other seven.

**The whole sync's positions don't move in a check.** That keeps its wide look
back for [late posts](#6-late-posts).

**Times only move forward, but one that is later than now counts as never, and
is replaced.** Otherwise a clock that was once a day fast would silence the
checks for a day. While a clock is more than 10 minutes fast, checks miss
things, and the whole sync finds them.

**Two programs at once,** such as the window and a terminal, can share both
files. The library for the event store doesn't wait for another program that is
writing, so we do, for up to five seconds.

**An older Kremvax** can still open the file: the table is added without a new
schema version, as `missed` and `reached` were. It ignores the table and
syncs as always. Back in the new version, the check goes on from its own last
time. Nothing is lost either way.

## 3. Floods

A check takes at most the newest 500 items for each question. If there were
more:

1. It asks once more for those of the people you trust, as for likes today.
2. The next check starts from this one, without the 10 minutes, so the flood
   doesn't come again.
3. All groups become due on that relay, or "you" if the question was about
   you. Each group is then asked about by itself, so the flood can't hide the
   others. That happens in the same sync, but at most once an hour for syncs
   that a timer starts.

Anyone can write any group's name on a like or a post. The most they can
cause this way is one whole sync an hour.

Tried with 5,000 new posts in one group: the newest 2,000 were 2.6 MB, so 500
are about 0.7. Today's sync takes 5.4 MB, and **takes them again at every
sync**, until someone writes something 10 minutes newer. The whole sync would
still do that, but once a day.

## 4. What comes along, and what is kept

Asking by name also brings what we don't want. The rule is to keep what a
whole sync would have brought:

| What arrives | Kept if |
|---|---|
| A post | its thread is in a group you follow, or it answers the questions about replies to you |
| A like | the post it is for is stored here |
| A deletion request | it names something stored here, by the same author |
| A profile or trust list | always |

- **Kept if any of the questions keeps it.** A reply to you in a group below
  one you follow answers two questions, and only one of them wants it.
- **Posts in the groups below** one you follow are dropped: following
  `comp.lang` doesn't show `comp.lang.lisp` today either. Browse fetches them.
- **The thread of a reply decides,** not its tags. If the thread isn't here,
  a reply whose tags name only groups you don't follow is dropped without
  asking for it. Otherwise the thread is fetched first.
- **Dropped items don't count** as new or as "already here". The traffic
  statistics count them as arrived, so we can see what comes along.
- **A like that comes before its post** is dropped, and comes with the next
  whole sync, which asks for it by the post.
- **An old thread that wasn't here** is fetched with all its replies, likes
  and deletion requests when a new reply points to it, by the code for [older
  threads](relay-traffic.md#older-threads). It counts as asked about only if
  the relay answered all of that. Otherwise the next whole sync asks from the
  thread's own date. Without this care, older replies could be lost for good.
  Where the whole group is due anyway, as after some days away, only the
  thread itself is fetched, and the rest comes with its group.

Posts are stored before likes, and likes before deletion requests, from all
relays together. So it doesn't matter which relay has which.

## 5. People

| Who | What is asked, for each relay |
|---|---|
| You, everyone trusted, and those you chose not to trust | Changed profiles, in every check |
| Those of them whose trust list counts | Changed lists, in every check |
| The same people, once a day | Everything in full, in one go |
| Someone new among them | Their profile in full, once |
| Someone whose list starts to count, or counts again | Their list in full, once |
| The author of a new post, never asked about before | Their profile in full |
| The author of a new post, asked about before | Their profile, if it changed since |

- **Lists and profiles are remembered apart.** If trust reaches one step
  further, someone whose profile we have may need their list fetched for the
  first time. When a list stops counting, as when you mute someone, it is
  forgotten that it was asked for.
- **Having no profile is an answer too,** so nobody is asked about in full again
  at every check. Being refused isn't one: that person is asked about again at
  the next sync, or after an hour if a timer started it.
- **Once a day, also in the first weeks:** 2.4 KB a person is too much for every
  hour.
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

**What no sync finds:** a post that reaches a relay after a whole sync, and is
older than the newest post that one saw in its group. That is as before, but
rarer, since whole syncs run once a day and not every 5 minutes. Such a post
isn't counted as "came only with the whole sync" either. So that number shows
only part of what comes too late.

**We took the first.** Up to alpha.27, `kremvax post` kept a post until the next
`kremvax sync`, and that is where most late posts came from. Now every command
that writes something sends it, your profile included. If no relay can be
reached within 3 seconds, it waits for the next sync, as before. With `--json`
nothing is sent at once: a front end, such as the one for Emacs, syncs when it
sees fit, and shouldn't have to wait. The other two can be added later, if
whole syncs go on finding late posts.

## 7. Time

It gets faster in two steps, so that each can be tried by itself:

| | One sync with nothing new, 3 relays | What is new |
|---|---|---|
| Today | 42 s | |
| **First step:** all relays at the same time, each asked its eight questions in turn | 6 s (measured on 2026-12-31: 1.1 to connect, 5.0 for the slowest relay) | Little |
| **Second step:** the eight questions together | **2.1 s** (measured on 2026-12-31: 1.0 to connect, 0.9 for the slowest relay) | Most of the risk |

On a relay on this computer, eight small answers took 326 ms one after another,
and 10 ms together.

- **What is found is stored when all relays have answered,** or run out of
  time, which is 10 seconds as now.
- **What is due is asked as today:** one relay after another, one question
  after another. For the sync above that is 42 seconds, once a day. Side by
  side would be about 26, and can come later.

What the first step changes:

- **The live lines:** several relays are busy at once, so each keeps its own
  line. Today only one relay has its turn.
- **Waiting time** in the summary: that of the slowest relay, and not all of
  them added up.

What the second step changes:

- **Refusals:** each question keeps its own notes, put together at the end. If
  a relay says "slow down" to one, it is asked nothing more in this sync.
  Answers already on their way still count.
- **`progress.rs`:** "the answer is the next step after its question" no longer
  holds in a check. Each answer already says which question it belongs to.
- **The live lines** say `checking, 5 of 8 answered`.
- **More room in our Nostr library.** If its reader falls far behind, it ends
  an answer as if it were complete, without a word. We saw that only with room
  for 64 messages, never with its usual 2,048, not even with a reader held up
  for 2 seconds. Eight full pages are up to 8,000 messages, so we would set
  16,384, to be safe.

## 8. The graphical client

| When | What it does |
|---|---|
| At the start, every 5 minutes in front, every hour in the background, and when you come back to the window | A sync. If another program has checked in the last 2 minutes and nothing waits to be sent, it only shows what that one brought |
| After a post, a like, following a group, or a change of trust | A sync, always |
| **Sync** | A sync, always, and everything that is due, also where a relay refused a moment ago |
| **Whole sync,** new, under **Details** | The check, and then everything |

The first two leave a relay alone for an hour with what it refused, as a sync
by a timer does. Coming back within 2 minutes of the last sync starts none.

Up to alpha.27, posts that `kremvax sync` fetched in a terminal showed up in the
window only after its own next sync.

## 9. The library, and what the reports say

- **`sync()` stays as it is:** everything in full, no check. So its tests stay
  too. It also notes the times in `asked`, and that the first check goes on
  from when it began. Otherwise a check hours later would look back only 10
  minutes, with nothing due.
- **`catch_up()` is new:** the check, then what is due. Both programs use it.
  `SyncOptions` says how old is too old, and who started it. `--whole` is the
  same with everything due, so it also finds what only the check finds.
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
| A reply to you, in a group below one you follow | Yes | Yes |
| Likes and deletion requests without tags | Only likes of your posts | Yes |
| A like of your post taken back, in a group you don't follow | No | Yes |
| A post that arrived an hour late | No | Yes, in a quiet group |
| A new reply in an old thread that isn't here | **Yes,** if one runs within a day | **No,** unless you get older threads |

Every "No" in the middle must become a "Yes" after one whole sync, as far as
the right column says so. Then the same with a flood of posts, a flood of likes, a relay that refuses one
question, one that says "slow down", one that hangs up after a few items, and
three relays that each have a part.

**Before and after,** with `tools/measure-sync.py`: 7, 100 and 1,000 groups,
and 64, 1,000 and 10,000 posts. It is 8 questions in every case, and the same
bytes for any number of posts ([measured on
2026-12-31](relay-traffic-measured.md#the-short-check)). `relay-proxy.py` knows
the new questions, and `--check` compares the totals.

**On real relays,** you run `kremvax sync --verbose` before and after.

## For the review, not for now

**Our own replies can lack the group's name.** A reply copies the tags of its
thread. In a thread from another client, tagged `nix` but posted in
`asknostr`, our replies carry only `nix`. The check finds them only if they are
to you, and the whole sync finds them all. It is mostly about one-word groups.
The cure would be a small change to [the protocol](../spec.md#42-reply), and
would help only with what is written from then on. Decided on 2026-12-31:
leave it for now.

## Decided

By the user, on 2026-12-31:

1. **Every group is asked about in full once a day.** Until the end of January
   2027, every hour in the window only, to see what the checks miss. That
   costs about 2 MB a day for each relay instead of 0.9. The command line is
   daily from the start: every hour would mean that someone who syncs twice a
   day always waits the full 42 seconds.
2. **The command line sends at once:** posts, replies, likes, deletions and
   trust.
3. **The window checks every 5 minutes while in front,** once an hour in the
   background, and at once when you come back to it. With two hours of use a
   day, that is about 46 checks instead of 288. Nothing tells you of new posts
   in the background anyway, but on a second screen the counts can be up to an
   hour old.
4. **Posts in groups below a followed one are not kept,** and the **Whole
   sync** button is under **Details**.

## The order to build it

Each piece is a commit with its own tests. Nothing changes for anyone before
piece 6.

| | Piece | Tested by |
|---|---|---|
| 1 | The table, and the rule for what is due | Made-up times: a day old, followed again, a clock that was fast, an older Kremvax, two programs at once |
| 2 | Asking all relays at the same time, questions in turn | Two slow relays, one that refuses, says "slow down" or hangs up |
| 3 | What is kept, old threads, and people | One test for each row of the tables in 4 and 5 |
| 4 | `catch_up()`: check, then what is due; floods | The two readers, and a strict relay with 30 groups |
| 5 | Measuring | `measure-sync.py`, before and after |
| 6 | The command line: reports, live lines, `--whole` | Its own tests, of which some sync twice and need `--whole` |
| | **You try it on your relays** | `kremvax sync --verbose` |
| 7 | The eight questions together | Full answers lose nothing, and the tests of piece 2 again. You compare the times |
| 8 | The window | Its own tests, and you try it |
| 9 | [The protocol](../spec.md) and the other pages | |
| 10 | Sending at once | Its own tests, with no relay in reach too |

If piece 4 gets too big, asking again for the people you trust in a flood is
the first thing to leave out.
