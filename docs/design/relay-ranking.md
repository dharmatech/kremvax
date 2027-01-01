# Asking relays for less: the ranking

Date: 2026-12-31. Status: an analysis. Nothing here is decided or built.

[The plan](relay-plan.md) has the order in one table. This page has the
reasons. [What relays accept in one question](relay-limits.md) has the limits
and what other clients do.

Numbers are for one relay and one quiet sync. Those marked "measured" come
from relays on this computer, or from one person's `kremvax traffic`. The
rest are estimates built from them.

## In short

A quiet sync pays three costs, and each has its own cure.

| Cost today | Why | Cure |
|---|---|---|
| **36 KB down** | Each question asks from 10 minutes before the newest post it has seen. So that post comes again, every time. Profiles and trust lists come whole | Ask from the time of the last sync |
| **34 questions** | 4 for each group | Name every group in one question |
| **19.5 KB up,** 165 bytes for each stored post | Replies, likes and deletions are asked for by the ids of threads and posts | Ask by the group's name |

We suggest getting all three with **one small new thing, a short check**, and
leaving today's sync alone:

- **The short check** asks 6 questions: "anything in my groups, for me, or
  about the people I trust, since I last asked?" It names groups and people,
  never posts. The graphical client runs it every 5 minutes, and after a post
  or a like.
- **The whole sync** is today's sync, unchanged. It runs when Kremvax starts,
  when you ask, after you follow a group, and about once a day. It finds what
  the short check can't.

| One quiet check, one relay: questions / KB up / KB down | 7 groups, 65 posts | 100 groups, 1,000 posts | 1,000 groups, 10,000 posts |
|---|---|---|---|
| Today, measured | 34 / 19.5 / 36 | 404 / 228 / 332 | 4,004 / 2,276 / 3,304 |
| The short check, estimated | 6 / 2 / 0.3 | 6 / 7 / 0.3 | 6 / 54 / 0.3 |
| The same, by branch (step 9) | | 6 / 1 / 0.3 | 6 / 1 / 0.3 |

With the graphical client open all day, that is about 0.8 MB and 1,800
questions for each relay, instead of 16 MB and 9,800.

## Why a short check beside the sync, and not one combined question

The plan's first favorite was one combined question that replaces the 4 for
each group. Looking closer:

- **What saves is not combining. It is not naming posts.** All groups in one
  question of each kind, still by id, is 14 questions instead of 400 for 100
  groups, but 174 KB up instead of 228 (measured). By name it is 6 KB.
- **Likes and deletions by kind bring all of Nostr's.** `"#k": ["1111"]`
  matches every like of every comment anywhere. One relay got about 900
  comments a day in December. With a like or two for each, that is 10 to 20
  likes we don't want in every quiet check, and thousands after a week away
  (an estimate; [one command](#what-only-a-real-relay-can-tell) settles it).
  The cost would follow Nostr's size, not ours.
- **Several parts in one question save little.** khatru counts each part
  against its limit, nostream and rnostr take 10 parts, and the answers come
  mixed, so Kremvax can't tell which part a relay cut short
  ([limits](relay-limits.md)). With 6 questions left, it would save 5 round
  trips.
- **Today's sync is a good safety net.** It finds replies, likes and
  deletions from any client, by id. In a quiet group it also finds a post that
  reached the relay hours late, since it looks back to the newest post it
  saw. A replacement would have to prove it finds the same. A short check
  beside it only has to be quick: what it misses arrives later.
- **Others ask this way.** Amethyst, Flotilla, Coracle and notedeck ask from
  the time of their last question, with a margin of 0 to 60 seconds, where
  ours is 10 minutes. Some add negentropy as the slower, thorough pass
  ([what other clients do](relay-limits.md#what-other-clients-do)).

## The steps

### 1. Tag likes and deletion requests with their group

Add the group's `t` tags ([spec 4.3](../spec.md)) to likes, to likes taken
back and to deletion requests, as posts have them.

- **Saves:** nothing itself. It lets step 2 find likes and deletions by
  name, in the same question as posts.
- **Could break:** nothing. Other clients ignore extra tags. A like grows by
  about 80 bytes.
- **Why first:** it only helps with what is sent from then on, by people
  who have updated. Every version released without it leaves more copies of
  Kremvax in use whose likes only the whole sync finds. With few people and
  about 50 likes so far, waiting is still cheap, and gets dearer.
- **Work:** small. It is a change to the protocol, so it is the user's call.
- **Instead of:** asking by kind (above), or by the authors of stored posts,
  which needs no new tags but grows by 67 bytes a person (1.5 KB for 20
  people, measured).

### 2. A short check between whole syncs

Six questions, each with one part, all from the time this relay last
answered in full, less 10 minutes:

```text
{"kinds":[1111,5], "#t":[group names]}      posts and deletions
{"kinds":[7],      "#t":[group names]}      likes, with today's flood limit
{"kinds":[1111],   "#I":[group ids]}        threads from other clients
{"kinds":[1111],   "#p":[me]}               replies to you
{"kinds":[1111],   "#P":[me]}               posts in your threads
{"kinds":[0,30000],"authors":[people]}      step 3
```

- **Saves:** the table above. Time for each relay goes from 4 to 10 seconds
  to 1 or 2 (0.12 to 0.25 seconds a question, measured).
- **Towards the goal:** stored posts no longer matter at all. Groups cost 53
  bytes each, in two lists of names, and no more questions.
- **Could miss, until the next whole sync:**
  - likes and deletions without group tags: from older versions and other
    clients;
  - replies from other clients that name the thread but not the group. None
    seen so far;
  - likes of your posts in groups you don't follow;
  - a post that reaches a relay more than 10 minutes late, such as one that
    Kremvax offers again to a relay that was down;
  - anything, if this computer's clock is more than 10 minutes fast.
- **Other clients and relays:** plain questions that every relay software we
  read accepts. What other clients write is read as before, but may show up
  a day late.
- **Work:** medium. It is new code beside the old, so the existing tests
  stay as they are. Most of the care goes into when the whole sync runs, and
  into a flood of likes.
- **Needs:** step 1, or likes come only with the whole sync.
- **Makes unnecessary:** the combined question, likes only when a thread is
  opened, waiting longer while nothing happens, and sending without a whole
  sync: a post or a like is then followed by a short check.
- **Makes possible:** staying connected. Its 6 questions can be left open on
  every relay; today's 34 can't ([limits](relay-limits.md)).

### 3. People: only what changed

Profiles and trust lists with a date, in the short check. The whole sync
goes on fetching them whole.

- **Saves:** 7.5 of today's 36 KB down. With 1,000 people trusted, 2,314 KB
  down becomes 0.4 (measured). Upload stays 67 bytes a person.
- **Could miss:** a changed profile that reaches a relay late, until the
  whole sync.
- **Work:** small, as part of step 2.

### Then: stop, and go back to spreading posts

After steps 1 to 3, one more relay costs about 0.8 MB a day, which is about
what an hour costs today. We would then:

- watch `kremvax traffic` for some days, with the graphical client open;
- go back to [spreading posts](backup-relays.md), starting with step 4.

### Later, when something calls for it

| | Step | When | Note |
|---|---|---|---|
| 4 | Remembering which relay has which post | With spreading posts | Saves no traffic in a sync. Answers "which relays have my posts?" without asking: 87 KB for 64 posts today |
| 5 | Negentropy for the whole sync | With spreading posts | "Do we have the same?" for about 1 KB. `relay.ditto.pub` offers it, `relay.primal.net` has it off. It is the right tool for posts that arrive late |
| 6 | Whole sync: all groups in one question of each kind, and reading the store once | Someone follows over 20 groups, or holds thousands of posts | 28 of today's 34 questions become 4, and 400 of 404 become 14 (measured). Kremvax's own work no longer grows with groups. It needs one date for all groups, which gives up the wide look back, so it comes after step 5 |
| 7 | Staying connected | Posts should arrive in seconds | Leaves the short check's questions open. Also saves connecting 288 times a day. Graphical client only |
| 8 | Not holding questions back | Any time | Time only: 40 ms a question on a local relay. Matters less with 6 questions |
| 9 | Asking by branch | Hundreds of groups | 54 KB up becomes 1 (measured: 0.5 KB for 3 questions). Posts of groups you don't follow come along |
| 10 | Showing traffic in the graphical client | Any time | Saves nothing. `kremvax traffic` already counts the graphical client |
| 11 | A cheaper first scan in Browse | Any time | Once for each relay, so it is outside the goal |

## The decisions that are the user's

1. **Tag likes and deletion requests with their group, from the next version
   on?** We recommend yes, now, before anything else is built. It is small,
   harmless to others, and the only step where waiting costs something.
2. **How late may things be that only the whole sync finds?** That is: how
   often it runs by itself. We recommend at start, when you ask, after you
   follow a group, and once a day; once an hour for the first weeks, while
   people still run versions that don't tag their likes. `kremvax sync` on
   the command line stays a whole sync.
3. **Stop after step 3, and go back to spreading posts?** We recommend yes.
   Staying connected is the next large piece, and it is about speed more
   than traffic.

## What surprised us

- **Deletions are the largest upload, and have never brought anything.** In
  13 syncs: asked 91 times, 112 KB up on each relay, 0 items (measured).
- **All of the download is things already held.** Positions move only when
  something new comes, so the newest thread, reply and like of each group
  come again at every sync.
- **Every like is a whole sync.** So is every post, like taken back and
  change of trust: 34 questions to each relay.
- **Putting groups together without changing the dates would make downloads
  worse.** A question asks from the earliest date among its groups.
- **khatru has no limits of its own.** It took 20,000 names in one part and
  1,000 parts in one question (measured). Its limits are an operator's
  choice.
- **Counting (NIP-45) can't be relied on.** The local khatru relay answered
  0, or nothing, where it had thousands of matches.
- **Nobody else asks for likes by kind, or counts to see what is new.**
  Other clients load likes only for what is on screen. Kremvax reads
  offline, so the group's name is what lets it ask cheaply.
- **Relays have begun to limit downloads,** by the megabyte a minute. A quiet
  sync is far inside, a first scan in Browse is not
  ([limits](relay-limits.md#what-it-means-for-kremvax)).

## What only a real relay can tell

None of these is needed for the order. Each is one small request.

How many likes of comments `relay.primal.net` got in the last day, which is
what asking by kind would bring. One count; the relay sends back a number.
From the project's folder, with `spikes/discovery` built:

```bash
spikes/discovery/target/release/discovery-spike count wss://relay.primal.net "{\"kinds\":[7],\"#k\":[\"1111\"],\"since\":$(( $(date +%s) - 86400 ))}"
```

What each default relay says about itself: its version and its limits. One
small page each:

```bash
curl -s -H 'Accept: application/nostr+json' https://relay.ditto.pub
```

```bash
curl -s -H 'Accept: application/nostr+json' https://relay.primal.net
```
