# Kremvax protocol spec

Version 0.4, draft. Everything here may change.

This document says exactly which Nostr events Kremvax creates, and how
Kremvax reads events created by other clients. It covers the protocol only:
how the client stores data and draws its screens is described elsewhere.

The key words MUST, SHOULD and MAY are used as in RFC 2119.

## 1. Goals

- Threaded discussion in named groups, shown as nested trees.
- Groups arranged in a hierarchy that people can explore.
- Readable by other Nostr clients: every event Kremvax creates is a valid
  NIP-22 comment, following the open topical communities draft from the
  Damus project.
- Local first: everything fetched is kept locally and can be read and
  answered offline.
- As few event types and rules as possible.

## 2. Overview

Kremvax uses three ideas:

| Idea | What it is |
|---|---|
| Group | A dotted name such as `comp.lang.lisp`. It exists as soon as someone posts to it. Nobody owns it. |
| Thread | A post that starts a discussion in a group. |
| Reply | A post that answers a thread, or answers another reply. |

Threads and replies are both kind 1111 events (NIP-22 comments). They
differ only in their tags.

Kremvax also uses these standard events:

| Kind | Purpose | Spec |
|---|---|---|
| 0 | Profile (name, about, picture) | NIP-01, NIP-24 |
| 5 | Deletion request | NIP-09 |
| 7 | Like (a reaction) | NIP-25 |
| 30000 | Trust list (a follow set) | NIP-51 |

## 3. Groups

### 3.1 Names

A group name is one or more components joined by dots.

```text
name      = component *( "." component )
component = ( lower / digit ) *( lower / digit / "+" / "-" / "_" )
lower     = "a" .. "z"
digit     = "0" .. "9"
```

- A name MUST NOT be longer than 99 bytes, so that its identifier
  (section 3.2) fits in 100 characters. Some relays do not index longer
  tag values, which would make the group impossible to query.
- Names are ASCII only in this version.
- Clients normalize input by trimming whitespace and lowercasing, then
  reject anything that does not match the grammar.

Examples: `comp.lang.lisp`, `comp.lang.c++`, `sci.math.lean`,
`comp.os.linux.nixos`, `rec.music`.

### 3.2 Identifiers

On the wire, a group is a NIP-73 hashtag identifier: `#` followed by the
name.

```text
comp.lang.lisp  ->  #comp.lang.lisp
```

### 3.3 Hierarchy

The hierarchy comes from the names alone. The parent of `comp.lang.lisp`
is `comp.lang`, whose parent is `comp`.

- There is no event that creates a group. A group exists when it is used,
  as in Usenet's `alt.*` hierarchy.
- Any name with a dot can have threads, so `comp.lang` can have threads
  of its own as well as subgroups.
- A *top-level name*, one word such as `comp`, is only a heading for the
  groups under it. A client MUST NOT start a thread in one. As an
  identifier it is an ordinary hashtag, `#comp`, which other Nostr clients
  post to; see "Groups from other clients" below.
- Who curates the hierarchy (directories of recommended groups) is left for
  a later version. See section 10.

**Exploring.** Only posts show that a group exists, so a client finds
groups, and sees how active they are, by fetching posts from groups the
user doesn't subscribe to. Kremvax calls this a *scan*:

- A scan of part of the hierarchy, such as `comp.lang`, asks each relay
  for everything under it by its index tag (section 4.3), and for the
  threads in the group `comp.lang` itself, which also finds threads from
  clients that write no index tags (section 6). For a top-level name, such
  as `comp`, the first query is enough, unless the user follows the group
  of that name.
- No query lists every top-level name. To scan everything, a client asks
  for every post rooted at a hashtag (`"#K": ["#"]`): every thread, from
  any client, and replies in strict NIP-22 style. That query has no
  natural bound, so a client SHOULD limit it; Kremvax takes at most 2,000
  posts from each relay, the newest, however old. Kremvax replies don't
  match it (their `K` is `1111`), so Kremvax then scans each top-level
  name with Kremvax posts in the groups under it.
- What a scan fetches is classified (section 5.2) and stored like synced
  posts (section 7), so a group can be read, and answered, before
  subscribing.
- Posts in a top-level name come along, since relays can't be asked for
  names with a dot only. A scan drops them, and doesn't fetch their
  authors' profiles, unless the user follows the group. A reply goes by
  the group of its thread, fetched first if it is not stored, or if no
  relay has it, by its index tags.

A group's activity is computed from the posts stored locally, never
taken from a count someone else publishes. Kremvax shows, for each group,
the threads and posts in the last 30 days and in all, how many people
posted, and when the last post was written. A reply whose thread is not
stored counts under the group its index tags name until the thread
arrives; meanwhile the client tries to fetch the thread by id (section
5.3). The groups form a tree of names: a name with groups under it is a
branch even if nobody posted to it, and a branch's counts take in every
group under it, each person counted once.

**Groups from other clients.** Other Nostr clients post to hashtag groups
too, under single words such as `asknostr`. A single word is a valid name:
a user can follow such a group by typing it, then read it, answer in it
and keep it in sync like any other. But a client that explores leaves it
out: it neither lists the group nor counts its posts under the top-level
name, whoever wrote them.

A name with a dot is listed when any of its stored posts *carries index
tags*: its `t` tags are exactly those of section 4.3 for its group, one
for the group and one for each ancestor, and no others. (Clients that add
a `t` tag for every hashtag in a post's text may include the group's own
name among others.) It is also listed when the user follows it, and when
it is a branch above a group that is listed. For a single word this check
says nothing: a post whose only hashtag is the group's own name has the
same `t` tag as a Kremvax post. `docs/design/dotted-groups.md` has the
reasons, and what else was considered.

## 4. Events Kremvax creates

### 4.1 Thread

A thread is a top-level NIP-22 comment whose root scope is the group.

```json
{
  "kind": 1111,
  "content": "Do you reach for macros or plain functions when building a DSL?",
  "tags": [
    ["I", "#comp.lang.lisp"],
    ["K", "#"],
    ["i", "#comp.lang.lisp"],
    ["k", "#"],
    ["subject", "Macros vs. functions for DSLs"],
    ["t", "comp"],
    ["t", "comp.lang"],
    ["t", "comp.lang.lisp"]
  ]
}
```

| Tag | Required | Meaning |
|---|---|---|
| `I` | MUST | Root scope: the group identifier. Exactly one. |
| `K` | MUST | Root kind: `#` (a NIP-73 hashtag). |
| `i` | MUST | Parent: the same group identifier (a top-level comment's parent is its root). |
| `k` | MUST | Parent kind: `#`. |
| `subject` | SHOULD | The thread's subject line (NIP-14). Under 80 characters. |
| `t` | MUST | Group index tags. See section 4.3. |

A thread has no `E`, `e`, `P` or `p` tags for its root or parent, because
a group has no author.

### 4.2 Reply

A reply points to the thread's first post as its root, and to the post it
answers as its parent. This follows the open topical communities draft.

```json
{
  "kind": 1111,
  "content": "Functions first. I only reach for a macro when evaluation order matters.",
  "tags": [
    ["E", "<thread-id>", "<relay-hint>", "<thread-author>"],
    ["K", "1111"],
    ["P", "<thread-author>", "<relay-hint>"],
    ["e", "<parent-id>", "<relay-hint>", "<parent-author>"],
    ["k", "1111"],
    ["p", "<parent-author>", "<relay-hint>"],
    ["subject", "Macros vs. functions for DSLs"],
    ["t", "comp"],
    ["t", "comp.lang"],
    ["t", "comp.lang.lisp"]
  ]
}
```

| Tag | Required | Meaning |
|---|---|---|
| `E` | MUST | Root: the id of the thread's first post. |
| `K` | MUST | Root kind: `1111`. |
| `P` | MUST | Author of the thread's first post. |
| `e` | MUST | Parent: the id of the post being answered. For a direct answer to the thread, this is the same id as `E`. |
| `k` | MUST | Parent kind: `1111`. |
| `p` | MUST | Author of the post being answered. |
| `subject` | SHOULD | Copied from the parent. The author MAY change it when the topic drifts. |
| `t` | MUST | Copied exactly from the thread's first post. If that post has none (it came from another client), derived from its group as in section 4.3. |

Relay hints SHOULD name a relay where the referenced event was seen. When
no hint is known, use an empty string.

A reply MUST NOT carry an `I` tag: the group is known from the thread's
first post, and a second root scope would be ambiguous under NIP-22.

### 4.3 Group index tags

Every thread and reply carries a `t` tag for its group and one for each
ancestor of its group:

```text
comp.lang.lisp  ->  ["t", "comp"], ["t", "comp.lang"], ["t", "comp.lang.lisp"]
```

Why: relays index single-letter tags but cannot match prefixes. With these
tags, one relay query (`"#t": ["comp.lang"]`) finds every thread and reply
anywhere under `comp.lang`. That makes the hierarchy explorable. It also
lets a client find new replies by group even when it has never seen the
thread they belong to.

The `t` tags are only an index. Which group a post belongs to is decided
by the `I` tag of the thread's first post (section 5.4), never by `t`
tags. Other clients may use the same hashtags for unrelated posts.

**Likes and deletion requests** (sections 4.5 and 4.7) carry the same tags,
for the group of the post they are about. Then one query for a group's name
can find them too, without listing the ids of its posts.

- The group is the one the post belongs to (section 5.4); for a reply in
  strict NIP-22 style, the one in its own `I` tag. The tags are made from the
  group's name, and not copied from the post, which may carry other hashtags.
- When a reply's thread is not stored, the group is the one its index tags
  name, if its `t` tags are exactly such a set (section 3.3). When nothing
  says which group it is, the like or the request has no `t` tags.
- Those from other clients, and from Kremvax up to alpha.27, have none. So a
  client MUST NOT take a query by group for all the likes and deletion
  requests there are.

These index tags are the only rule in this spec that goes beyond NIP-22 and
the open topical communities draft. Other clients ignore them.

### 4.4 Body text

NIP-22 defines comment bodies as plain text with no formatting. Kremvax
writes plain text that follows a few long-standing conventions, so it reads
naturally in any client:

- Blank lines separate paragraphs.
- Lines starting with `>` quote earlier text.
- Lines starting with `-` or `*`, or with a number and `.` or `)`, then a
  space and some text, are items of a list.
- `*emphasis*`, `**strong**` and `` `code` ``.
- Code blocks fenced with three backticks.
- Bare URLs. A URL ending in `.png`, `.jpg`, `.jpeg`, `.gif` or `.webp`
  MAY be shown as an inline image.

Lists follow Markdown, with these differences, so that what was typed as
text still reads as typed:

- What belongs to an item, such as more text or a nested list, is indented
  at least two spaces more than its marker, under a number too. A line
  that isn't indented ends the list, even with no blank line before it.
- A list can start right under a line of text, but a numbered one only
  with 1: a sentence can wrap just before "1984.".
- Numbers count up from the first. An item whose number that would change
  starts a new list, unless all the numbers are the same, as in `1.`,
  `1.`, `1.`.
- A line starting with `+` is text, and so is a number with zeros before
  it.

Clients SHOULD limit how deep quotes and lists nest, since anyone can write
a line of a thousand `>`, and SHOULD show what is deeper as text. Kremvax
stops at 20 quotes and eight lists.

Clients MUST NOT interpret HTML.

Mentions and references use NIP-21 `nostr:` URIs:

- To mention someone, write `nostr:npub1...` in the text and add a `p`
  tag for that pubkey.
- To cite another post, write `nostr:nevent1...` in the text and add a `q`
  tag, as NIP-22 describes.

Kremvax reads `nostr:nprofile1...` mentions too, and shows every mention
by the name the reader's own store gives the key, never by text around
the link. When writing (issue #7):

- An `@word` outside code and quotes is looked up among the people the
  writer trusts, directly or through others, by display name or name
  without regard to case, the nearest first. One match becomes a
  `nostr:npub1...` link. Several equally near stop the post, so that the
  wrong person isn't told. None leaves the word as text.
- A key typed or pasted, `npub1...` or `@npub1...`, becomes a link
  whoever it names.
- Each person mentioned outside quotes gets one `p` tag (a reply's parent
  author has one already). A mention inside a `>` quote keeps its link
  but adds no tag: quoting a post doesn't tell the people it mentions a
  second time.

Kremvax reads `nostr:note1...` links to posts too, and shows every link to
a post by the subject, author and date of the reader's own copy, never by
text around the link. When writing:

- A `nevent1...` or `note1...` typed or pasted without its `nostr:`,
  outside code and quotes, becomes a link.
- Each post linked to outside quotes gets one `q` tag, with its author's
  key where that is known and no relay hint. A link inside a `>` quote is
  kept but adds no tag.
- The author of the post linked to gets no `p` tag: a link doesn't tell
  them. A mention does.

A post that isn't stored locally SHOULD NOT be fetched until the reader
asks for it, and then only from their own relays. The request tells a relay
what they are reading, and a relay named in the link may be one its author
chose for that.

A post that mentions the reader outside quotes is news for them, like a
reply to them: Kremvax lists it with the replies to the user, whatever
group it is in. Sync finds it by its `p` tag.

### 4.5 Deletion

To retract a post, its author publishes a NIP-09 deletion request:

```json
{
  "kind": 5,
  "content": "",
  "tags": [
    ["e", "<post-id>"],
    ["k", "1111"],
    ["t", "comp"],
    ["t", "comp.lang"],
    ["t", "comp.lang.lisp"]
  ]
}
```

The `t` tags are the index tags of the post's group (section 4.3). They
SHOULD be there when the group is known.

Deletion is a request. Relays and clients may honor it, but copies may
survive elsewhere. The request itself stays public, and says which group the
post was in.

### 4.6 Profile

Kremvax reads kind 0 profiles to show names and pictures. It may publish a
kind 0 profile with `name`, `display_name`, `about` and `picture` fields,
starting from the newest version of the user's profile it has, so other
fields (such as `nip05` and `lud16`) are kept. See section 8 for when it
holds back.

### 4.7 Likes

A like is a NIP-25 reaction with the content `+`:

```json
{
  "kind": 7,
  "content": "+",
  "tags": [
    ["e", "<post-id>", "<relay-hint>", "<post-author>"],
    ["p", "<post-author>", "<relay-hint>"],
    ["k", "1111"],
    ["t", "comp"],
    ["t", "comp.lang"],
    ["t", "comp.lang.lisp"]
  ]
}
```

- A like is public, as every event is.
- The `t` tags are the index tags of the post's group (section 4.3). They
  SHOULD be there when the group is known.
- Kremvax makes no dislikes (`-`) and no emoji reactions, and doesn't let
  people like their own posts.
- To take a like back, its author publishes a deletion request (section
  4.5) that names the like, with `["k", "7"]` and the index tags of the
  post's group, also when the like has none.
- A like made after another was taken back MUST have a later
  `created_at` than that one. With the same date it would be the same
  event, which the deletion request covers.

Section 5.7 says which likes count.

### 4.8 Trust list

A trust list names the people its author vouches for. It is a NIP-51
follow set with the `d` tag `kremvax-trust`:

```json
{
  "kind": 30000,
  "content": "",
  "tags": [
    ["d", "kremvax-trust"],
    ["title", "Kremvax trust"],
    ["p", "<pubkey>"],
    ["p", "<pubkey>"]
  ]
}
```

- A trust list is public, so that trust can spread through it.
- There is one `p` tag per person, in the order the author came to trust
  them. Readers use that order to choose between two equally short paths
  to the same person.
- Each version replaces the whole list, so it MUST have a later
  `created_at` than the last. With the same date, relays may keep the old
  one (NIP-01).
- When the author trusts nobody any more, Kremvax publishes an empty
  list, so that relays don't keep the old one.
- Whom the author chose *not* to trust, or muted, is never published.

[web-of-trust.md](web-of-trust.md) says how Kremvax uses these lists.

## 5. Reading events

Kremvax reads liberally: it accepts events from other clients whenever
their meaning is clear.

### 5.1 Validation

- Check every event's id and signature (NIP-01). Drop events that fail.
- Drop events that do not match the filter they were requested with.
- Drop duplicates by id. The same event often arrives from several relays.
- Events dated more than 15 minutes in the future MAY be ignored.
  Kremvax ignores them.

### 5.2 Telling threads and replies apart

For a kind 1111 event:

1. **Thread:** it has an `I` tag holding a valid group identifier, and no
   `E` or `e` tag.
2. **Reply:** it has an `E` tag. Its thread is the `E` id. Its parent is
   the first `e` tag if present, otherwise the `E` id. If its `K` tag
   names an event kind other than 1111, it is a comment on something
   else, such as a note or an article, and is ignored: a thread is always
   kind 1111.
3. **Reply written in strict NIP-22 style:** some clients keep the group as
   the root of every reply, writing an `I` tag for the group and an `e`
   tag for the parent, with no `E` tag. Kremvax treats such an event as a
   reply to its `e` parent, and finds its thread by following parents
   upward until it reaches a thread.
4. **Anything else** is not part of a Kremvax discussion and is ignored.

The `K`, `k`, `i`, `P` and `p` tags are written by Kremvax but not required
when reading, since some clients omit them. A `K` tag that is present is
checked, as in rule 2.

### 5.3 Building a thread tree

- A thread's tree holds its first post and every reply whose thread is
  that post.
- Each reply hangs under its parent.
- If a reply's parent is not available locally, show the reply under the
  thread's first post, marked as having a missing parent. Move it to the
  right place if the parent arrives later.
- If a reply's thread is not available locally, keep the reply aside and
  try to fetch the thread by id.
- Replies under the same parent are ordered by `created_at`, oldest first,
  with ties broken by id.
- If following parents upward ever loops or passes 1,000 steps, attach the
  reply directly under the thread's first post.

### 5.4 Group membership

- A thread belongs to the group in its `I` tag.
- A reply belongs to the group of its thread.
- `t` tags never decide membership.
- If a thread carries more than one valid group `I` tag, the first one
  counts in this version. See section 10.

### 5.5 Subjects

- A thread's subject is its `subject` tag. If it has none, use the first
  line of its body, cut to 80 characters.
- A reply's `subject` is shown only where it differs from its thread's
  subject.

### 5.6 Deleted posts

When a kind 5 deletion request names a post, and its pubkey matches the
post's author, hide the post's body. Keep its place in the tree as a
"deleted" placeholder so the replies under it stay where they are. If
the post starts a thread, hide its subject too.

A client therefore keeps both the post and the deletion request. (Stores
that apply NIP-09 by removing the post, as `nostr-sqlite` does by
default, must have that turned off.)

### 5.7 Likes

- A reaction (kind 7) is to the event its last `e` tag names (NIP-25). It
  is a like when its content is `+` or empty. An emoji is not a like,
  not even ❤️ or 👍. Kremvax stores emoji reactions and dislikes, but
  shows neither.
- A like that its author asked to delete doesn't count.
- A person counts once for each post, however many likes they published,
  and a post's own author doesn't count.
- Keys cost nothing, so a client SHOULD NOT count every like alike.
  Kremvax counts a like if the reader would be shown a post by that
  person in that thread: not if the reader muted them, nor if the
  reading mode hides them there. It says how many it left out.
- A client that tells its user about likes of their posts SHOULD go by
  the same rule, so that a crowd of new keys can't call on them, and
  SHOULD tell of a person's like of a post once: not when it is taken
  back, nor when that person likes the post again.

## 6. Relay queries

Relays index single-letter tags, so each of these is one filter. Lists of
ids SHOULD be split into chunks (for example 200 ids per filter), since
relays limit filter sizes. Long results come in pages (section 7).

| Purpose | Filter |
|---|---|
| New threads in a group | `{"kinds": [1111], "#I": ["#comp.lang.lisp"], "since": T}` |
| New replies to known threads | `{"kinds": [1111], "#E": ["<thread-id>", ...], "since": T}` |
| Replies to a person's posts | `{"kinds": [1111], "#p": ["<pubkey>"], "since": T}` |
| New posts in threads a person started | `{"kinds": [1111], "#P": ["<pubkey>"], "since": T}` |
| Everything under part of the hierarchy | `{"kinds": [1111], "#t": ["comp.lang"], "since": T}` |
| Everything rooted at a hashtag, from any client | `{"kinds": [1111], "#K": ["#"], "since": T}` |
| Fetch posts by id | `{"ids": ["<id>", ...]}` |
| Profiles | `{"kinds": [0], "authors": ["<pubkey>", ...]}` |
| Trust lists | `{"kinds": [30000], "authors": ["<pubkey>", ...], "#d": ["kremvax-trust"]}` |
| Reactions, likes among them | `{"kinds": [7], "#e": ["<post-id>", ...], "since": T}` |
| Deletion requests | `{"kinds": [5], "#e": ["<post-or-reaction-id>", ...]}` |

These filters are used in two ways. A **short check** asks by name and by key
what is new, and takes the same few questions however much is stored. A
**whole sync** asks about each group by the ids of what is stored, which also
finds what doesn't say which group it belongs to, and what came late.

### 6.1 Short check

Eight filters, all with `since`, for all groups and people together:

| Purpose | Filter |
|---|---|
| Replies to the user | `{"kinds": [1111], "#p": ["<user>"]}` |
| Posts in threads the user started | `{"kinds": [1111], "#P": ["<user>"]}` |
| Reactions to the user's posts | `{"kinds": [7], "#p": ["<user>"], "#k": ["1111"]}` |
| Posts and deletion requests | `{"kinds": [1111, 5], "#t": ["comp.lang.lisp", ...]}` |
| Reactions | `{"kinds": [7], "#t": ["comp.lang.lisp", ...]}` |
| Threads from clients that write no index tags | `{"kinds": [1111], "#I": ["#comp.lang.lisp", ...]}` |
| Trust lists, of the user and the people whose lists count | `{"kinds": [30000], "authors": [...], "#d": ["kremvax-trust"]}` |
| Profiles, of the user, the people they trust, and those they chose not to | `{"kinds": [0], "authors": [...]}` |

Asking by name also brings what the user didn't ask for, such as posts in
groups below a subscribed one. A client SHOULD keep what a whole sync would
have brought, and drop the rest:

- a post if its thread is in a subscribed group (section 5.4, so its `t` tags
  alone don't decide), or if it is to the user;
- a reaction if what it is to is stored;
- a deletion request if it names something stored, by the same author.

A new reply may point to a thread that isn't stored. Kremvax then fetches the
thread with its replies, reactions and deletion requests. And it asks for the
profiles of people who wrote new posts, and for those and the trust lists of
people who are newly trusted, each in full the first time.

The `t` tags on reactions and deletion requests are new in Kremvax after
alpha.27 (section 4.3). So a client MUST make whole syncs too, now and then.

### 6.2 Whole sync

Syncing a subscribed group in full uses the first two filters of the first
table, then asks for reactions to the group's posts, and for deletion
requests naming those posts or the reactions to them. Then, whatever the user subscribes to,
sync asks for replies to the user with the `#p` and `#P` filters, two
queries per relay however many groups there are, so a reply to a post in
a group the user only looked into still arrives. Afterwards it fetches
by id any thread or parent that a new reply points to but that is not
stored (section 5.3), including the user's own posts that a reply to
them answers, and the profiles of people who wrote new posts.

Anyone can publish any number of reactions, so a client SHOULD limit how
many it takes. Kremvax takes the newest 2,000 from each relay for each
filter of up to 200 posts. When there are more, it sends that filter
again with `authors`, naming the user and the people they trust, so
that a flood can't crowd them out.

Last, sync asks for reactions to the user's own posts in groups they
don't subscribe to, with the same filter and limit, and for deletion
requests naming those reactions, so that the user hears of likes wherever
they post. It asks by the ids of the posts, not with `#p`, which would
also bring reactions to the user's notes in other clients: the `k` tag
that would tell them apart is optional. Reactions to other people's posts
in those groups are not fetched in this version.

### 6.3 What counts as a reply to the user

What counts is where a post sits, not only how it
is tagged: a post by someone else whose parent is the user's, or whose
thread the user started. Only when the parent is not stored does the
reply's own `p` tag decide. Anyone can tag anyone, so a client shows
replies to the user subject to the user's mutes and reading mode, as
it shows them in the thread.

### 6.4 Scans

Scanning (section 3.3) a prefix such as `comp.lang` uses the "everything
under" filter for `comp.lang` and the "new threads" filter for the group
`comp.lang`; a top-level name the user doesn't follow needs only the
first. Scanning everything uses the "rooted at a hashtag" filter, then
the "everything under" filter for each top-level name with Kremvax
posts under it. Scans, too, fetch missing threads and the profiles of the
authors of new posts they keep; a reply whose thread is still missing is
asked about again at the next scan.

The "new threads" filter also returns replies written in strict NIP-22
style (section 5.2, rule 3), because they carry the group's `I` tag. The
"everything under" filter can return unrelated posts that use the same
hashtag, such as comments on notes, and the "rooted at a hashtag" filter
returns posts in every group. Every result must therefore be classified
as in section 5.2.

## 7. Local-first behavior

- Every valid event received that Kremvax uses (threads, replies,
  reactions, profiles and deletion requests) is stored locally. Anything
  else is dropped, and so is what a scan (section 3.3) or a short check
  (section 6.1) leaves out.
  All reading happens from the local store, so reading works offline.
- A new post is signed when its author finishes writing it, stored locally
  at once (so it appears in the tree immediately), and placed in an outbox.
- The outbox is sent to every configured relay at the next sync. A post
  counts as sent once at least one relay accepts it with an `OK` message.
  Until then it is retried.
  - A client SHOULD send a new post soon after it is written, since short
    checks (section 6.1) find it only if it reaches the relay within about 10
    minutes. Kremvax's graphical client syncs at once, and its command line
    sends the outbox without syncing.
- Relays don't copy posts to each other, so when a post is sent, the
  client notes each configured relay that didn't accept it, because it
  couldn't be reached, didn't answer or refused. Later syncs offer the
  post to those relays again, before the outbox.
  - A relay that was asked and didn't accept a post is not offered that
    post again for a day, and is offered nothing more it missed in that
    sync. One that couldn't be reached is offered everything as soon as
    it can be.
  - The client gives up a week after the first relay accepted the post,
    but at the first sync after a week without any, it offers the post
    once more. Removing a relay from the settings forgets what it missed.
  - A post the user has deleted since, a like taken back, and a profile
    or trust list with a newer version are not offered. The deletion
    request or the newer version is.
  - This covers what is sent from then on. A relay added later doesn't
    get the user's older posts.
- **Most syncs are short checks** (section 6), to all relays at the same time.
  For each relay and question, the client remembers when it last asked, by its
  own clock. The next check asks from 10 minutes before that, because authors
  set `created_at` themselves and clocks drift, and up to 15 minutes from now.
  - The time moves only when the relay answered in full. A question that a
    relay refuses is asked from the same time again, and doesn't hold back the
    others.
  - A check never looks back further than a day. By then a whole sync is due.
  - It takes at most the newest 500 items for each question. When there are
    more, it asks once more for those of the people the user trusts, goes on
    from the time of this check, and then asks about all groups in full, so
    that a flood in one can't hide the others.
  - A time later than now comes from a clock that was wrong, and counts as
    never.
- **A whole sync follows when one is due,** for each relay and group by itself:
  when the relay last answered about the group in full more than a day ago, or
  never, or before the user subscribed. The same goes for the filters about
  the user, and for the profiles and trust lists of the people they trust.
  - What a relay refuses, or doesn't finish, stays due. A client that syncs by
    itself SHOULD leave the relay alone with that for an hour. Groups it was
    asked about longest ago go first, so that a strict relay gets through all
    of them in a few syncs.
  - Kremvax's graphical client does this every hour until the end of January
    2027, to see what the checks miss.
- For each relay and filter of a whole sync, the client remembers the newest
  `created_at` it has seen. The next whole sync asks for events since that time
  minus 10 minutes. Duplicates are dropped by id. A post that arrives after
  that, and is older, is missed.
  - Kremvax keeps one position per relay, group and query: new threads
    (`#I`), replies (`#E`), reactions and deletion requests (`#e`, one
    each). Replies to the user keep one per relay and query (`#p`,
    `#P`). Reactions to the user's posts in groups they don't subscribe
    to keep one per relay and post, so a post that turns up later is
    asked about from its own `created_at`.
  - Scans keep one per relay and query too: everything under a prefix
    (`#t`), the prefix's own threads (the same position as sync's "new
    threads", so a scan that would drop them doesn't ask), and everything
    rooted at a hashtag (`#K`).
  - A position moves only when the relay finished answering (sent EOSE)
    in time, and never past the time of the sync. A refusal (`CLOSED`) or
    a connection lost in the middle of an answer doesn't count as one: the
    question is asked again at the next sync, from the same time. A relay
    that hung up, or refused with `rate-limited`, is asked nothing more
    until then. When there were more
    reactions than Kremvax takes, it moves to the time of the sync, so
    that a flood isn't fetched again.
  - Deletion requests for a reaction are always asked for from the
    reaction's own `created_at`, since a relay may have had the request
    before Kremvax saw the reaction.
  - A thread the relay has not been asked about before, such as one first
    seen on another relay, is asked about from its own `created_at`
    minus 10 minutes, so older replies held by that relay are not missed.
    If the relay hangs up, refuses with `rate-limited` or runs out of time
    before it has answered about the thread's likes and deletion requests
    as well, it is asked about the thread in the same way next time.
- Relays cap how many events one request returns, and do not always say
  how many; some answer a `limit` above their cap with far fewer events.
  Kremvax asks for at most 500 events per request. When a response holds
  20 or more, it may have been cut short, so Kremvax asks again with
  `until` set to the oldest `created_at` received (inclusive, since a
  page can end in the middle of a second), until a response holds fewer
  than 20. If a page brings nothing new, every event in that second has
  been seen; step past it with `until` one second earlier.
- A like of one of the user's posts is news from its `created_at` on, if
  that is after the client first ran on this computer in a version that
  tells of likes, until the user has been shown it. So older likes are
  not announced after an update, an import or a new relay. Both are kept
  locally, like read marks, and never published.
- The first sync of a group has no position. Kremvax then asks each relay
  for everything from the last 30 days, and for at least the newest 100
  threads, however old. With a period alone, a quiet group would look empty,
  or lose its oldest threads without a word. With a number alone, a flood of
  new threads would push out what others wrote the same week.
  - Beyond the 30 days, it counts threads. Replies in strict NIP-22 style come with them, so it
    stops at 500 posts too. The query has an `until`, 15 minutes from now,
    so that posts dated further ahead, which are dropped (section 5.1),
    don't use up the number.
  - For each relay and group, the client remembers how far back it has
    asked: to the oldest thread it took, or to the start, when the relay
    had no more. Like a position, this changes only when the relay finished
    answering.
  - While a relay hasn't been asked back to the start, the client says that
    there may be older threads, and offers to fetch them: the 100 before
    those, not counting threads it already has, with their replies, likes
    and deletion requests. Positions don't move then, since nothing else
    new in the group was asked for.
  - Kremvax until 0.1.0-alpha.26 looked back 30 days instead, and didn't
    remember how far. A group synced with one of those is asked about once
    more in this way, along with what is new.
- The first scan of a prefix takes the newest 2,000 posts from each relay, as
  the scan of everything does (section 3.3), and for the threads in the
  group of that name as many as a first sync would. Later scans of a prefix
  take all that is new.
- The first time it asks for replies to the user, Kremvax looks back 30
  days.
- The client never discards its user's own posts, or threads its user took
  part in. A retention policy for everything else comes in a later phase.

## 8. Identity and keys

- An identity is one Nostr keypair, shown as an `npub` (NIP-19).
- In this version the private key is kept in a local file that only its
  owner can read (mode 0600).
- The key is either made by Kremvax or one the user already has from
  another client, given as `nsec1...` (NIP-19) or 64 hex digits and
  stored the same way. Kremvax never replaces an existing key file.
- The user's profile (kind 0) and trust list (kind 30000, `d` tag
  `kremvax-trust`) are replaceable: publishing one replaces the whole
  event. Every check asks for newer versions of the user's own, and every
  whole sync fetches them. After a key is
  imported, Kremvax publishes neither until a sync has fetched both from
  at least one relay, and that sync takes on the trust list it finds.
- Kremvax never publishes the user's follow list (kind 3), mute list
  (kind 10000) or relay list (kind 10002).
- Encrypted key storage (NIP-49) and separate signing apps (NIP-46) come in
  a later phase. `docs/key-handling.md` surveys what other clients do and
  proposes the order.

## 9. Not in this version

- Emoji reactions, dislikes, zaps and direct messages
- Media uploads
- Editing posts (Nostr events cannot be changed; edits would need a new
  convention)
- Publishing subscriptions as a kind 10073 event, as the open topical
  communities draft proposes
- Per-user relay lists (NIP-65) and efficient set-based sync (NIP-77)
- Relay-based and location-based communities from the open topical
  communities draft
- Moderation, spam filtering and curated group directories

## 10. Open questions

1. **Kind 1 replies.** TUIstr writes replies as kind 1 events with `E`,
   `e` and `I` tags. Should Kremvax read them when their `E` points at a
   known thread?
2. **Cross-posting.** Usenet allowed one post in several groups. NIP-22
   gives a post a single root scope. Multiple `I` tags would be ambiguous.
3. **Edits.** Is there a clean way to supersede a post?
4. **Subscriptions across devices.** Publish them as kind 10073, publicly
   or encrypted to oneself?
5. **Group names beyond ASCII.**
6. **Curated directories.** What event lists groups as a recommended
   hierarchy, and how does a user choose which directories to trust?
7. **Richer formatting.** If plain-text conventions are not enough, define
   an extension for full Markdown.
8. **Client tag.** Add a NIP-89 `client` tag, or leave it out for privacy?

## References

- [NIP-01](https://github.com/nostr-protocol/nips/blob/master/01.md): events, signatures, filters, tag indexing
- [NIP-09](https://github.com/nostr-protocol/nips/blob/master/09.md): deletion requests
- [NIP-14](https://github.com/nostr-protocol/nips/blob/master/14.md): subject tag
- [NIP-19](https://github.com/nostr-protocol/nips/blob/master/19.md): npub, nevent encodings
- [NIP-21](https://github.com/nostr-protocol/nips/blob/master/21.md): `nostr:` URIs
- [NIP-22](https://github.com/nostr-protocol/nips/blob/master/22.md): comments (kind 1111)
- [NIP-24](https://github.com/nostr-protocol/nips/blob/master/24.md): extra profile fields
- [NIP-25](https://github.com/nostr-protocol/nips/blob/master/25.md): reactions
- [NIP-51](https://github.com/nostr-protocol/nips/blob/master/51.md): lists, including follow sets
- [NIP-73](https://github.com/nostr-protocol/nips/blob/master/73.md): external content ids, including hashtags
- [Open topical communities draft](https://github.com/damus-io/dips/pull/4) (Damus DIP, pull request 4)
