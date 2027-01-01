# Asking relays for less: the ranking

Date: 2026-12-31. Status: an analysis, from before anything here was built.
Steps 1 to 3 are in alpha.28.

[The plan](relay-plan.md) has the order in one table. This page has the
reasons. [What relays accept in one question](relay-limits.md) has the limits
and what other clients do.

Numbers are for one relay and one quiet sync. Those marked "measured" come
from relays on this computer, or from one person's `kremvax traffic`. The
rest are estimates built from them. The short check wasn't built yet: a
script asked its questions.

## In short

A quiet sync pays three costs, and each has its own cure.

| Cost today | Why | Cure |
|---|---|---|
| **36 KB down** | Each question asks from 10 minutes before the newest post it has seen. So that post comes again, every time. Profiles and trust lists come whole | Ask from the time of the last sync |
| **34 questions** | 4 for each group | Name every group in one question |
| **19.5 KB up,** 165 bytes for each stored post | Replies, likes and deletions are asked for by the ids of threads and posts | Ask by the group's name |

We suggest getting all three with **one small new thing, a short check**, and
leaving today's sync alone:

- **The short check** asks 7 questions: "anything in my groups, for me, or
  about the people I trust, since I last asked?" It names groups and people,
  never posts. The graphical client runs it when it starts, every 5 minutes,
  and after a post or a like. `kremvax sync` runs it too.
- **The whole sync** is today's sync, unchanged. It runs in place of a short
  check when a relay's last one is more than a day old, and when you ask for
  it. It finds what the short check can't.

| One quiet check, one relay: questions / KB up / KB down | 7 groups, 65 posts | 100 groups, 1,000 posts | 1,000 groups, 10,000 posts |
|---|---|---|---|
| Today, measured | 34 / 19.5 / 36 | 404 / 228 / 332 | 4,004 / 2,276 / 3,304 |
| The short check, measured | 7 / 2.0 / 0.3 | 7 / 9 / 0.3 | 7 / 80 / 0.3 |
| The same, by branch (step 10), measured | 7 / 1.6 / 0.3 | 7 / 1.7 / 0.3 | 7 / 1.7 / 0.3 |

With the graphical client open all day, that is about 0.7 MB and 2,000
questions for each relay, instead of 16 MB and 9,800. While the whole sync
runs every hour, in the first weeks, it is about 2 MB and 2,700.

Those totals are for 65 stored posts and a quiet day. Two things they leave
out:

- **The whole sync still grows with stored posts,** by 165 bytes each. With
  10,000 posts, one whole sync is 1.7 MB (measured, 7 groups). Once a day
  that is more than all the short checks together, so "every hour" has to
  stay a thing of the first weeks.
- **What is new comes twice:** with a short check, and again with the next
  whole sync, which keeps its own positions. That is the price of its wide
  look back ([late posts](#late-posts)).

## Why a short check beside the sync, and not one combined question

The plan's first favorite was one combined question that replaces the 4 for
each group. Looking closer:

- **What saves is not combining. It is not naming posts.** All groups in one
  question of each kind, still by id, is 14 questions instead of 400 for 100
  groups, but 174 KB up instead of 228 (measured). By name it is 9 KB.
- **Likes and deletions by kind bring all of Nostr's.** `"#k": ["1111"]`
  matches every like of every comment anywhere. One relay got about 900
  comments a day in December. With a like or two for each, that is 10 to 20
  likes we don't want in every quiet check, and thousands after a week away
  (an estimate; [one command](#what-only-a-real-relay-can-tell) settles it).
  The cost would follow Nostr's size, not ours.
- **Several parts in one question save little.** khatru counts each part
  against its limit, nostream and rnostr take 10 parts, and the answers come
  mixed, so Kremvax can't tell which part a relay cut short
  ([limits](relay-limits.md)). With 7 questions left, it would save 6 round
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
- **Could break:** nothing. Other clients ignore extra tags. A like of
  574 bytes grows by 54 in `comp.lang.lisp`, and by 93 in
  `nostr.apps.kremvax.emacs`.
- **Why first:** it only helps with what is sent from then on, by people
  who have updated. Every version released without it leaves more copies of
  Kremvax in use whose likes only the whole sync finds. With few people and
  about 50 likes so far, waiting is still cheap, and gets dearer.
- **Work:** small. It is a change to the protocol, so it is the user's call.
- **The names above the group too,** as posts have them. Then asking by branch
  (step 10) finds likes, and someone who follows `comp.lang` also gets the
  likes in `comp.lang.lisp`. They can't be added to old likes later.
- **Instead of:** asking by kind (above), or by the authors of stored posts,
  which needs no new tags but grows by 67 bytes a person (1.5 KB for 20
  people, measured).

### 2. A short check between whole syncs

Seven questions, each with one part, all from the time this relay last
answered in full, less 10 minutes:

```text
{"kinds":[1111,5], "#t":[group names]}        posts and deletions
{"kinds":[7],      "#t":[group names]}        likes, with today's flood limit
{"kinds":[1111],   "#I":[group ids]}          threads from other clients
{"kinds":[1111],   "#p":[me]}                 replies to you
{"kinds":[1111],   "#P":[me]}                 posts in your threads
{"kinds":[7],      "#p":[me], "#k":["1111"]}  likes of your posts
{"kinds":[0,30000],"authors":[people]}        step 3
```

- **Saves:** the table above. Time for each relay goes from 4 to 10 seconds
  to 1 or 2 (0.12 to 0.25 seconds a question, measured). Two relays take 14
  seconds today, 1 of them to connect, and would take 3 to 4.
- **Towards the goal:** stored posts no longer matter at all. Groups cost 78
  bytes each, in three lists of names, and no more questions.
- **When the whole sync runs:** when the last one is more than a day old, also
  at the start. If every start made one, opening Kremvax often would cost
  what it does today. The same goes for `kremvax sync`, which the Emacs
  client uses: as a whole sync every time, it would save nothing there.
  - **For each relay,** and only a whole sync that the relay answered in full
    counts. Otherwise a question it refused would wait a day, where since
    alpha.26 it is asked again at the next sync. A relay that never answers
    in full, as a strict one does from 24 groups on, is tried again after an
    hour, not at every check.
  - **Asking for one** needs a way: `kremvax sync --whole`, and one in the
    graphical client.
  - **Following a group** needs that group's first look back, as today, and
    not a whole sync of every group.
- **Could miss, until the next whole sync:**
  - likes and deletions without group tags: from older versions and other
    clients. Not likes of your own posts ([below](#likes-of-your-posts));
  - replies from other clients that name the thread but not the group. None
    seen so far;
  - a like of your post taken back, in a group you don't follow;
  - a post that reaches a relay more than 10 minutes late
    ([below](#late-posts));
  - anything, if this computer's clock is more than 10 minutes fast.
- **Brings along:** posts in the groups below one you follow, since they carry
  its name too. Following `comp.lang` finds those in `comp.lang.lisp`. A scan
  in Browse gets such posts as well, and has rules for what to keep.
- **Other clients and relays:** plain questions that every relay software we
  read accepts. What other clients write is read as before, but may show up
  a day late.
- **Work:** medium. It is new code beside the old. Most of the care goes
  into when the whole sync runs, and into a flood, of likes or of posts,
  which must not fill the answer again at every check.
- **Tests:** the library's tests sync about 220 times and the command line's
  24, often twice in a row, and were written for a whole sync each time. The
  library's stay as they are if its `sync()` goes on being a whole sync, and
  a new call applies the rule. The command line's then ask for a whole one
  where they sync twice.
- **Needs:** step 1, or likes of other people's posts come only with the
  whole sync.
- **Makes unnecessary:** the combined question, likes only when a thread is
  opened, waiting longer while nothing happens, and sending without a whole
  sync: a post or a like is then followed by a short check.
- **Makes possible:** staying connected. Its 7 questions can be left open on
  every relay; today's 34 can't ([limits](relay-limits.md)).

#### Likes of your posts

The likes people care about most are those of their own posts. A like names
the author of the post already, in its `p` tag, so the last question but one
finds them by your key. It doesn't need step 1:

- **No wait for the whole sync,** also for likes by people on older versions
  of Kremvax, and in groups you don't follow. Only a like sent long after it
  was made is late, as [posts are](#late-posts).
- **Cheap:** 219 bytes up and 43 down when there is nothing new, with 64
  posts or 10,000. It found the same likes as asking by the ids of the posts
  (measured on a local relay).
- **Why `"#k": ["1111"]`:** without it, every reaction to your notes in other
  clients comes along ([Likes](../likes.md)). A like by a client that leaves
  `k` out waits for the whole sync. All 53 likes that one person's Kremvax
  holds have both tags.
- **Not instead of the question by group:** that one is for the hearts on
  everyone else's posts.

Amethyst finds likes of your posts by `#p` too
([what other clients do](relay-limits.md#what-other-clients-do)).

#### Late posts

A post has the date when it was written. One written offline reaches relays
with an old date. So does one that Kremvax offers again to a relay that was
down.

**From the command line it is the usual case:** `kremvax post` keeps a post
until the next `kremvax sync`, which may be hours later.

- **Today** each group is asked from 10 minutes before its newest post. In a
  quiet group that goes back far enough. In a busy one, a post that is later
  than that is never found.
- **The short check** finds it only if it was written after the check
  before, less 10 minutes. Someone who syncs by hand twice a day misses few.
  With the graphical client open, which checks every 5 minutes, a post sent
  more than 10 to 15 minutes after it was written is missed in every group.
- **The whole sync** finds it, if it was written after the newest post that
  the last whole sync saw in that group. In a busy group that goes back
  further than today. It holds only if short checks leave the whole sync's
  positions alone. The code allows that: a position moves with the newest
  item a relay sends, stored already or not. What is older is missed, as
  today.

**How soon and how far back pull apart.** A whole sync every hour shows a
late post within the hour, and in a busy group looks back an hour. One a day
looks back a day, and shows the post up to a day late.

So with the graphical client open, a post sent an hour after it was written
shows up to a day late. Today a quiet group shows it at the next sync. Of
all that the short check gives up, we think this is the most.

What could help. Negentropy (step 6) is the full cure, but
`relay.primal.net` has it switched off:

- **Sending at once from the command line,** when relays can be reached.
  Most late posts are then never late. It changes how the command line
  works, so it is the user's call.
- **A longer margin in the short check:** an hour, not 10 minutes. It covers
  a post sent within the hour. Each new post then comes about 12 more times
  from each relay, about 16 KB (estimate). A quiet check costs the same.
- **Looking back by date** now and then, over the last days, on a relay
  without negentropy. Everything from those days comes again.

### 3. People: only what changed

Profiles and trust lists with a date, in the short check. The whole sync
goes on fetching them whole.

**Someone new is fetched whole, once:** a person you have just started to
trust, and those they trust. Their profile and list are older than the last
check, so a question with a date wouldn't find them before the next whole
sync. Until then their trust would count for nothing, and they might have no
name. The same goes for the author of a new post, as today. Someone who has
no profile or list on a relay is asked about whole once, not at every check.

- **Saves:** 7.5 of today's 36 KB down. With 1,000 people trusted, 2,314 KB
  down becomes 0.4 (measured). Upload stays 67 bytes a person.
- **Could miss:** a changed profile that reaches a relay late, until the
  whole sync.
- **Work:** small, as part of step 2.

### Then: stop, and go back to spreading posts

After steps 1 to 3, one more relay costs about 0.7 MB a day, which is about
what an hour costs today. We would then:

- watch `kremvax traffic` for some days, with the graphical client open, and
  above all what the whole sync finds that the short checks missed;
- go back to [spreading posts](backup-relays.md), starting with step 5.

### 4. A cheaper first scan in Browse

Not among the first three, but before we invite many people, or read from
more relays. It happens only once for each relay. But when steps 1 to 3 are
done, it is the largest thing Kremvax asks:

- One person's took 3.7 MB from `relay.ditto.pub` and 0.6 MB from
  `relay.primal.net`, for 3 new items (measured, 2026-12-31). On Ditto that
  is what five days of short checks would cost. The next scan took 5 KB.
- Two thirds of it on Ditto was the question for every group: 2,500 posts,
  nearly all in one-word groups, which Browse leaves out
  ([why](dotted-groups.md)), or here already.
- Every newcomer pays it, since the graphical client scans by itself when
  Browse is first opened. So does everyone for each relay they add to read
  from.

It doesn't depend on the other steps. Three ideas for how, none measured:

- **Fewer posts for the question about every group.** Browse uses it only
  to learn which top-level names have Kremvax groups under them. It takes the
  newest 2,000 posts, whole. On Ditto those are nearly all from other
  clients, so they can also crowd out what it is looking for.
- **Not asking it where the names are known:** from the groups you follow,
  from posts already stored, and perhaps from a short list that comes with
  Kremvax. Then it is asked rarely, or when you ask.
- **Naming the root kind in the questions under a name:** `"#K": ["#",
  "1111"]` beside the `#t`. Comments on notes and web pages that use the
  same hashtag then stay on the relay. Two tags in a part are inside every
  limit we read. It would miss replies from clients that leave `K` out.

### Later, when something calls for it

| | Step | When | Note |
|---|---|---|---|
| 5 | Remembering which relay has which post | With spreading posts | Saves no traffic in a sync. Answers "which relays have my posts?" without asking: 87 KB for 64 posts today |
| 6 | Negentropy for the whole sync | With spreading posts | "Do we have the same?" for about 1 KB. `relay.ditto.pub` offers it, `relay.primal.net` has it off. It is the right tool for posts that arrive late |
| 7 | Whole sync: all groups in one question of each kind, and reading the store once | Someone follows over 20 groups, or holds thousands of posts | 28 of today's 34 questions become 4, and 400 of 404 become 14 (measured). Kremvax's own work no longer grows with groups. It needs one date for all groups, which gives up the wide look back, so it comes after step 6. Until then, from 24 groups on, a strict relay refuses part of each whole sync, as today |
| 8 | Staying connected | Posts should arrive in seconds | Leaves the short check's questions open. Also saves connecting 288 times a day. Graphical client only |
| 9 | Not holding questions back | Any time | Time only: 40 ms a question on a local relay. Matters less with 7 questions |
| 10 | Asking by branch | Hundreds of groups | 80 KB up becomes 1.7 (measured). Posts of groups you don't follow come along. It also needs `"#K": ["#"]` in place of the list of group ids, which alone keeps it at 28 KB (measured). That brings the threads of every hashtag group: few on the relays we surveyed, but `relay.ditto.pub` holds 2,500, so [count first](#what-only-a-real-relay-can-tell) |
| 11 | Showing traffic in the graphical client | Any time | Saves nothing. `kremvax traffic` already counts the graphical client |

## The decisions that are the user's

1. **Tag likes and deletion requests with their group, from the next version
   on?** Decided on 2026-12-31: yes, with the names above the group. What is
   left to decide is whether step 1 is released by itself, before step 2 is
   built. We recommend yes: it is small, harmless to others, and the only step
   where waiting costs something.
2. **How late may things be that only the whole sync finds?** That is: how
   often it runs by itself. We recommend when the last one is more than a day
   old, and when you ask. For the first weeks, more than an hour old: people
   still run versions that don't tag their likes, and it shows what the short
   check misses. That costs about 2 MB a day, not 0.7. The same rule for the
   graphical client and for `kremvax sync`.

   It also decides how late a [late post](#late-posts) shows while the
   graphical client is open. If a day is too long for that, the choice is
   between sending at once from the command line and a longer margin in the
   short check. We recommend sending at once.
3. **Stop after step 3, and go back to spreading posts?** We recommend yes,
   with step 4 done before we invite many people, or read from more relays.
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
- **From the command line, most posts are late posts:** written now, and
  sent at the next sync. Today's sync finds them in a quiet group. A check
  every 5 minutes, from the time of the last one, doesn't.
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

How many threads in hashtag groups `relay.ditto.pub` got in the last day,
from any client. It is what `"#K": ["#"]` would bring there, in place of the
list of group ids. One count again:

```bash
spikes/discovery/target/release/discovery-spike count wss://relay.ditto.pub "{\"kinds\":[1111],\"#K\":[\"#\"],\"since\":$(( $(date +%s) - 86400 ))}"
```

What each default relay says about itself: its version and its limits. One
small page each:

```bash
curl -s -H 'Accept: application/nostr+json' https://relay.ditto.pub
```

```bash
curl -s -H 'Accept: application/nostr+json' https://relay.primal.net
```
