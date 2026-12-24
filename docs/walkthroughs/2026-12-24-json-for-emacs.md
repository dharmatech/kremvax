# Walkthrough: one post at a time, from the command line

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-24 for commit `071bdf4`, on the branch
> `claude/json-for-emacs-700959`, after v0.1.0-alpha.20. Linux.

The Emacs client is about to get a tree view, folded quotes and completed
names, so `kremvax --json` now gives it what those need. Here you try the
same thing with a few lines of shell in place of Emacs. How it was decided
is in [json-for-emacs.md](../design/json-for-emacs.md).

You trust Alan Kay, Don Knuth and nooga. Alan Kay trusts another nooga. The
people are named after real ones; what they say here is made up. It takes
about ten minutes, and needs `jq`.

## 1. Get ready

In the repository, build the command and the relay:

```bash
cargo build -p kremvax-cli
cargo build -p kremvax-client --example local-relay
```

In a first terminal, start a relay on your machine:

```bash
target/debug/examples/local-relay 7780
```

**You should see** `Relay running at ws://127.0.0.1:7780. Press Ctrl-C to
stop.` Leave it running.

Everything else happens in a second terminal, also in the repository.
First, the stand-in for Emacs. `tree` draws a thread from the JSON, one
line for each post, and `post` shows one post with its older quotes folded
and marks it read:

```bash
export PATH="$PWD/target/debug:$PATH"
as()  { local who=$1; shift; kremvax --home "/tmp/k-json/$who" "$@"; }
you() { as you "$@"; }
tree() {
  you --json show $THREAD --peek | jq -r '.posts as $posts | .lines[]
    | .depth as $depth | $posts[.post]
    | (if .unread then "●" else " " end) + " \(.id[:8])  "
      + ([range($depth) | "  "] | add // "") + .author.name
      + (if .author.trusted then " ✓" else "" end) + "  "
      + (if .new_subject then .new_subject + " · " else "" end) + .excerpt
    | .[:78]'
}
post() {
  you --json show $1 --peek | jq -r --arg id $1 '.posts[]
    | select(.id | startswith($id)) | .older_quotes as $older
    | reduce ($older | reverse[]) as $q (.body;
        .[:$q.start] + " [Show older quotes]" + .[$q.end:])'
  you mark-read $1
}
```

## 2. People and posts

```bash
mkdir -p /tmp/k-json
person() {
  as $1 init --relay ws://127.0.0.1:7780; as $1 subscribe test.kremvax
  as $1 profile set --display-name "$2" --name "$3"; as $1 sync
} > /dev/null
npub() { as $1 --json whoami | jq -r .npub; }
answer() {
  as $1 sync > /dev/null
  { as $1 reply $2 --draft; echo "$3"; } | as $1 --json reply $2 --file - | jq -r .id
  as $1 sync > /dev/null
}
person you "" dharmatech
person kay "Alan Kay" alankay
person don "Don Knuth" ""
person nooga "" nooga
person nooga2 "" nooga
as kay trust $(npub nooga2) > /dev/null; as kay sync > /dev/null
for p in kay don nooga; do you trust $(npub $p) > /dev/null; done
THREAD=$(printf 'Subject: Who remembers their first terminal?\n\nMine was a VT220, amber, borrowed from work.\nIt weighed as much as a small dog.\nThe keyboard was the best part.\nI never quite returned it.\n' | you --json post test.kremvax --file - | jq -r .id)
you sync > /dev/null
KAY=$(answer kay $THREAD "An ADM-3A. The arrow keys were on *h j k l*, and that is why vi has them there.")
DON=$(answer don $KAY "Mine printed on paper. It was loud.")
NOOGA=$(answer nooga $DON "Paper never crashed, nostr:$(npub kay)!")
VI=$(as don reply $KAY --draft | sed 's/^Subject:.*/Subject: Why vi moves with hjkl (was: Who remembers their first terminal?)/; $a That deserves a thread of its own.' | as don --json reply $KAY --file - | jq -r .id)
as don sync > /dev/null
```

It prints nothing.

## 3. How many there are to read

```bash
you sync
```

**You should see** a new line, `4 new posts to read.`, between what the
relay brought and `4 new replies to you.` The relay's own line says `4 new`
too. In part 7 the two differ.

## 4. Look without reading

```bash
you show $THREAD --peek | head -3
tree
tree
```

**You should see** `5 posts, 4 new`, and then the same tree twice, with a
dot on four of its five lines each time: looking marks nothing read. Each
line has the start of what its author wrote, without what they quote. The
last one says `Why vi moves with hjkl` first, without the old subject.

## 5. Read one post

```bash
post ${NOOGA:0:8}
```

**You should see** nooga's post, with `[Show older quotes]` after `Alan Kay
wrote:` in place of what you and Alan Kay said before, and then `Marked 1
post read.` The long `nostr:` link is how a post names Alan Kay. Emacs
already shows it as `@Alan Kay ✓`.

```bash
tree
you groups
```

**You should see** three dots, with none on nooga's line, and `3 new` for
test.kremvax. Read another in the same way, with the id from its line.

## 6. Names

```bash
you mentionable
```

**You should see** four people and what to write for each: `@alankay`,
`@nooga` for the nooga you trust yourself, and a `nostr:` link for Don
Knuth, whose name has a space, and for the other nooga.

Write to the other nooga, with what the list says:

```bash
OTHER=$(you --json mentionable | jq -r '.people[] | select(.person.via != []).write')
printf 'Subject: Which nooga?\n\nThis is for %s, not for @nooga2.\n' $OTHER | you --json post test.kremvax --file - | jq '{unmatched, mentioned: [.mentioned[] | {name, via: [.via[].name]}]}'
```

**You should see** that the post mentions one person, the nooga you trust
through Alan Kay. `nooga2` named nobody.

## 7. What a sync brought

Alan Kay changes his profile, likes your thread, and answers it:

```bash
as kay profile set --about "Dynabooks." > /dev/null
as kay like $THREAD > /dev/null
answer kay $THREAD "The amber ones were easier on the eyes." > /dev/null
you --json sync | jq '{new_posts, new: .relays[0].new}'
```

**You should see** `"new_posts": 1` and `"new": 3`.

## 8. What didn't change

```bash
you show $THREAD > /dev/null
tree
```

**You should see** no dots: without `--peek`, `show` marks all of it read,
as before.

If you have kremvax.el 0.1.0-alpha11 in `~/src/kremvax.el`, open Emacs on
this home. It is the released version, which knows nothing of all this:

```bash
emacs -Q -L ~/src/kremvax.el -l kremvax --eval "(setq kremvax-program \"$PWD/target/debug/kremvax\" kremvax-home \"/tmp/k-json/you\")" -f kremvax
```

**You should see** it work as it did.

## 9. Clean up

Stop the relay with Ctrl-C, then:

```bash
rm -rf /tmp/k-json
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-24, dharmatech, Linux.** Claude ran parts 1 and 2 beforehand.
dharmatech did the main steps of parts 3 to 6, up to the names: "It works".
Claude had run the whole walkthrough on another port, with the released
kremvax.el in part 8.

`you`, `tree` and `post` are shell functions, so they are there only in the
terminal where part 1 was pasted. dharmatech first ran `you sync` in
another shell, which didn't know it, and then used small scripts in their
place.
