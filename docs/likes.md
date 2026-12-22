# Likes

Date: 2026-12-22. Status: phase 1 is a prototype on the branch `likes`,
for dharmatech to try by hand. Phases 2 and 3 are not started.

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
| 1 Like and count (**prototype**) | A heart on each post, how many like it and who, and taking it back; `kremvax like` and `unlike`, and likes in `show` and the JSON. Likes are fetched for the groups you subscribe to. |
| 2 Likes of your posts | "nooga and 2 others liked your post", in any group, quieter than replies and not counted as unread. Asked for by the ids of your posts: by `p` tag, reactions to your notes in other clients would come too, and the `k` tag that would tell them apart is optional (1,557 of the newest 2,496 reactions of all kinds had one). |
| 3 Using likes | Sorting threads by likes; showing emoji reactions; a like from someone you trust making a newcomer known in the thread, as a reply does. |

## 3. How phase 1 works

**The like** carries `["e", post, "", author]`, `["p", author, ""]` and
`["k", "1111"]`. It counts at once and goes out with the next sync, like a
post. It is public. A post's own author can't like it.

**Taking it back** is a deletion request (NIP-09) for the like, with
`["k", "7"]`. A like still in the outbox is dropped from it, and the
request is sent all the same, in case a sync is sending the like just
then. A new like is dated after the last one taken back: made in the
same second it would be the same event, which the request covers.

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

Proposed on 2026-12-22, to be checked by using it:

1. **Whose likes count:** the rule above.
2. **No dislikes,** though the standard has them.
3. **No liking your own posts.** You see the count, not a button.
4. **Only `+` counts.** ❤️ and 👍 are not likes, as NIP-25 says.
5. **No notice when you like something.** The heart says it. A trust list
   gets a notice that it is public; a like doesn't.

## 5. Not in the prototype

- Likes in a group you only look into from Browse, or on a thread under
  Replies to you in a group you don't subscribe to. You can like posts
  there, but see only your own likes.
- Anything about likes in the thread list.
- The status line after a sync counts likes among "new posts or
  updates".

Left for when it is kept: the spec (sections 2, 4, 6 and 9),
[gui.md](gui.md) and [json-output.md](json-output.md).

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
