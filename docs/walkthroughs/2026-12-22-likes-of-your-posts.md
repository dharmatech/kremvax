# Walkthrough: likes of your posts

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-22 for commit `66bfc2d`, the prototype on the branch
> `likes-of-you`, after v0.1.0-alpha.13. Linux.

When somebody likes one of your posts, Kremvax now tells you, in any
group, whether you subscribe to it or not. **Likes**, under Replies to
you, lists your posts that people like, with a small grey number while
there is something new. How it was decided is in [likes.md](../likes.md).

There are two windows, yours and nooga's. You follow `test.kremvax`;
nooga only looked into it. You trust nooga and Adele Goldberg. The people
are named after real ones; what they say here is made up. It takes about
ten minutes.

## 1. Get ready

In the repository, on the branch `likes-of-you`, build the command, the
GUI, the relay and the spammer:

```bash
cargo build -p kremvax-cli -p kremvax-gui
cargo build -p kremvax-client --example local-relay --example sample-bad-actors
```

In a first terminal, start a relay on your machine:

```bash
target/debug/examples/local-relay 7791
```

**You should see** `Relay running at ws://127.0.0.1:7791. Press Ctrl-C
to stop.` Leave it running.

Everything else happens in a second terminal, also in the repository:

```bash
export PATH="$PWD/target/debug:$PWD/target/debug/examples:$PATH"
RELAY=ws://127.0.0.1:7791
as()     { local who=$1; shift; kremvax --home "/tmp/k-likes2/$who" "$@"; }
npub()   { as "$1" --json whoami | jq -r .npub; }
person() { as "$1" init --relay $RELAY > /dev/null; as "$1" profile set --name "$2" > /dev/null; }
```

## 2. People and posts

Everyone but nooga follows the group. nooga looks into it, as Browse
does, and asks a question; you answer:

```bash
mkdir -p /tmp/k-likes2
person you dharmatech
person nooga nooga
person kay "Alan Kay"
person goldberg "Adele Goldberg"
person ingalls "Dan Ingalls"
person joy "Bill Joy"
for p in you kay goldberg ingalls joy; do as $p subscribe test.kremvax > /dev/null; done
as nooga browse test --scan > /dev/null
ASK=$(printf 'Subject: Who remembers their first terminal?\n\nMine printed on paper. What was yours?\n' | as nooga --json post test.kremvax --file - | jq -r .id)
as nooga sync
as you sync > /dev/null
YOURS=$(printf 'Subject: Who remembers their first terminal?\n\nnooga wrote:\n> What was yours?\n\nA VT220, amber, borrowed from work and never quite returned.\n' | as you --json reply $ASK --file - | jq -r .id)
as you sync > /dev/null
for p in kay goldberg ingalls joy; do as $p sync > /dev/null; done
for p in nooga goldberg; do as you trust $(npub $p) > /dev/null; done
as you sync > /dev/null
```

**You should see**, from nooga's sync, `You are not subscribed to any
groups, so only replies to you and likes of your posts were fetched.`

## 3. Two windows

```bash
kremvax-gui --home /tmp/k-likes2/you &
kremvax-gui --home /tmp/k-likes2/nooga &
```

The name after **Kremvax**, at the top left, says whose window it is.

**You should see** in both, under **Replies to you**, the new line
**Likes**, with a heart and no number.

## 4. nooga hears that you like the question

In your window, open **Who remembers their first terminal?** and click
the heart on nooga's post.

In nooga's window, choose **Sync**. **You should see**:

- a small grey **1** beside **Likes**. Your answer is new as well, so
  **Replies to you** is bold and has its round 1: compare the two;
- in the status line at the bottom, `dharmatech liked your post.`

Choose **Likes**. **You should see** `dharmatech` in bold with a dot, and
under it the subject and the group. The 1 is gone: you have seen it. The
dot stays until you come back to Likes the next time.

Click the row. The thread opens with nooga's post marked.

## 5. Several people like one post

Three people like your answer, and Alan Kay replies to it:

```bash
for p in goldberg ingalls joy; do as $p like $YOURS > /dev/null; as $p sync > /dev/null; done
printf 'Subject: Who remembers their first terminal?\n\nAmber was the right choice.\n' | as kay reply $YOURS --file - > /dev/null
as kay sync > /dev/null
```

Choose **Sync** in your window. **You should see** the status line name
the reply first, and then `Adele Goldberg ✓ and 2 others liked your
post.` The grey number is 1, not 3: it counts your posts, not the people.

Choose **Likes**. **You should see** one row: `Adele Goldberg ✓ and 2
others`, and under it the first words of your answer, without the quote
it starts with. Rest the mouse on the row for all three names. Click it:
the thread opens at your answer.

## 6. Bill Joy changes his mind

```bash
as joy unlike $YOURS > /dev/null; as joy sync > /dev/null
```

**Sync** your window. **You should see** 2 in place of 3 in the row, and
nothing about it anywhere else. Now he likes it again:

```bash
as joy like $YOURS > /dev/null; as joy sync > /dev/null
```

Choose **test.kremvax** first, then **Sync**. **You should see** no number
beside Likes, and nothing in the status line: you knew that already.

## 7. A flood

2,500 made-up keys like your answer:

```bash
sample-bad-actors like-flood $RELAY --post $YOURS
```

Still in **test.kremvax**, choose **Sync**. **You should see** `2000
people liked your post.` in the status line, and still only a 1 beside
Likes.

Now, above the thread list, at **People you don't know**, choose
**Collapse**. **You should see** the 1 disappear: none of those people
count, so there is no news. Choose **Likes**: `Adele Goldberg ✓` alone is
left, and the header says how many likes aren't counted. Dan Ingalls and
Bill Joy are among them, since you trust neither.

Go back to **Show**. The row says `Adele Goldberg ✓ and 2002 others`, and
nothing is new: opening Likes settled the ones it left out too.

## 8. The command line

```bash
as goldberg sync > /dev/null; as goldberg like $ASK > /dev/null; as goldberg sync > /dev/null
as nooga sync
as nooga likes --peek
as nooga likes
as nooga likes
```

**You should see** `Adele Goldberg liked your post. See it with `kremvax
likes`.` after the sync. The first two lists mark the post with `*` and
say `New: Adele Goldberg`; the third doesn't, since the second one counted
as seeing it. If nooga's window synced in between, or shows Likes, it has
seen it already.

## 9. Clean up

Close both windows, stop the relay with Ctrl-C in the first terminal,
then:

```bash
rm -rf /tmp/k-likes2
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-22, Claude, before handing it over.** Ran every command as
written on a relay and homes of its own, with `kremvax like` and `sync` in
place of the clicks. Went through parts 4 to 7 in the window by
screenshot, your window in the light theme and nooga's in the dark one at
its narrowest. Also opened a home made by v0.1.0-alpha.13, with a like
already in it: the like is listed, and isn't new.

**2026-12-22, dharmatech, Linux.** Tried it in the two windows and the
terminal that Claude had set up with these commands, and kept it as it
was. No changes asked for.
