# The command-line tool

`kremvax` reads and writes the same discussions as the graphical client,
from a terminal or a script. [Install it](../installing/README.md) first.
`kremvax help` lists every command.

With [a local relay](practice.md) running, in another terminal:

```sh
kremvax init --relay ws://127.0.0.1:7777
kremvax profile set --name alice
kremvax subscribe comp.lang.lisp
kremvax post comp.lang.lisp                # opens your editor
kremvax sync                               # fetches new posts
kremvax threads comp.lang.lisp
kremvax replies                            # replies to you and mentions, in any group
kremvax posts                              # the latest posts in your groups, in one list
kremvax people                             # who has posted, whoever posted first first
kremvax export --file kremvax.jsonl        # all posts in a file, for others to load
kremvax likes                              # your posts that people like, in any group
kremvax show 3fa9c1d2                      # an id from the list; --peek leaves it unread
kremvax raw 3fa9c1d2                       # the Nostr event it is, as JSON
kremvax reply 3fa9c1d2
kremvax like 3fa9c1d2                      # unlike takes it back
```

## Your relays

Without `--relay`, `kremvax init` starts you on two public relays,
`wss://relay.primal.net` and `wss://relay.ditto.pub`.
[Default relays](../default-relays.md) has how we choose them.
Anything you post there can be read by anyone. Change the list with
`kremvax relay add` and `kremvax relay remove`.

## Use a key you have

To use a key you already have instead of a new one, give its secret
key (`nsec1...` or hex) on standard input. It is never an argument,
which would leave it in your shell history:

```sh
kremvax init --import --relay ws://127.0.0.1:7777   # asks for it, without showing it
pass show nostr/nsec | kremvax init --import        # or pipe it in
```

`init --import` then syncs once to fetch your profile and trust list.
Until a sync has reached a relay, `kremvax profile set` and the trust
commands refuse, since they would replace the versions on your relays.

## Find groups

To find groups, `kremvax browse --scan` looks on your relays and shows
what it found as a tree: threads and posts in the last 30 days and in
all, people, and the latest post, with each branch counting the groups
under it. `kremvax browse comp` shows only the branch under `comp`, and
`kremvax threads GROUP` shows a group's threads
before you subscribe. Scanning only reads; it never sends your outbox.

## Older threads

The first sync of a group brings everything from the last 30 days, and at
least the newest 100 threads each of your relays has, however old they are.
If there may be more, `kremvax threads` says so at the end, and `--older`
gets the next 100, with their replies and likes, and then shows the list:

```sh
kremvax threads comp.lang.lisp --older
```

They count as unread, like any post you haven't seen. If a relay didn't
answer, nothing is lost: run it again later.

## Replies and likes

You don't need to subscribe to a group to hear back from it. Whatever
you subscribe to, `sync` also fetches the replies to your posts, the
new posts in threads you started, and posts that mention you, in any
group. It says how many of them are new, and how many new posts there are
to read in all. `kremvax replies` lists them, newest
first, with `*` on the ones you haven't read; `kremvax show ID` shows one
in its thread. It fetches the likes of your posts too: `kremvax likes`
lists the posts and who likes them, with `*` on those with new likes. A
group you only looked into isn't otherwise kept up to date: `browse GROUP
--scan` looks again.

## All posts in one list

`kremvax posts` lists posts rather than threads: the latest 20 in the
groups you follow, your own included, newest first. It reads what is stored
here and asks no relay, so run `kremvax sync` first for the latest.

```text
   ID        DATE (UTC)        FROM   GROUP           SUBJECT · TEXT
*@ 3fa9c1d2  2027-01-01 07:22  rms    comp.lang.lisp  Macros · Functions first, and…
   7f3e78f7  2027-01-01 06:40  alice  comp.lang.lisp  Macros · Do you reach for macros…
```

The line above the list counts the posts: `the latest 20 of 109, 4 new` means
that 4 of the 109 are new, listed or not.

`*` is new, and `@` is for you: it answers one of your posts, is in a
thread you started, or mentions you. After the subject comes how the text
starts, without what it quotes. A terminal shows as much of it as fits; a
file or another program gets the whole line.

These narrow the list, alone or together:

```sh
kremvax posts comp.lang                    # comp.lang and the groups under it
kremvax posts --by alice                   # one person: a name, an npub or a post
kremvax posts --by me                      # your own
kremvax posts --others                     # everyone's but your own
kremvax posts --new                        # those you haven't read
kremvax posts --count 50                   # more than 20
kremvax posts --days 7                     # all of the last 7 days
kremvax posts comp.lang --by alice --new --full   # with the whole text of each
```

- You don't need to follow a group to list it by name.
- `--by` looks in every group, followed or not, unless you name one. It finds
  the posts stored here: in groups you don't follow, those that `browse
  --scan` or the replies to you brought.
- Posts from people you muted, and in threads you muted, are left out unless
  you add `--all`, which marks them `m`.
- [Your reading mode](#choose-what-you-see-of-strangers) applies, but not
  with `--by`: you asked for that person.
- The last line counts what was left out, deleted posts too.
- Nothing is marked read. `kremvax show ID` shows a post in its thread, and
  marks the thread read.
- **Latest posts** in [the graphical client](graphical-client.md#latest-posts)
  is the same list as `kremvax posts --others`.

## Who has posted

`kremvax people` lists everyone who has posted in the groups stored here,
followed or not, by their first post:

```text
  #  NAME     FIRST       LATEST      POSTS
  1  rms ✓    2026-12-14  2027-01-02     62
  2  alice    2026-12-17  2026-12-17      2
  3  knuth ✓  2026-12-19  2027-01-02     39

3 people, 103 posts in 9 groups. `kremvax posts --by NAME` lists someone's posts.
```

`kremvax people comp.lang` lists those who posted in `comp.lang` and the
groups under it, and counts only what they posted there.

- It reads what is stored here and asks no relay, so your list can differ
  from someone else's. There may be posts in groups you never looked into,
  or on relays you don't use. A group also starts with [the last 30
  days](#older-threads), so for someone who was there before that, `FIRST`
  is the first post you have.
- The days are in UTC, and as the posts give them. Their authors' programs
  write them, so nothing proves who came first.
- Someone who only reads, or likes posts, isn't listed. Nobody can tell that
  two keys are the same person, either.
- [Your reading mode](#choose-what-you-see-of-strangers) leaves out people
  when it hides all they wrote, so it clears the list of a flood of
  strangers.
- People you muted are left out, and so are those who wrote only in threads
  you muted. `--all` lists them too, and marks them `m`.
- The `Not listed` line says how many were left out, and why.

## Export the posts

`kremvax export` writes the posts stored here so that other people and
programs can load them: to seed a new client, fill a relay, or keep a copy.

```sh
kremvax export --file kremvax.jsonl           # everything in one file
kremvax export comp.lang --file lang.jsonl    # comp.lang and the groups under it
kremvax export --folder kremvax-posts         # a file for each group and month
kremvax export | gzip > kremvax.jsonl.gz      # to standard output
```

The format is one signed Nostr event to a line, which relay programs such as
strfry read. Use one file to hand to someone. A folder suits publishing:
exporting to it again writes only the files that changed, and removes what was
deleted since.

- **What goes in:** the posts of every group stored here, followed or not,
  with their likes, and the profiles and public trust lists of their authors.
- **What you add with `--all`:** posts and likes by people you muted, posts in
  threads you muted, and what [your reading
  mode](#choose-what-you-see-of-strangers) hides. (In `posts` and `people`,
  `--all` is only about mutes.)
- **What never goes in:** deleted posts, though the requests to delete them
  do, so that copies elsewhere go too; what no relay has accepted yet; and
  posts that only their author may pass on, or that are past their date.
- **Your settings and your key stay here.** But an archive shows which groups
  you have, and someone who compares it with a relay can see whose posts are
  missing, and guess whom you muted.
- It asks no relay, so it has only what you have fetched.
- **Nothing else is overwritten.** It refuses a file that isn't an archive, and
  a folder with other things in it, apart from a README, a license and names
  that start with a dot, such as `.git`. An archive that is there becomes what
  this export has, so don't point it at somebody else's.

To read an archive, [start a local relay with it](practice.md#posts-from-an-archive).
[The design note](../design/post-archive.md) has the layout of the folder, and
what an archive proves.

## See a post as raw JSON

Every post is a Nostr event: a small piece of JSON, signed by its author.
`kremvax raw` prints it on one line, as other Nostr programs take it, and `jq`
makes it easier to read:

```sh
kremvax raw 3fa9c1d2
kremvax raw 3fa9c1d2 | jq
kremvax raw 3fa9c1d2 | jq -c '.tags[]'        # one tag to a line
```

`I` or `E` is the group or the thread it belongs to, `e` the post it answers,
and the `t` tags name its group and the groups above it.
[The protocol](../spec.md) explains them all. In the graphical client, **View
raw JSON** in a post's **⋯** menu shows the same.

`kremvax --json show` is something else: what Kremvax makes of a thread, with
names, trust and what you have read.

## Mute a person or a thread

To mute someone, name them by their `npub` or by any of their posts;
to mute a thread, name any post in it. Muting is kept on your computer
and publishes nothing:

```sh
kremvax mute author 7f3e78f7               # the author of this post
kremvax mute thread 3fa9c1d2
kremvax muted                              # what you muted
kremvax unmute author npub1...
kremvax threads comp.lang.lisp --all       # muted threads too
kremvax show 3fa9c1d2 --all                # muted people's posts too
```

## Trust someone

To trust someone, name them by the `npub` they gave you, by one of their
posts, or by their name. `threads` and `show` mark the people you trust
with ✓. Anyone can copy a name and a profile, so the mark goes by key:
someone with a trusted person's name but another key is marked `!`
instead. A name that two people use is refused, with both keys, so you
can pick the right one. Trusting someone who goes by the same name as
someone you already trust warns you, with both keys. Your trust list is
public: `sync` publishes it to your relays as a NIP-51 follow set (kind
30000, `d` tag `kremvax-trust`), never as your kind 3 follow list.

Trust spreads through trust lists. At trust depth 2, the default, the
people on the trust lists of the people you trust are marked too, as
`carol ✓ via bob`; at depth 3, the most, so are the people on their
lists (`✓ via alice → bob`). Each sync fetches the lists that takes.
When a vouch goes wrong, `distrust` the person: nobody's vouch counts
for them, and their own list stops counting for you, so everyone
trusted only through them loses the mark. `distrust` is kept on your
computer and never published; they are marked `✗`. Muting someone stops
their list counting too.

```sh
kremvax trust npub1...                     # a key someone gave you
kremvax trust 7f3e78f7                     # the author of this post
kremvax trust alice                        # a name, if only one person uses it
kremvax trusted                            # whom you trust, and don't
kremvax trusted --all                      # also whom you trust through them
kremvax untrust npub1...
kremvax trust-depth 3                      # 1, 2 (the default) or 3
kremvax distrust 7f3e78f7                  # undo a bad vouch, privately
kremvax undistrust npub1...
```

## Choose what you see of strangers

The reading mode decides what you see of the people you don't know:
everyone but the people you trust, within your trust depth, and the
people they or you replied to in that thread. `everyone`, the default,
shows them. `collapse` folds each run of their posts in a thread into
one line, such as `(3 posts from people you don't know)`, and `trusted`
leaves them out. In both, the threads they start aren't listed but
counted, `threads` counts the replies hidden in a HIDDEN column, and
`groups` and `browse` say how many posts are hidden. People you chose
not to trust count as people you don't know, even where someone you
trust replied to them. The mode is kept in `config.toml`
(`reading_mode`):

```sh
kremvax reading-mode                       # the mode, and what it does
kremvax reading-mode collapse              # everyone, collapse or trusted
```

## Try it as two people

To try this with a friend before inviting anyone, keep two identities
on one machine, each in its own home, and swap `npub`s:

```sh
KREMVAX_HOME=/tmp/alice kremvax init --relay ws://127.0.0.1:7777
KREMVAX_HOME=/tmp/bob kremvax init --relay ws://127.0.0.1:7777
KREMVAX_HOME=/tmp/alice kremvax trust BOBS_NPUB
KREMVAX_HOME=/tmp/bob kremvax trust ALICES_NPUB
```

## Offline, and sending

Reading never needs the network: `threads`, `posts` and `show` read the local
store.

What you write goes to all your relays at once: posts, replies, likes,
deletions, your trust list and your profile. So others have it with their next
check. The command says where it went:

```text
Posted 41578c04 (thread in comp.lang.lisp: "Just now").
Sent to 2 of your 3 relays. Later syncs offer it to the rest:
  wss://relay.example: could not connect: timeout
```

If no relay can be reached within 3 seconds, it waits in an outbox, and the
next `kremvax sync` sends it. `kremvax outbox` lists what waits.

## Short checks and whole syncs

Most of the time, `kremvax sync` is a **short check:** it asks all your relays
at once what is new since the last time. That takes a few seconds, however
many posts you have.

Once a day for each relay, a **whole sync** follows: it asks about each of your
groups in full. That takes longer, and finds most of what the checks missed,
such as a post that was written offline and sent hours later. The summary
says so:

```text
wss://relay.ditto.pub: 0 new, 0 already here, 0.4 s
wss://nostr.data.haus: 1 new, 52 already here, 26.8 s, whole sync
  1 item came only with the whole sync
```

- `kremvax sync --whole` does that now, on all relays.
- A group you have just followed is asked about in full at the next sync, and
  so is a relay you have just added.
- If a relay refuses or hangs up part way, the summary says what it wasn't
  asked about yet, and the next `kremvax sync` goes on from there.

A whole sync asks each group from its newest post on that the last one saw. So
a late post that is older than that one is missed, as in every version so
far. [The design](../design/short-check.md#6-late-posts) has more on late
posts, and on what a check leaves to the whole sync.

## Watch a sync

In a terminal, `kremvax sync` has a line for each relay while it runs: what
it is asking, and how long it has waited for that relay so far. In the short
check all relays are busy at once, and each gets its eight questions
together:

```text
wss://relay.primal.net  checking, 5 of 8 answered   1.1 s
wss://relay.ditto.pub   checked                     0.4 s
So far                                              2.3 s
```

What is asked in full is asked of one relay after another:

```text
wss://relay.primal.net  2 new, 38 already here    8.8 s
wss://relay.ditto.pub   group 4 of 7: likes       2.1 s
So far                                           12.0 s
```

When it is done, a summary takes their place, with the time for each relay
and in all. Into a file or another program, it prints the summary alone.

`kremvax sync --verbose` lists every question as it is answered, and every
post sent, which is good for finding out why a sync is slow, and for
showing to others:

```text
    AT  RELAY             ASKED FOR            GROUP           ITEMS  SECONDS
   0.7  relay.ditto.pub   (connected)                                     0.7
   0.9  relay.primal.net  (connected)                                     0.9
   1.0  relay.ditto.pub   check: replies                           0      0.1
   1.0  relay.ditto.pub   check: posts                             1      0.1
   1.2  relay.primal.net  check: replies                           0      0.3
   2.1  relay.primal.net  new threads          comp.lang.lisp      1      0.3
   2.3  relay.primal.net  new replies          comp.lang.lisp      3      0.2
   2.3  relay.primal.net  2 new
```

`AT` is the time since the start, and `SECONDS` how long the relay took.
`ITEMS` are what it sent back, and a line such as `2 new` follows when
Kremvax didn't have some of them. What went wrong is at the end of the line.
The log names your relays and your groups, and nothing else about you.

## What a sync asks of your relays

`kremvax sync --traffic` also shows what the sync asked of each relay, by
kind, how much came back, and the data and time that took. `browse --scan
--traffic` does the same for a scan. This is a whole sync with nothing new:

```text
Traffic with ws://127.0.0.1:7777: 1 connection, 42 questions, 170.7 KB up, 23.9 KB down.
  ASKED FOR       TIMES  ITEMS  NEW  KB UP  KB DOWN  SECONDS
  short check         8      0    0    2.1      0.3      0.3
  new threads         7      7    0    1.1      7.8      0.2
  new replies         7      7    0    8.1     10.6      0.3
  likes               8      7    0   68.0      4.7      0.1
  deletions           8      0    0   90.6      0.3      0.2
  replies to you      2      0    0    0.4      0.1      0.0
  profiles            1      0    0    0.2      0.0      0.0
  trust lists         1      0    0    0.2      0.0      0.0
```

`ITEMS` are what the relay sent back, and `NEW` those Kremvax didn't have. On
most days, `short check` is the only line.

To see how it adds up over time, let Kremvax keep these numbers. It does
so only once you ask, for the graphical client's syncs too, and nothing
is sent anywhere:

```sh
kremvax traffic on                         # keep them from now on, for 30 days
kremvax traffic                            # the last 24 hours, hour by hour
kremvax traffic --daily                    # the last 30 days, day by day
kremvax traffic off                        # stop
kremvax traffic clear                      # delete those kept so far
```

Counting makes no extra questions. The data is that of the messages:
opening a connection and encrypting it come on top. The numbers are kept
in `traffic.db`, beside your secret key.

## Drafts

`post` and `reply` open `$VISUAL` or `$EDITOR` on a plain-text draft:

```text
Group: comp.lang.lisp
Subject: Macros vs. functions for DSLs

Do you reach for macros or plain functions when building a DSL?
```

A reply has only the `Subject:` header, and quotes the post it answers.
For scripts, `--file PATH` reads the same format from a file (`-` for
standard input). `kremvax post GROUP --file PATH` uses GROUP when the
draft has no `Group:` header, and refuses a draft that names another
group.

## Scripts and other front ends

For scripts and other front ends, `--json` makes any command print one
JSON object instead of sentences, and an error is a JSON object too,
with a `kind` a program can act on, such as `not_found` or
`several_people`. `--draft` prints the draft the editor would start
from, so a front end can open it in its own buffer and send it back
with `--file -`. The output is described in
[JSON output](../json-output.md):

```sh
kremvax --json threads comp.lang.lisp | jq -r '.threads[].subject'
kremvax --json show 3fa9c1d2 | jq '.posts[] | {name: .author.name, body}'
kremvax --json reply 3fa9c1d2 --draft | jq -r .draft
```

## Where your files are

Your identity lives in `~/.local/share/kremvax/` (the secret key is in
`secret.key`, readable only by you) and your relay list in
`~/.config/kremvax/config.toml`. On a Mac, both are in
`~/Library/Application Support/kremvax/`. `kremvax whoami` shows where
yours are. To keep a second identity apart, for
example to talk to yourself while testing, set `KREMVAX_HOME`:

```sh
KREMVAX_HOME=/tmp/bob kremvax init --relay ws://127.0.0.1:7777
```

## Read more

- [Web of trust](../web-of-trust.md)
- [JSON output](../json-output.md), for programs that use `kremvax`
- [The graphical client](graphical-client.md)
- [All documentation](../README.md)
