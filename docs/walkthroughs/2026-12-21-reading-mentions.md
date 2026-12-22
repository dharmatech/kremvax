# Walkthrough: reading mentions

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-21 for commit `2cc95d7` on the `mentions-reading`
> branch, which builds on v0.1.0-alpha.10. Linux.

A mention is a `nostr:npub1…` or `nostr:nprofile1…` link in a post's
text, the way NIP-27 writes them
([#7](https://github.com/dharmatech/kremvax/issues/7)). Until this
branch Kremvax showed one as the raw link. Now it shows `@name`, where
the name comes from the mentioned person's profile as your own store has
it, never from the author's text, and it is marked the way authors are:
✓ for someone you trust, a warning for a copy of a trusted person's
name. Sync fetches the profiles of people mentioned in new posts, so
they are named even when they have written nothing here.

This branch only reads mentions. Writing them (`@nooga` turning into a
link when you post) and hearing that you were mentioned come next.

Five people take part: **you**, who subscribe to `test.kremvax` and
trust **nooga**; a **copy** who borrowed the name nooga; a **stranger**
with no profile; and **knuth**, who mentions the other three. It takes
about ten minutes.

## 1. Get ready

In the repository, on the branch, build the command, the GUI and the
relay:

```bash
git switch mentions-reading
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
you()      { kremvax --home /tmp/k-you "$@"; }
nooga()    { kremvax --home /tmp/k-nooga "$@"; }
copy()     { kremvax --home /tmp/k-copy "$@"; }
stranger() { kremvax --home /tmp/k-stranger "$@"; }
knuth()    { kremvax --home /tmp/k-knuth "$@"; }
npub()     { "$1" --json whoami | jq -r .npub; }
```

## 2. Five people

nooga and the copy publish profiles with the same name. The stranger
never syncs, so no relay has a profile for them.

```bash
for p in you nooga copy stranger knuth; do $p init --relay $RELAY > /dev/null; done
you profile set --name you
nooga profile set --name nooga
copy profile set --name nooga
knuth profile set --name "Don Knuth"
nooga sync
copy sync
you subscribe test.kremvax
you trust $(npub nooga)
```

**You should see**, after `you trust`, `You trust npub1…` with nooga's
key, and that their posts are marked ✓.

## 3. knuth mentions them

```bash
knuth subscribe test.kremvax
printf 'Subject: Who knows about mentions?\n\nAsk nostr:%s, not nostr:%s, who only borrowed the name.\nnostr:%s has no profile anywhere.\n\n> quoted: nostr:%s\n\nIn code a link stays as typed: `nostr:%s`\n' \
  $(npub nooga) $(npub copy) $(npub stranger) $(npub nooga) $(npub nooga) \
  | knuth post test.kremvax --file -
knuth sync
you sync
```

**You should see**, after `you sync`, `4 new` from the relay: the
thread and three profiles, knuth's, nooga's (you trust nooga) and the
copy's. The copy wrote nothing and you don't trust them; their profile
came because the thread mentions them.

## 4. The command line

```bash
THREAD=$(you --json threads test.kremvax | jq -r '.threads[0].id')
you show $THREAD
```

**You should see** the body with names in place of the links:

```text
   Ask @nooga ✓, not @nooga !, who only borrowed the name.
   @npub1…… has no profile anywhere.

   > quoted: @nooga ✓

   In code a link stays as typed: `nostr:npub1…`
```

and, at the end, what the marks mean:

```text
✓ marks people you trust.
! has the name of someone you trust, but not their key: perhaps a copy.
```

The JSON gives each mention's place in the body, counted in characters,
and the person, for a front end such as the Emacs client:

```bash
you --json show $THREAD | jq -c '.posts[0].mentions[] | {start, end, name: .person.name, trusted: .person.trusted, copy: .person.shares_trusted_name}'
you --json version
```

**You should see** four mentions: nooga trusted, nooga as a copy, the
stranger named by a short npub, and nooga again in the quote. The
`version` features end with `"mentions"`.

## 5. The window

```bash
target/debug/kremvax-gui --home /tmp/k-you &
```

Choose **test.kremvax**, then the thread `Who knows about mentions?`.

**You should see**, underlined like links:

- `@nooga ✓`;
- `@nooga (not the nooga you trust)` for the copy;
- `@npub1…` with a short key for the stranger;
- `@nooga ✓` again inside the quote;

and the link in code shown as typed.

Hold the pointer over each one. The tooltip gives the name and short
npub and how you stand with them: `You trust them.`, or `Not the nooga
you trust: another key with that name.` for the copy. Clicking a
mention does nothing yet; a URL in a post still opens in the browser.

## 6. Clean up

Close the window, stop the relay with Ctrl-C in the first terminal,
then:

```bash
rm -rf /tmp/k-you /tmp/k-nooga /tmp/k-copy /tmp/k-stranger /tmp/k-knuth
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-21, dharmatech, Linux.** Claude ran parts 1 to 3 and opened
the window for **you** on the desktop; dharmatech looked at knuth's thread in it.
It worked.
