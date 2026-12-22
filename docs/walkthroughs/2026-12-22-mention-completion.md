# Walkthrough: completing names while typing an @mention

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-22 for commit `20ec625`, which builds on the update to
> GPUI Kit 1.1 after v0.1.0-alpha.11. Linux.

[#8](https://github.com/dharmatech/kremvax/issues/8): in the window,
typing `@` and a letter lists the people you trust whose names match.
Picking one puts a chip in the text that reads `@nooga ✓` and means that
person, whoever else goes by the name. How it was decided is in
[mention-completion.md](../mention-completion.md).

You trust eleven people: two of them are called nooga, and seven have a
name or surname that starts with K. Guy Steele trusts Gerry Sussman and
Hal Abelson, so you trust them through him. You don't trust Bill Joy.
The people are named after real ones; what they say here is made up. It
takes about ten minutes.

## 1. Get ready

In the repository, build the command, the GUI and the relay:

```bash
cargo build -p kremvax-cli -p kremvax-gui
cargo build -p kremvax-client --example local-relay
```

In a first terminal, start a relay on your machine:

```bash
target/debug/examples/local-relay 7791
```

**You should see** `Relay running at ws://127.0.0.1:7791. Press Ctrl-C
to stop.` Leave it running.

Everything else happens in a second terminal, also in the repository:

```bash
export PATH="$PWD/target/debug:$PATH"
RELAY=ws://127.0.0.1:7791
as()     { local who=$1; shift; kremvax --home "/tmp/k-mentions/$who" "$@"; }
npub()   { as "$1" --json whoami | jq -r .npub; }
person() { as "$1" init --relay $RELAY > /dev/null; as "$1" profile set --name "$2" > /dev/null; }
```

## 2. Fifteen people

```bash
mkdir -p /tmp/k-mentions
person you you
person nooga nooga
person nooga2 nooga
person kay "Alan Kay"
person knuth "Donald Knuth"
person thompson "Ken Thompson"
person kernighan "Brian Kernighan"
person booth "Kathleen Booth"
person nygaard "Kristen Nygaard"
person iverson "Ken Iverson"
person goldberg "Adele Goldberg"
person steele "Guy Steele"
person sussman "Gerry Sussman"
person abelson "Hal Abelson"
person joy "Bill Joy"
as steele trust $(npub sussman) > /dev/null
as steele trust $(npub abelson) > /dev/null
```

Alan Kay starts a thread that mentions three of them:

```bash
printf 'Subject: Who remembers their first terminal?\n\n@%s and @%s were talking about this the other day, and @%s joined in.\n\nMine printed on paper. What was yours?\n' \
  $(npub nooga) $(npub sussman) $(npub joy) | as kay post test.kremvax --file - > /dev/null
```

Everyone sends what they have, and you trust eleven of them:

```bash
for p in nooga nooga2 kay knuth thompson kernighan booth nygaard iverson goldberg steele sussman abelson joy; do
  as $p sync > /dev/null
done
for p in nooga nooga2 kay knuth thompson kernighan booth nygaard iverson goldberg steele; do
  as you trust $(npub $p) > /dev/null
done
as you subscribe test.kremvax > /dev/null
as you sync > /dev/null
as you trusted --all
```

**You should see** the eleven under `People you trust (✓)`, two of them
called nooga, and Gerry Sussman and Hal Abelson under `Trusted through
them`, `via Guy Steele`.

## 3. Names in a quote

```bash
kremvax-gui --home /tmp/k-mentions/you &
```

Open the thread in `test.kremvax` and choose **Reply** on Alan Kay's
post.

**You should see** the quote name people as the post does, in chips:
`@nooga ✓`, `@Gerry Sussman ✓` and `@Bill Joy`, which has no ✓. (Before
this, a quote showed `nostr:npub1…` for each.) Rest the mouse on one: the
tooltip gives the short npub and how you trust them.

## 4. Pick someone

Under the quote, type `Hi @`. **You should see** nothing yet. Then type
`k`.

**You should see** a list under the `@`, nearest first: six people, and
a scrollbar, for there are seven. It goes on matching as you type more.

- Up and Down choose, and go round at the ends. The mouse chooses too,
  and the wheel scrolls.
- Enter, Tab or a click picks. The name becomes a chip with a space
  after it.
- Ctrl+Z takes the pick back in one step, and the list is there again.
- Backspace takes a chip as one piece: once for the space, once for the
  chip.

## 5. Two people called nooga, and one through another

Alan Kay's post mentions one of them. This is the other's npub:

```bash
npub nooga2
```

Type `@noo`. **You should see** both, told apart by the npub at the
right. Pick the one whose npub that is, and rest the mouse on the chip
to check.

Type `@gerry`. **You should see** `Gerry Sussman ✓ via Guy Steele`. Pick
him.

## 6. When it keeps out of the way

- Type `@k` and press Escape. The list closes, and stays closed as you
  type more of that word. The next `@` lists again.
- Type `` `@k ``, `me@k`, or `@k` on a line that starts with `>`: nothing
  is listed, for a name mentions nobody there.
- Move the caret into an `@word` with the arrow keys: nothing is listed,
  so the arrows still move through the text.
- After a pick, press Backspace once and type a letter right against the
  chip. It turns back into the link, since the link now names nobody;
  Backspace mends it.

## 7. Post it

Replace the text with `Thanks, `, pick nooga2, by its npub, again, and
press Ctrl+Enter.

**You should see** under the top bar `Mentioned nooga, who can find the
post once it is sent.`, and `Thanks, @nooga ✓` in the thread. Before
this, `@nooga` was refused here, as it could mean either. The reply is
sent at once. Ask both noogas in the terminal:

```bash
for p in nooga nooga2; do
  as $p sync > /dev/null
  echo "$p: $(as $p --json replies | jq '.replies | length')"
done
```

**You should see** `nooga: 1` and `nooga2: 1`. The first is Alan Kay's
post; the second is your reply. (If you picked the other nooga, it is
`nooga: 2` and `nooga2: 0`.)

## 8. Clean up

Close the window, stop the relay with Ctrl-C in the first terminal, then:

```bash
rm -rf /tmp/k-mentions
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-22, dharmatech, Linux.** Before this was written down,
dharmatech tried the prototype by hand with the same people, from a
shorter list of steps, and said it "feels right". The reply they posted
mentioned nooga2 and Gerry Sussman, both picked from the list. Claude
then moved the code into place, and ran every command here on the
result. Claude went through parts 3 to 7 by screenshot, some of it (the
mouse, the wheel, `me@k`, a quote, the caret moving into a word) on the
prototype only. Part 7 gave `nooga: 1` and `nooga2: 1`.
