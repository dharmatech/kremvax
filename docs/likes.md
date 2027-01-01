# Likes

Date: 2026-12-22. Status: phases 1 and 2 are built. dharmatech tried each
by hand the same day and kept it as it was. How they work now is in the
spec (sections 4.7, 5.7, 6 and 7), [gui.md](gui.md) and
[json-output.md](json-output.md). Phase 3 is not started.

## Summary

- **A like is a standard Nostr reaction** (NIP-25, kind 7, content `+`),
  so other clients can show ours and we can show theirs.
- **A like counts if the thread would show you a post by that person.**
  Mutes and the reading mode decide, as they do for posts, so there is
  no new setting and a crowd of new keys can be left out.
- **A flood can't fill your disk, or crowd out your friends.** Sync takes
  at most 2,000 reactions for each 200 posts, and asks separately for
  those of the people you trust.
- **Emoji reactions are stored but not shown,** so that a later version
  can show them without fetching everything again.
- **You hear about likes of your posts quietly** (phase 2): a list of
  their own, a small grey number, and a sentence in the status line.

## 1. What the network does

NIP-25 says that `+` or an empty content is a like, `-` a dislike, and
that an emoji should be taken as neither. Asked on 2026-12-22, read only,
relay.primal.net gave the newest 4,492 reactions to comments (kind 1111):

- 39% were `+`. Nearly all the rest were emoji: 😂 9%, ❤️ 7%, 👍 6%.
- All of them had exactly one `e` tag.
- In 76 of 4,409 cases, one person had reacted to one post more than
  once. So people are counted, not events.

nos.lol could not be reached that day, so this is one relay's picture.

## 2. Phases

| Phase | In |
|---|---|
| 1 Like and count (**built**) | A heart on each post, how many like it and who, and taking it back; `kremvax like` and `unlike`, and likes in `show` and the JSON. Likes are fetched for the groups you subscribe to. |
| 2 Likes of your posts (**built**) | "nooga and 2 others liked your post", in any group, quieter than replies and not counted as unread. Asked for by the ids of your posts: by `p` tag, reactions to your notes in other clients would come too, and the `k` tag that would tell them apart is optional (1,557 of the newest 2,496 reactions of all kinds had one). |
| 3 Using likes | Sorting threads by likes; showing emoji reactions; a like from someone you trust making a newcomer known in the thread, as a reply does. |

## 3. How phase 1 works

**The like** carries `["e", post, "", author]`, `["p", author, ""]`,
`["k", "1111"]` and, since 2026-12-31, the
[index tags](spec.md#43-group-index-tags) of the post's group: `comp`,
`comp.lang` and `comp.lang.lisp`. It counts at once and goes out with the
next sync, or at once from the command line, like a post. It is public. A post's own author can't like it.

**Taking it back** is a deletion request (NIP-09) for the like, with
`["k", "7"]` and the index tags of the post's group, also when the like is
from an older version and has none. A like still in the outbox is dropped
from it, and the request is sent all the same, in case a sync is sending
the like just then. A new like is dated after the last one taken back: made
in the same second it would be the same event, which the request covers.

**Counting** happens when a thread is read, from the local store:

- each person counts once, however often they liked the post;
- a post's own author doesn't count;
- people you muted don't count;
- in the reading modes that hide people you don't know, those people
  don't count. Someone known in that thread does.

What isn't counted is said: "Not counted: 950 from people you don't
know". The user is named first, then the people they trust, the nearest
first, then the rest, the earliest first. People without a stored
profile are only counted.

**Syncing** adds one query for each 200 posts in a group,
`{"kinds":[7], "#e":[...], "since": T}`, with a position of its own. The
query for deletion requests now names the likes too, which is how
someone else's change of mind arrives.

- That is the whole sync, which runs once a day. Since alpha.28, the [short
  check](design/short-check.md) before it asks for likes by the group's name,
  which is what the index tags are for.
- The limit of 2,000 is for each such query on each relay. When there
  are more, the newest are kept, the position moves to the time of the
  sync, so the flood isn't fetched again, and the same query is sent with
  `"authors"`: you and the people you trust.
- What is lost is likes by people you don't trust, older than the newest
  2,000 of a flood. Sync's details say when that happened.

**In the window,** the heart is beside Reply: an outline, filled and red
while you like the post. On your own posts it is grey, not a button, and
only there once someone likes the post. The heart left less room in a
post's first line, so the buttons are now a block of their own that
never wraps, and the name, date and tags wrap beside it. Before, in a
narrow window, ⋯ could end up on a line of its own
([issue #2](https://github.com/dharmatech/kremvax/issues/2)).

## 4. Decisions

Proposed and agreed on 2026-12-22, after trying it:

1. **Whose likes count:** the rule above.
2. **No dislikes,** though the standard has them.
3. **No liking your own posts.** You see the count, not a button.
4. **Only `+` counts.** ❤️ and 👍 are not likes, as NIP-25 says.
5. **No notice when you like something.** The heart says it. A trust list
   gets a notice that it is public; a like doesn't.

## 5. Not in phase 1

- Likes in a group you only look into from Browse, or on a thread under
  Replies to you in a group you don't subscribe to. You can like posts
  there, but see only your own likes.
- Anything about likes in the thread list.
- The status line after a sync counts likes among "new posts or
  updates".

## 6. What was checked

- Tests: counting, mutes, both hiding modes, someone known in the thread,
  a person who likes twice, liking and taking back three times within a
  second, a like whose deletion request is older than the last sync, and
  a flood with a small limit.
- The real-relay tests, with a new one for likes, pass on khatru with LMDB
  and with Badger. Not run on public relays.
- `sample-bad-actors like-flood`: 2,500 new keys like two ads, and one
  person you can trust liked a question before them. In a debug build the
  first sync took 4 seconds and the next 1.4. Showing the ad's thread took
  0.06.
- The window by screenshot: both themes, tooltips, all three switch
  positions but Hide, and the narrowest window.

The walkthrough is
[2026-12-22-likes.md](walkthroughs/2026-12-22-likes.md).

## 7. Phase 2: likes of your posts

Proposed on 2026-12-22, agreed as proposed before building, and kept the
same day after trying it.

**Where it shows.** An entry of its own, **Likes**, under Replies to you.
It lists your posts that people like, the latest like first: who (`nooga
and 2 others`), and under that which post and its group. Choosing one
opens its thread at the post. A small grey number says how many posts
have new likes. The status line says it once, after the sync that brings
it: `nooga and 2 others liked your post.`

- Not inside Replies to you: that lists threads, by their newest reply,
  and a like is of one post.
- Not only in the status line: the next sync overwrites it, often within
  five minutes.

**What is news.** A like that counts (section 3), made since this home
first ran a version that tells of likes, until you open Likes, which
settles all of them. Older likes are listed, but never announced, whether
they were here already or arrive later, with a new relay, a new
subscription or an imported key.

- The number counts posts, not people, so a flood on one of your posts
  adds 1 in Show and nothing in Collapse or Hide.
- Opening Likes settles the likes it leaves out as well. Otherwise a flood
  would be news on going back to Show.
- Reading the thread settles nothing: it doesn't say which likes are new.
- In a thread you muted, no like is news, and the post isn't listed.
- In `state.db`, the time is a `meta` entry, `likes_since`, and likes you
  have seen get read marks, as posts do. The schema version stays 5, so
  alpha.13 can still open the home.

**Grouping, and taking back.** One row for each post. Those whose likes
are new are named first, then as in the thread's tooltip. The names carry
the ✓ of people you trust, or `(not the nooga you trust)`: anyone can take
a name. A like taken back is gone without a word, and so is the row if it
was the only one. A person's like of a post is news once: after you have
seen it, taking it back and liking the post again is not.

**The command line.** `kremvax likes` lists them and settles them, with
`--json` too; `--peek` leaves them new, for a front end that wants the
number. `sync` says what the status line does, and its JSON gets `likes`,
the ids of your posts with new likes. The feature name is `likes_of_you`.

**Syncing.** Likes in the groups you subscribe to arrive already. For your
posts in other groups, sync asks by their ids, with phase 1's limit and
its second request for the people you trust, then for deletion requests
for those likes. Each post has a position of its own, so a post that turns
up later is asked about from when it was written. Someone who only posts
where they subscribe costs no query.

### Not in phase 2

- A post you wrote on another computer, in a group you don't subscribe
  to, until this home has the post, by a scan or a reply to it.
- Marking which likes are new in the thread itself.
- Turning the news off. Muting someone, or a thread, works.

### What was checked

- Tests: someone who subscribes to nothing, older likes with an imported
  key, taking back and liking again before and after seeing it, mutes, the
  reading modes, someone known in the thread, a muted thread, a deleted
  post, a flood with a small limit, and the JSON. The real-relay test for
  likes has a part for this, and passes on khatru with LMDB and with
  Badger. Not run on public relays.
- alpha.13 opens a home that this version used, and the other way around.
- `sample-bad-actors like-flood --post ID`, which is new: 2,500 new keys
  like one of your posts. A sync then takes 3.3 seconds in a debug build,
  as long as in alpha.13, since the flood is asked for again until its 10
  minutes for clocks are over. `kremvax likes` took 0.09.
- The window by screenshot: both themes, the narrowest window, the
  tooltip, a thread opened at a post far down, and Show and Collapse.

The walkthrough is
[2026-12-22-likes-of-your-posts.md](walkthroughs/2026-12-22-likes-of-your-posts.md).
