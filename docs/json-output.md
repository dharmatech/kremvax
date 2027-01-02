# JSON output for the command-line tool

Date: 2026-12-18. Status: built, with the decisions in section 8 taken
as recommended. Sections 2 to 5 are the reference for what `--json`
prints, kept up to date as fields are added.

Without it, `kremvax` prints sentences for people: "comp.lang.lisp: 2
threads you muted, and nothing else." A program that reads those
sentences breaks whenever one is reworded. The `--json` flag makes
every command print one JSON object instead.

The first program to use it will be an Emacs client in a repository of
its own: a thin layer over the `kremvax` command, written as a
demonstration and an invitation to the Emacs community rather than a
second client to keep in step with the GUI. Scripts and AI agents get
the same interface.

What this repository promises the Emacs client, and any other front
end, is this JSON output. The Emacs code itself lives elsewhere.

## Summary

- **`--json` anywhere on the command line** makes the command print one
  JSON object on standard output and nothing else. The text output
  doesn't change.
- **Errors are JSON too,** with a `kind` that programs can act on (such
  as `several_people`, with the candidates) and a `message` for people.
  The exit codes stay as they are: 0, 1 for an error, 2 for a usage
  mistake.
- **Facts, not presentation.** The JSON lists everything, with flags:
  muted threads, posts the reading mode hides, threads behind the
  strangers line. The front end chooses what to draw. The decisions
  stay in Rust: who is trusted and through whom, who is known in a
  thread, and how hidden posts group into runs.
- **Ids in full,** as 64 hex digits; **people** as an object with the
  hex key, the `npub`, the name and the trust marks; **times** as Unix
  seconds.
- **It grows by additions,** as the post format does: fields are added,
  never renamed or given a new meaning, and readers ignore fields they
  don't know. There is no format version number. A new `kremvax
  version` lists features, so a front end can check for one.
- **Two small additions for front ends:** `--draft` on `post` and
  `reply` prints the draft an editor would start from, and each post in
  `show` names its parent.
- **Startup is cheap enough to run a process per action.** Offline
  commands take under 10 ms in a release build (2026-12-18, empty
  home), and reading a group under the thousand-key flood took 0.02 s
  (Phase 3 design, section 8.3). No server mode is needed.

## 1. What a front end needs

The Emacs client would map onto the commands like this. Every row is a
command that already exists, apart from the `--draft` and `version`
additions.

| Screen or action | Command |
|---|---|
| Startup check | `kremvax version --json`, then `whoami` |
| Groups you follow, with unread counts | `groups` |
| Browse the hierarchy | `browse [PREFIX] [--scan]` |
| Thread list | `threads GROUP`, or `threads GROUP --older` to fetch older ones first |
| Replies to you, in any group | `replies` |
| Posts in one list: the latest, one person's, or a group's | `posts [PREFIX] [--by PERSON \| --others] [--new] [--count N] [--days N]` |
| Who has posted, by their first post | `people [PREFIX]` |
| All posts in a file or a folder, for other programs | `export [PREFIX] --file PATH`, or `export --folder DIR` |
| The Nostr event a post is | `raw POST` |
| Your posts that people like, in any group | `likes`, or `likes --peek` for the number of new ones |
| A thread (marks it read) | `show POST`, or `show POST --peek`, then `mark-read POST...` for each post as it is read |
| Completing a name after `@` | `mentionable` |
| New thread, reply | `post --draft`, `reply POST --draft`, then `post --file -` or `reply POST --file -` |
| Sync, in the background | `sync` |
| On the post under the cursor | `mute`, `trust`, `distrust` and their undos, `delete --yes` |
| Settings | `reading-mode`, `trust-depth`, `trusted`, `muted`, `relays`, `relay`, `profile`, `subscribe`, `unsubscribe` |
| Outbox | `outbox` |

With `--json`, what you write waits in the outbox until the next `sync`, so
that a front end never waits for a relay. Without it, the command sends at
once. So sync after each post: others find a post quickly only if it reaches
the relays within about 10 minutes.

Mute, trust and distrust take a post id, which names its author, so a
front end never needs to type a person's name. `show` marks the thread
read; a front end that shows one post at a time, as the GUI's tree does,
uses `--peek` and `mark-read`.

## 2. Conventions

**The flag.** `--json` may come anywhere on the line, like `--help`:
`kremvax --json threads comp.lang.lisp` and `kremvax threads
comp.lang.lisp --json` are the same.

**Output.** One JSON object on standard output, ended by a newline.
Nothing else goes to standard output. Anything printed for people
alone, such as hints, is left out, not moved to standard error.

**Commands that would wait for a person** refuse with `--json` unless
told what to do instead: `post` and `reply` need `--file` or
`--draft`, and `delete` needs `--yes`. `init --import` already reads
the key from standard input and works as it does.
`export` needs `--file` or `--folder`, since its events would go to standard
output otherwise.

**Ids.** Posts by their full id, 64 hex digits. Any form `show` accepts
(a short id, `note1`, `nevent1`) is still accepted as input.

**People.** Every author, voucher and list entry is the same object:

```json
{
  "pubkey": "3bf0c63f…",
  "npub": "npub1…",
  "name": "rms",
  "trusted": true,
  "via": [{ "pubkey": "…", "npub": "npub1…", "name": "knuth" }],
  "distrusted": false,
  "shares_trusted_name": false
}
```

`name` is the profile name, or a short `npub` when there is none.
Anyone can copy a name, so `pubkey` is the only identity. `via` is
empty for people trusted directly and for people not trusted; it lists
the path nearest the user first, as "trusted via" does in the GUI.
`shares_trusted_name` is the namesake warning (Phase 3 design,
section 8.5).

**Times** are Unix seconds as integers. Emacs's `format-time-string`
and every scripting language read them directly.

**Text** is as written. Bodies are the author's text, Markdown and all;
rendering is the front end's job. A deleted post has `"body": null`.
Names, subjects and bodies come from other people and may hold control
characters, terminal escapes or bidirectional overrides. JSON escapes
them, so the output is safe to parse, but a front end that shows the
text should strip them, as the text output does.

**Muted and hidden.** The two words mean one thing each, everywhere:
*muted* is the user's mutes (Phase 3 design, section 8.3, step 1), and
*hidden* is what the reading mode hides (step 4). The library's own
field names differ in places (`ThreadSummary::hidden` counts muted
replies); the JSON follows this rule, not the Rust names.

## 3. Commands

### `help`, `whoami`, `version`

`help` prints `{ "usage": "…" }`, the same text as without `--json`.

```json
{
  "pubkey": "…",
  "npub": "npub1…",
  "secret_key_file": "/home/alice/.local/share/kremvax/secret.key",
  "config_file": "/home/alice/.config/kremvax/config.toml"
}
```

`whoami` says where your secret key and config are, as absolute paths,
so that a front end can tell you; `init` and `init --import` give the
same two fields. Without `--json`, `whoami` prints the same block `init`
does: public key, secret key, config and relays.

```json
{ "version": "0.1.0-alpha.29", "features": ["json", "paths", "replies", "mentions", "likes", "likes_of_you", "older_quotes", "read_marks", "excerpts", "mentionable", "new_posts", "traffic", "older_threads", "whole_sync", "posts", "people", "export", "raw"] }
```

`version` is new; `--version` prints the same in text. Later additions
to the JSON that a front end may need to check for get a feature name
of their own:

| Feature | Since | What it means |
|---|---|---|
| `json` | 0.1.0-alpha.8 | `--json` itself |
| `paths` | 0.1.0-alpha.9 | `whoami`, `init` and `init --import` give `secret_key_file` and `config_file` |
| `replies` | 0.1.0-alpha.10 | the `replies` command, and `replies` in `sync` |
| `mentions` | 0.1.0-alpha.11 | `mentions` in each post of `show`; `mentioned` and `unmatched` from `post` and `reply`; `in_your_thread` and `mentions_you` in `replies`; `mentions` in `sync` |
| `likes` | 0.1.0-alpha.13 | the `like` and `unlike` commands, and `likes` in each post of `show` |
| `likes_of_you` | 0.1.0-alpha.14 | the `likes` command, and `likes` in `sync` |
| `older_quotes` | 0.1.0-alpha.21 | `older_quotes` in each post of `show` |
| `read_marks` | 0.1.0-alpha.21 | `show --peek`, and the `mark-read` command |
| `excerpts` | 0.1.0-alpha.21 | `excerpt` and `new_subject` in each post of `show` |
| `mentionable` | 0.1.0-alpha.21 | the `mentionable` command |
| `new_posts` | 0.1.0-alpha.21 | `new_posts` in `sync` |
| `traffic` | 0.1.0-alpha.27 | the `traffic` command, and `--traffic` on `sync` and `browse --scan` |
| `older_threads` | 0.1.0-alpha.27 | `may_have_older` and `older` in `threads`, and `threads --older` |
| `whole_sync` | 0.1.0-alpha.28 | `sync --whole`, and `asked_in_full` and `only_in_full` for each relay in `sync` |
| `posts` | 0.1.0-alpha.29 | the `posts` command |
| `people` | not released yet | the `people` command |
| `export` | not released yet | the `export` command |
| `raw` | not released yet | the `raw` command, and the error kind `deleted` |

### `groups`

```json
{
  "mode": "collapse",
  "groups": [
    {
      "group": "comp.lang.lisp",
      "threads": 12,
      "posts": 87,
      "unread": 5,
      "hidden_threads": 2,
      "hidden_posts": 9
    }
  ]
}
```

`threads`, `posts` and `unread` leave out muted posts and the posts the
reading mode hides, as the text does. `hidden_threads` are the threads
behind the strangers line.

### `browse`

```json
{
  "recent_days": 30,
  "mode": "everyone",
  "subscribed": ["comp.lang.lisp"],
  "groups": [ NODE, … ],
  "other_clients": [],
  "scan": null
}
```

A node is one name in the tree:

```json
{
  "group": "comp.lang",
  "own": null,
  "total": {
    "threads": 30, "recent_threads": 4,
    "posts": 210, "recent_posts": 19,
    "people": 14, "last_post_at": 1766000000
  },
  "groups": 3,
  "hidden_posts": 0,
  "children": [ NODE, … ]
}
```

`own` is the group's own activity, in the same shape as `total`, or
null when the name is only a branch, as a top-level name such as `comp`
always is. `groups` counts the groups in the branch. `subscribed` lists
every group you follow, one-word groups too, which are in no tree.
`other_clients` is always empty: it held the groups of other Nostr
clients, which Browse no longer lists ([why](design/dotted-groups.md)),
and stays so that nothing that reads it breaks (section 5). With
`--scan`, `scan` is the scan report: `everything`, `prefixes`, and
`relays` as in `sync`. `--traffic` adds what [`traffic`](#traffic) says.

### `threads GROUP`

```json
{
  "group": "comp.lang.lisp",
  "subscribed": true,
  "mode": "collapse",
  "threads": [
    {
      "id": "…",
      "author": PERSON,
      "subject": "Macros in Elisp",
      "created_at": 1765900000,
      "last_post_at": 1766000000,
      "replies": 4,
      "unread": 2,
      "muted_replies": 1,
      "hidden_replies": 3,
      "muted": null,
      "hidden": false
    }
  ],
  "may_have_older": true,
  "older": null
}
```

Every thread is listed, in the order the text lists them. `muted` is
`null`, `"thread"` or `"author"`, as `--all` marks them in the text.
`hidden` threads are the ones the text puts behind the strangers line,
started by someone the user doesn't know with nothing else to show;
they come last. `--all` makes no difference to the JSON. `subscribed`
is false for a group the user is only looking into.

A group starts with all threads of the last 30 days, and at least the
newest 100 of each relay. `may_have_older` says that a relay may have older
ones, and `--older` fetches the next 100 before it lists them all. `older` is
then `{ "threads": 20, "relays": [ … ] }`: how many arrived, and what each
relay did, as in `sync`. When `may_have_older` is still true and `threads` is
0, look at the relays' `problems`. If no relay could be reached, that is an error, as for `sync`.

### `replies`

```json
{
  "mode": "everyone",
  "replies": [
    {
      "id": "…",
      "thread": "…",
      "parent": "…",
      "group": "test.kremvax",
      "subject": "This is a test",
      "author": PERSON,
      "created_at": 1766300000,
      "to_your_post": true,
      "in_your_thread": false,
      "mentions_you": false,
      "unread": true
    }
  ],
  "muted_replies": 0,
  "hidden_replies": 2
}
```

The replies to you stored locally, newest first, in every group,
whether you subscribe to it or not: posts by others that answer one of
your posts (`to_your_post`), are in a thread you started
(`in_your_thread`), or mention you outside quotes (`mentions_you`). A
post can be more than one. Before `mentions_you` came, a reply that
wasn't `to_your_post` was always in a thread you started; now check
`in_your_thread`. A mention can be the first post of a thread, whose
`thread` and `parent` are then its own `id`. `thread`
is the thread's first post and `parent` the post the reply answers;
`show` takes the reply's own `id` and shows its whole thread. Anyone
can tag you, so mutes and the reading mode apply as they do in the
thread: the replies they leave out are only counted, in
`muted_replies` and `hidden_replies`. A reply its author deleted is
left out. `unread` comes from the same read marks as `show`: reading
the thread marks the reply read. Unlike `show`, `replies` marks
nothing read.

### `posts [PREFIX]`

```json
{
  "mode": "everyone",
  "posts": [
    {
      "id": "…",
      "thread": "…",
      "parent": "…",
      "group": "test.kremvax",
      "subject": "This is a test",
      "author": PERSON,
      "created_at": 1766300000,
      "to_your_post": true,
      "in_your_thread": false,
      "mentions_you": false,
      "unread": true,
      "muted": false,
      "excerpt": "Hey nooga! Welcome.",
      "body": null,
      "mentions": []
    }
  ],
  "total": 142,
  "unread": 7,
  "muted_posts": 0,
  "hidden_posts": 2,
  "deleted_posts": 1
}
```

Posts stored locally, newest first, from however many threads they are in.
It asks no relay anything, and marks nothing read. Without arguments, these
are the latest 20 in the groups you follow, your own included. The arguments
mean what they do in the text, and can be combined:

| Argument | What it lists |
|---|---|
| `PREFIX` | posts in that group and the groups under it, followed or not |
| `--by PERSON` | one person's posts, without `PREFIX` in every group, followed or not: an `npub`, a post's id, a name, or `me`. A name several people use is the error `several_people` |
| `--others` | everyone's posts but your own. It doesn't go with `--by` |
| `--new` | posts you haven't read |
| `--count N` | the latest N instead of 20 |
| `--days N` | posts of the last N days: all of them, unless `--count` says how many |
| `--all` | also posts by people you muted and in threads you muted |
| `--full` | the same posts, with `body` and `mentions` |

A row starts with the fields of a row of `replies`, which mean the same, so
one piece of code can draw both lists. In your own posts, `to_your_post`,
`in_your_thread`, `mentions_you` and `unread` are always false. The first post
of a thread has its own `id` as `thread` and `parent`. The rest is only here:

- `excerpt` is the start of the text on one line, made as in `show`.
- `muted` says that you muted the author or the thread. It is never true
  without `--all`. Such a post can be `unread` here, though it counts as
  unread nowhere else.
- `body` is the text as written, and `mentions` the people it mentions, as
  in `show`. Without `--full`, they are `null` and empty.

`total` is how many posts there are to list, of which `posts` has the
latest. `unread` is how many of `total` you haven't read, in `posts` or not;
muted ones, which `--all` lists, don't count. `muted_posts`, `hidden_posts` and `deleted_posts` count those left
out: muted, hidden by the reading mode, and deleted by their authors. Each
is counted once, and only if it is among those you asked for; `--count`
makes no difference. With `--by`, the reading mode hides nothing, since you
asked for that person. Posts whose thread isn't stored here are neither
listed nor counted, as `show` can't show them either.

### `people [PREFIX] [--all]`

```json
{
  "mode": "everyone",
  "people": [
    {
      "person": PERSON,
      "posts": 39,
      "first_post_at": 1766100000,
      "last_post_at": 1767300000,
      "groups": ["comp.editors.emacs", "test.kremvax"],
      "muted": false
    }
  ],
  "muted_people": 0,
  "hidden_people": 2,
  "deleted_people": 1
}
```

Everyone who has posted in the groups stored locally, followed or not, by
their first post. It asks no relay anything, so it says who is known here,
not who there is. With `PREFIX`, it covers only that group and the groups
under it.

`posts` is how many posts of theirs there are: as many as `posts --by` finds
with the same `PREFIX` and `--all`. `first_post_at` and `last_post_at` are
the times of the first and the last of them, which their author's program
wrote, and `groups` the groups they are in, by name.

`muted_people`, `hidden_people` and `deleted_people` count those left out,
each once:

- muted: you muted them, or every thread they wrote in. `--all` lists them
  too, with `muted` true, which it never is otherwise.
- hidden: the reading mode hides all they wrote. When it shows any post of
  theirs, they are listed, and all their posts count.
- deleted: they deleted all they wrote.

### `export [PREFIX] [--file PATH | --folder DIR] [--all]`

```json
{
  "file": null,
  "folder": "/home/alice/kremvax-posts",
  "mode": "everyone",
  "posts": 123,
  "people": 7,
  "groups": ["comp.editors.emacs", "test.kremvax"],
  "likes": 80,
  "profiles": 8,
  "trust_lists": 5,
  "deletion_requests": 3,
  "events": 219,
  "bytes": 221874,
  "files": 14,
  "files_written": 2,
  "files_removed": 0,
  "muted_posts": 0,
  "hidden_posts": 4,
  "deleted_posts": 2,
  "unsent_posts": 1,
  "protected_posts": 0,
  "expired_posts": 0,
  "posts_without_thread": 0
}
```

What was written, and where: `file` and `folder` are absolute paths, one of
them `null`. The posts themselves are in the files, a signed event to a line
([the layout](design/post-archive.md)). With `--json`, one of the two options
has to be there, since without them the events go to standard output. `PREFIX`
doesn't go with `--folder`. It asks no relay anything, and marks nothing read.

`events` is how many lines there are: the posts, and the four kinds of event
after them. `files` is how many files the folder has now. `files_written` of
them were new or had changed, and `files_removed` had nothing left in them;
when both are 0, the folder was up to date. For a file, they are 1, 1 and 0.

The rest counts the posts left out, each once:

- muted, and hidden by the reading mode: `--all` adds both.
- deleted by their authors, not accepted by any relay yet, for their author
  alone to send (NIP-70), or expired (NIP-40): nothing adds these.
- without a thread: answers whose first post isn't stored here.

Two errors are its own: `nothing_to_export` and `not_an_archive`. Nothing was
written then.

### `likes [--peek]`

```json
{
  "mode": "everyone",
  "posts": [
    {
      "id": "…",
      "thread": "…",
      "group": "test.kremvax",
      "subject": "Who remembers their first terminal?",
      "excerpt": "A VT220, amber, borrowed from work and never quite returned.",
      "created_at": 1766300000,
      "liked_at": 1766400000,
      "new": 1,
      "new_people": [PERSON],
      "likes": LIKES
    }
  ],
  "muted_likes": 0,
  "hidden_likes": 950
}
```

Your posts that people like, the one with the latest like first, in
every group, whether you subscribe to it or not. A post is listed when at
least one like counts, by the rule for `likes` in `show`, and `LIKES` is
what `show` gives for it. Posts in threads you muted are left out.
`hidden_likes` and `muted_likes` are all the likes that don't count, of
listed posts and others.

`id` is your post, and `thread` the first post of its thread, which is
`id` itself when you started it. `excerpt` is the start of the body on
one line, made as in `show` but shorter (120 characters), to tell a reply
from your others.
`liked_at` is when the latest like that counts was made.

`new` is how many people's likes you haven't seen, and `new_people` the
first of them, at most ten, ordered as in `likes`. A like is new if it was
made after you first ran a version with this command. `likes` counts as
seeing them all, those left out included: the `new` it prints is as it
was before. With `--peek` they stay new, so a front end can show a number
without clearing it.

### `show POST [--peek]`

```json
{
  "id": "…",
  "group": "comp.lang.lisp",
  "subject": "Macros in Elisp",
  "mode": "collapse",
  "muted": null,
  "posts": [
    {
      "id": "…",
      "parent": null,
      "author": PERSON,
      "created_at": 1765900000,
      "depth": 0,
      "subject": null,
      "new_subject": null,
      "body": "…",
      "excerpt": "…",
      "older_quotes": [{ "start": 34, "end": 309 }],
      "missing_parent": false,
      "unread": true,
      "mine": false,
      "pending": false,
      "muted": false,
      "hidden": false,
      "mentions": [
        { "start": 4, "end": 73, "person": PERSON }
      ],
      "likes": LIKES
    }
  ],
  "lines": [
    { "post": 0, "depth": 0 },
    { "hidden": [3, 4, 5], "depth": 1 }
  ]
}
```

`posts` is depth first, in display order, with every post, muted and
hidden ones included. `subject` is set only where a reply changes the
thread's subject. `unread` is as it was before this command, which then
marks the thread read as the text does: a front end can show which
posts are new. As in the text, the posts the reading mode hides and the
posts of muted people aren't marked read; they are never counted as
unread either. With `--peek`, nothing is marked read: to draw a thread
again, or to show one post at a time and mark each with `mark-read`.

`lines` is how the reading mode lays the thread out, as indexes into
`posts`: in collapse mode a run of hidden posts is one line, and in
trusted mode hidden posts are left out apart from those with a reply to
show. This is `ThreadView::lines`, which the GUI draws from. A front
end that draws from `lines` needs none of the reading-mode rules.

`parent` is the post a reply hangs under: its parent, or the first post
when the parent isn't stored (`missing_parent`). It is null for the
first post, and lets a front end go to a post's parent.

`excerpt` and `new_subject` are for a post's line in a tree of the
thread. `excerpt` is the start of what the author wrote, on one line of at
most 240 characters, with `…` after it when there is more: without what
they quote or the `NAME wrote:` before it, without the marks of
`*emphasis*` and code, with `•` or its number before each item of a list,
with each mention as `@name` and each link to a post as `↗ a post`. A post
that only quotes gives the start of its quote, after a `>`. It is null when
the post is deleted. `new_subject` is set only where the subject isn't that of the
post it answers, and leaves out the old one in `(was: …)`. `subject` is
the whole of it, on every reply whose subject isn't the thread's.

`older_quotes` are the quotes in the body to fold, in order: a quote
inside a quote, with everything in it, when it takes more than three lines
([thread-tree.md](thread-tree.md), section 4). Replace `body` from `start`
to `end` with something that opens the quote. It starts at the end of the
line that says whose words they are, if there is one, so what replaces it
goes on that line:

```text
> Alan Kay wrote: [Show older quotes]
>
> Mine printed on paper.
```

Otherwise it starts where the quote does, after the `> ` of the quote
around it. The places count characters, as those of `mentions` do, and a
mention can be inside one. Empty when the post is deleted.

`mentions` are the people the body mentions (spec section 4.4), in
order: where each `nostr:npub1…` or `nostr:nprofile1…` link is in
`body`, and the person it names, marked as authors are. `start` and
`end` count characters (Unicode code points, as Emacs and Python count
them), `end` not included. A link in code isn't a mention. The text
output shows each one as `@name` with the person's marks; a front end
can do the same by replacing `body` from `start` to `end`. Empty when
the post is deleted.

`likes` is who likes the post, `LIKES` above and below:

```json
{ "count": 12, "mine": true, "people": [PERSON], "hidden": 950, "muted": 1 }
```

`count` is how many people's likes count (spec section 5.7), and `mine`
whether yours is one of them. `people` are the first of them, at most
ten: you, then the people you trust, the nearest first, then the rest,
the earliest like first. Someone without a stored profile has a short
npub for a name, as elsewhere; the text output only counts those.
`hidden` and `muted` are likes left out of `count`: from people the
reading mode hides, and from people you muted. A deleted post has none.

### `raw POST`

```json
{"id":"3fa9c1d2…","pubkey":"3bf0c63f…","created_at":1797000000,"kind":1111,"tags":[["I","#comp.lang.lisp"],…],"content":"Why not?","sig":"…"}
```

The signed Nostr event that the post is, rather than Kremvax's view of it:
the fields are [Nostr's](https://github.com/nostr-protocol/nips/blob/master/01.md),
and [the protocol](spec.md) says what the tags mean. It prints the same
without `--json`. Control characters, and those that reorder text, are
written as escapes such as `\u202e`; the values are the same. It marks nothing
read, and asks no relay. A post its author deleted is the error `deleted`.

### `mark-read POST...`

```json
{ "posts": ["…", "…"], "changed": true }
```

Marks the posts you name read, and no others: also those of people you
muted or that the reading mode hides, which `show` leaves alone, so a front
end that has shown one can say so. `changed` is false if all of them were
read already. If one of them isn't a post, none is marked.

### `mentionable`

```json
{
  "people": [
    { "person": PERSON, "names": ["Alan Kay", "alankay"], "write": "@alankay" }
  ]
}
```

The people you can mention by name in a post, for completing a name after
`@`: everyone you trust, directly or through others, whose profile gives a
name, the nearest first. `names` are their display name and their name.
The GUI lists someone when the letters typed start one of them, or a word
in one, whatever the case.

`write` is what to put in the draft: `@name` where that means this person
and nobody else, or else their `nostr:npub1…` link, when the name is two
words, or someone as near or nearer has it too. A front end that shows
links by name can always write the link, `nostr:` and the person's `npub`.
`@name` is looked up when the post is made, so check `mentioned` in what
`post` and `reply` print.

### Writing: `post`, `reply`, `like`, `delete`, `outbox`

`post [GROUP] --draft` and `reply POST --draft` print the draft the
editor would have started with, and post nothing. A new thread's has
`Group:` and an empty `Subject:`; a reply's has the thread's subject
and quotes the post it answers:

```json
{ "draft": "Subject: Macros in Elisp\n\nrms wrote:\n> Use macros sparingly.\n\n" }
```

The front end edits it in a buffer and sends it back with `--file -`.

Without `--json`, `--draft` prints the draft as plain text.

`post --file PATH` and `reply POST --file PATH` print the queued post:

```json
{
  "id": "…",
  "thread": "…",
  "parent": null,
  "group": "comp.lang.lisp",
  "subject": "Macros in Elisp",
  "created_at": 1766000000,
  "mentioned": [PERSON],
  "unmatched": ["nobody"]
}
```

`thread` is the thread's first post, which is `id` itself for a new
thread; `show` takes either. A reply's `subject` is its own, or else
its thread's.

`mentioned` are the people the post mentions outside quotes, in order,
each tagged so they can find it: `@name`s that named someone you trust,
keys you pasted, and `nostr:` links you wrote. `unmatched` are the
`@words`, without the `@`, that named nobody you trust and stayed text.
An `@name` that two people you trust go by, equally near, posts nothing:
it is a `draft` error whose message names both keys (spec section 4.4).

`like POST` and `unlike POST` print the post, whether anything changed,
and its likes after the change, so a front end can redraw them without
`show`, which would mark the thread read:

```json
{ "id": "…", "changed": true, "likes": LIKES }
```

Liking your own post, or a deleted one, is an error of the kind `error`.

`delete POST --yes` prints `{ "id": "…", "request": "…" }`, the post
and the deletion request. `outbox` lists everything waiting to be sent,
posts and also likes, profiles, trust lists and deletion requests:

```json
{
  "items": [
    {
      "id": "…",
      "kind": 1111,
      "description": "thread in comp.lang.lisp: \"Macros in Elisp\"",
      "queued_at": 1766000000,
      "attempts": 0,
      "last_error": null
    }
  ],
  "missed": [
    { "relay": "wss://relay.ditto.pub", "items": 2, "last_error": null }
  ]
}
```

`kind` is the Nostr kind (1111 for a post); `description` is for
people. `missed` are your relays that lack something another relay has
accepted, so it isn't in `items`; each sync offers it to them again, for
a week. `last_error` is why the relay didn't take one when last asked,
or null if it couldn't be reached.

### `sync`

```json
{
  "sent": ["…"],
  "unsent": [{ "id": "…", "error": "…" }],
  "groups": ["comp.lang.lisp"],
  "replies": ["…"],
  "mentions": ["…"],
  "new_posts": 5,
  "likes": ["…"],
  "relays": [
    {
      "url": "wss://relay.primal.net",
      "connected": true,
      "accepted": 1,
      "received": 40,
      "new": 12,
      "duplicates": 28,
      "invalid": 0,
      "problems": [],
      "capped": false,
      "asked_in_full": 0,
      "only_in_full": 0
    }
  ]
}
```

This is the library's `SyncReport` as it is. It is printed when the
sync ends; there are no progress lines, and `--verbose`, which prints some,
is a usage error here. `groups` are the groups the
sync asked about, the subscribed ones. Replies to you and likes of your
posts are fetched whatever you subscribe to, so when `groups` is empty,
they are all that was fetched. `replies` names the new ones, newest first, as the
`replies` command lists them, and `mentions` the new posts there that
only mention you: neither answers one of your posts nor is in a thread
you started. `new_posts` is how many new posts there are to read: those
`groups` counts as unread, and those in `replies` and `mentions`, which may
be in other groups. A relay's `new` counts everything it brought, likes,
profiles and deletion requests too. `asked_in_full` is how many of the
groups the relay was asked about in full, which happens once a day, and with
`sync --whole`. `only_in_full` is how many of its new items only came that
way: what the [short checks](using/command-line.md#short-checks-and-whole-syncs)
since the last time had missed. `likes` names your posts with likes that this sync brought
and that are new, as the `likes` command says.

### `traffic`

`sync --traffic` and `browse --scan --traffic` say how long the sync or
the scan took, `took_ms` in all and `connecting_ms` of that to connect,
and add a `traffic` to each relay:

```json
{
  "connections": 1,
  "questions": 34,
  "unanswered": 0,
  "items": 21,
  "new": 0,
  "bytes_up": 168635,
  "bytes_down": 23575,
  "waited_ms": 812,
  "asked": [
    {
      "kind": "threads",
      "questions": 7, "unanswered": 0, "items": 7, "new": 0,
      "bytes_up": 1077, "bytes_down": 7763, "waited_ms": 201
    }
  ],
  "sent": { "items": 0, "refused": 0, "bytes_up": 0, "bytes_down": 0, "waited_ms": 0 }
}
```

`items` are what the relay sent back, and `new` those stored for the first
time. `unanswered` questions were refused, cut off, or not answered in
time.
`asked` has an entry for each kind of question asked: `short_check`, `threads`,
`replies`, `likes`, `deletions`, `replies_to_you`, `profiles`,
`trust_lists`, `posts_by_id`, and in a scan `under_name` and
`every_group`. `other` is for any other, and more kinds may come. `sent`
are the user's own posts, likes and so on. The bytes and the time of a
relay are those of `asked` and `sent` together. They are the bytes of the
messages, without what the connection adds.

`traffic` gives the statistics kept on this computer, for the last 24
hours, or with `--daily` the last 30 days:

```json
{
  "kept_since": 1767120000,
  "step": "hour",
  "since": 1767038400,
  "relays": [
    {
      "relay": "wss://relay.primal.net",
      "total": { "start": 1767120000, "syncs": 21, "scans": 1, "downloads": 0, … },
      "periods": [{ "start": 1767120000, "syncs": 12, "scans": 1, "downloads": 0, … }]
    }
  ]
}
```

`total` and each hour or day in `periods` also have every field of a
`traffic` above. Hours and days are in UTC, and those without any traffic
are left out. `syncs` counts those that could not reach the relay too:
`connections` doesn't. `downloads` are what the user asked for: a post a
link leads to, or older threads. `kept_since` is null while nothing more is kept.

`traffic on`, `traffic off` and `traffic clear` print
`{ "kept_since": 1767120000, "changed": true }`.

### Changes: subscribing, relays, muting, trust

Each prints what it acted on and whether anything changed, as the text
says "already" when nothing did:

| Command | Prints |
|---|---|
| `subscribe`, `unsubscribe` | `{ "group": "…", "changed": true }` |
| `relay add`, `relay remove` | `{ "relay": "wss://…", "changed": true }` |
| `mute author`, `unmute author` | `{ "author": PERSON, "changed": true }` |
| `mute thread`, `unmute thread` | `{ "thread": { "id", "group", "subject" }, "changed": true }` |
| `trust`, `untrust`, `distrust`, `undistrust` | `{ "person": PERSON, "changed": true, "namesakes": [] }`, with the marks as they are after the change |
| `reading-mode [MODE]` | `{ "mode": "collapse", "changed": false }` |
| `trust-depth [N]` | `{ "depth": 2, "max": 3, "changed": false }` |
| `profile`, `profile set …` | `{ "pubkey", "npub", "name", "display_name", "about", "picture" }`, each null when unset |
| `init`, `init --import` | `{ "pubkey", "npub", "secret_key_file", "config_file", "relays": [ … ] }` |

After `trust`, `namesakes` lists the other people trusted under the
same name, one of whom may be a copy (Phase 3 design, section 8.5); it
is empty after the other three.

### Lists: `relays`, `muted`, `trusted`

```json
{ "relays": ["wss://relay.primal.net", "wss://relay.ditto.pub"] }
```

```json
{
  "authors": [{ "author": PERSON, "muted_at": 1765900000 }],
  "threads": [{ "id": "…", "group": "…", "subject": "…", "muted_at": 1765900000 }]
}
```

```json
{
  "depth": 2,
  "trusted": [{ "person": PERSON, "trusted_at": 1765900000 }],
  "distrusted": [{ "person": PERSON, "distrusted_at": 1765900000 }],
  "through_others": [PERSON]
}
```

A muted thread's `group` and `subject` are null when its first post
isn't stored. `trusted` always includes `through_others`; `--all` only
changes the text.

## 4. Errors

```json
{
  "error": {
    "kind": "several_people",
    "message": "2 people are called bob: …",
    "name": "bob",
    "npubs": ["npub1…", "npub1…"]
  }
}
```

The message is for people and may be reworded; the kind is not. Some
kinds carry fields of their own:

| Kind | When | Extra fields |
|---|---|---|
| `usage` | A mistake on the command line (exit code 2) | |
| `not_initialized` | No identity yet: a front end can offer `init` | |
| `already_initialized` | `init` found one | |
| `not_found` | No such post in the local store | `id` |
| `ambiguous_id` | A short id matches several posts | `id`, `matches` |
| `not_a_post` | The id is an event, but not a Kremvax thread or reply | `id` |
| `deleted` | `raw` or `like` of a post its author deleted | `id` |
| `thread_missing` | A reply whose thread isn't stored yet: sync | `id` |
| `not_your_post` | `delete` of someone else's post | |
| `not_a_person` | Not a key, a post, or a known name | `input` |
| `several_people` | A name more than one person uses | `name`, `npubs` |
| `no_relays` | `sync` with no relays | |
| `unreached` | `sync`, `browse --scan` or `threads --older` reached no relay | `relays`, as in `sync` |
| `draft` | A draft that can't be posted, or `post` with a top-level name such as `emacs`, where new threads don't go | |
| `sync_first` | A change to the profile or trust list before they were fetched (after an import) | |
| `relay` | Talking to relays failed | |
| `nothing_to_export` | `export` found no posts to write, and wrote nothing | |
| `not_an_archive` | `export` was to write over a file, or into a folder, that no export made | |
| `error` | Anything else | |

More kinds will come; a front end treats a kind it doesn't know as
`error` and shows the message.

## 5. Keeping it stable

The JSON grows the way the post format does (decided 2026-12-14: no
version number, additions that readers ignore, and a new name for
anything that changes meaning):

- Fields and kinds are added, never removed, renamed, or given a new
  meaning while Kremvax is in alpha, unless this document says so and
  the release notes repeat it.
- A reader ignores fields it doesn't know.
- When a meaning has to change, the new meaning gets a new name.
- There is no version number in the output. Something a front end may
  need to check for gets a name in `version`'s `features`.

This document becomes the reference once the flag is built: each
command's shape, kept up to date as fields are added.

## 6. How it is built

- **kremvax-cli, `src/json.rs`:** structs of its own, with `Serialize`,
  made from the library's views, and the error kinds with their fields.
  The library's types don't derive `Serialize`, so renaming a field in
  Rust can't change the output by accident, and the box-drawing
  prefixes stay out of it. `serde_json` is in the workspace
  dependencies.
- **kremvax-cli, `main.rs`:** `--json` is taken before anything else.
  Each command gathers its data once and prints it as text or JSON; the
  text is unchanged. Errors are matched against the library's `Error`
  for their kind.
- **kremvax-client:** `PostView` has `parent`. `post` and `reply` have
  `--draft`, from `thread_draft` and `reply_draft`.
- **Tests:** in `src/json.rs`, each shape made from a made-up view and
  checked field by field; in `tests/json.rs`, two people run the
  `kremvax` program in temporary homes against rust-nostr's in-process
  relay: post from standard input, sync, read the thread list, reply
  from a draft, open the thread, trust, mute, delete, and the errors,
  each a single line of JSON with nothing on standard error.
- **README:** a paragraph under the command-line tool, pointing here.

To try it: `kremvax --json threads test.kremvax | jq`, and in Emacs,
`(json-parse-string (shell-command-to-string "kremvax --json groups"))`
in `*scratch*`.

## 7. Not now

- **S-expressions** (`--sexp`). Emacs parses JSON in C, fast
  (`json-parse-string`, since Emacs 27), and JSON serves scripts and
  agents as well. One format is less to keep stable.
- **Progress during `sync`**, as one JSON line per relay. A front end
  can show "syncing…" until it ends; a sync takes seconds.
- **A server mode** (`kremvax serve`, requests on standard input). Only
  if a process per action turns out too slow, which the timings above
  say it won't.
- **More read marks** than the GUI has (mark unread, catch up on a
  group). A front end that wants them can ask for matching commands
  later. (`mark-read` came in 0.1.0-alpha.21; see
  [design/json-for-emacs.md](design/json-for-emacs.md).)

## 8. Decisions

Decided 2026-12-18: all six as recommended.

1. **Format:** JSON (recommended), s-expressions, or both.
   **Decided:** JSON.
2. **Errors:** as JSON on standard output (recommended), or as text on
   standard error with only the exit code to go by.
   **Decided:** JSON on standard output, with the exit codes kept.
3. **Everything with flags** (recommended), or the JSON filtered the
   way the text is, with `--all` to see more.
   **Decided:** everything with flags.
4. **`--draft` on `post` and `reply`** (recommended), or leave the
   draft to the front end, which would then need to quote the parent
   and work out the subject itself.
   **Decided:** `--draft`.
5. **`version` with a feature list** (recommended), or none, with the
   Emacs client's README naming the Kremvax release it needs.
   **Decided:** `version`, listing `json`.
6. **Scope:** every command in one step (recommended: the mechanism is
   the same for all of them), or the reading commands first.
   **Decided:** every command at once.
