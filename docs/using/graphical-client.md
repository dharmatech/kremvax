# The graphical client

A tour of the screens. [Getting started](README.md) covers the first
start.

![Subscribed groups on the left, the threads of comp.lang.lisp in the
middle, and a nested thread on the right](../images/kremvax-gui.png)

## Latest posts

**Latest posts** (top left) lists what other people wrote in all the
groups you subscribe to, newest first. Each post has two lines: who wrote
it, the group and the time (in UTC), then the subject and how the text
starts. A dot marks posts you haven't read, and the tray icon of Replies to
you marks those that are for you.

- **Click a post,** or press the up and down keys, to read it on the right.
  Only that post is marked read, and it stays in the list, so you can find it
  again.
- **Show in thread** shows the whole discussion at that post. **Back**, or
  Alt+Left, returns to the post.
- **Include mine** lists your own posts too. Kremvax remembers it.
- **Show more,** at the end of the list, goes back another 50 posts. They are
  all on your computer already, so nothing is asked of your relays.

The header says how many posts there are and how many are new, and what your
[reading mode](#threads) and mutes leave out. `kremvax posts` lists
[the same in a terminal](command-line.md#all-posts-in-one-list).

## One person's posts

Click the name over a post, or an `@name` in one, to list everything that
person wrote, newest first. **Posts by NAME** in the post's **⋯** menu does the
same. Your own name, at the top of the window, lists your posts.

- **The list works like Latest posts:** a click or the up and down keys show
  one post on the right, and **Show in thread** the discussion around it.
- **The arrow above the list** names the list you came from, and leads back to
  it as you left it.
- **The header says who it is:** the trust marks their posts have, and the
  start and end of their key, as two people can have one name.
- **It lists what is stored on your computer,** in any group, whether you
  follow it or not. Your reading mode hides none of it. Groups you don't follow
  are as fresh as your last look at them in Browse.
- **Posts you muted** are left out. The header says how many there are, and
  **Show** lists them.

## Replies to you

**Replies to you** (under it) lists the threads where someone answered
one of your posts, posted in a thread you started, or mentioned you, in
any group, whether you subscribe to it or not, with how many you haven't
read. Opening one shows the whole thread. Your reading mode and mutes
apply to them, since anyone can tag you.

## Likes

**Likes** (under it) lists your posts that people like, in any group,
with who likes them. The small number is how many of your posts have new
likes; opening the list clears it, and choosing a post opens its thread
there.

## Groups

**Groups** (left): **Subscribed** lists your groups; subscribe by typing
a name such as `comp.lang.lisp`. The count is how many posts you haven't
read.

**Browse** shows every group seen on your relays as a tree, with its
posts and people in the last 30 days. Branches such as `comp` start
folded and count everything under them; the chevron unfolds one. Browse
scans your relays the first time you open it (scanning only reads), and
**Scan relays** looks again. Top-level names such as `comp` are only
headings, and new threads go in a group under one.

A single word such as `asknostr` is a hashtag of other Nostr clients:
Browse leaves those out, but you can subscribe to one by typing it.

Choosing a group shows its threads without subscribing, with
**Subscribe**, and **Scan** to look again in that group and the groups
under it. Sync doesn't keep such a group up to date, and its header says
so; replies to you arrive either way.

## Threads

**Threads** (middle): newest activity first. A dot marks threads with
posts you haven't read, a check mark the people you trust, and a crossed
circle the people you don't.

Threads you muted, or started by someone you muted, wait behind a line
at the end that shows them.

A group starts with everything from the last 30 days, and at least the
newest 100 threads each of your relays has, however old they are. If there
may be more, the list ends with **There may be older threads**, and **Get
more** fetches the next 100. They count as unread, like any post you haven't
seen. Once your relays have no more, the line goes away.

Above the list, **People you don't know: Show, Collapse, Hide** is the
reading mode. Collapse folds each run of posts by people you don't know
into one line with **Show**; Hide leaves them out, and the thread's
header counts them, with **Show them**. People you trust, and the people
they (or you) reply to in a thread, are always shown, so a newcomer
someone answered stays. In both, threads started by people you don't
know wait behind a line at the end of the list, a number beside Replies
counts what is hidden, and a crossed eye in the groups list and in
Browse counts it too.

## The thread

**The thread** (right): the whole discussion as a tree. Posts are marked
read as they scroll into view. A reply that changes the subject shows
the new one; a deleted post keeps its place as a placeholder; quotes
inside a quote are folded behind **Show older quotes**; your own posts
say "not sent yet" until a relay has them.

The heart on a post likes it, publicly, and clicking it again takes that
back; the tooltip says who likes the post. People you muted don't count,
nor do people you don't know when the reading mode hides them.

The **⋯** menu on a post copies a link to it, shows its raw JSON, [lists its
author's posts](#one-persons-posts), trusts, doesn't trust or mutes them, or
mutes the thread. People you trust
are marked **trusted** beside their name, and people you trust through
them **trusted via bob**, with the whole path (you → alice → bob → carol)
in a tooltip. **Don't trust** marks someone **not trusted**: nobody's
vouch counts for them, and their own trust list stops counting for you.

The marks go by key, so someone who copies a trusted person's name and
profile doesn't get them: their posts say **not the NAME you trust**
instead, and the thread list puts a warning sign beside them. Trusting a
second person by a name you already trust warns you.

A muted person's replies shrink to one line that keeps its place, with
**Show**. The notice at the top can undo a trust, a don't-trust or a
mute.

**View raw JSON** shows what the post is underneath: a Nostr event, signed
by its author. That is all there is to a post: who wrote it (`pubkey`), when,
the text (`content`), and tags that say where it belongs, such as its group
and its subject. [The protocol](../spec.md) explains each tag. **Copy** takes
all of it, for another program.

## Settings

Settings lists everyone you trust, with a field to paste the `npub`
someone gave you; how far trust spreads (1, 2 or 3 hops); the reading
mode; everyone you trust through others, each with **Don't trust**; the
people you don't trust; and everything you muted.

## All posts and Tree

**All posts** and **Tree** (top right of the thread) are two ways to
read it. The tree has one line for each post, showing who answers whom
and how the post starts, over the one you are reading. Click a line, or
press the up and down keys. There, a post is marked read when you get to
it. Kremvax remembers which you used last.

## Writing

**New thread** and **Reply** open a form in the right-hand column. A
reply starts with the post it answers quoted. [Formatting in
posts](formatting.md) says which Markdown works.

## Sync

**Sync** sends what you wrote and fetches new posts.

Kremvax also syncs by itself; Settings turns that off:

- when it starts, and every 5 minutes while its window is in front;
- every hour while the window is in the background, and at once when you
  come back to it;
- right after you post, like something, follow a group, or change whom you
  trust.

If you have just run `kremvax sync` in a terminal, the window shows what that
brought, and asks your relays nothing.

The line at the bottom says how the last sync went and what it covered
(it says so when you aren't subscribed to any groups), and **Details**
shows each relay's result, anything not sent yet, and anything one of
your relays missed while another took it. Kremvax keeps offering that
relay what it missed for a week.

### Whole sync

Most syncs are [short checks](command-line.md#short-checks-and-whole-syncs):
they ask only what is new, and take a few seconds. Now and then Kremvax asks
about each of your groups in full, which finds most of what came late: every
hour until the end of January 2027, to see what the checks miss, and once a
day after that.

**Whole sync,** under **Details,** does it now. Details also says what came
only that way, and what a relay hasn't been asked about yet, because it
refused or hung up.

## Read more

- [Web of trust](../web-of-trust.md): how the trust marks and the reading
  mode work
- [Formatting in posts](formatting.md): which Markdown works
- [Practice on a private relay](practice.md), with sample groups and
  made-up spammers
- [The command-line tool](command-line.md)
- [All documentation](../README.md)
