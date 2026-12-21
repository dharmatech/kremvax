# Walkthrough: replies to you, without subscribing

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-21 for commit `f533141` on the `replies-to-you`
> branch, which builds on v0.1.0-alpha.9. Linux.

nooga, the first person to try Kremvax from outside, looked into
`test.kremvax` from Browse without subscribing, posted, and saw no
replies until subscribing
([#1](https://github.com/dharmatech/kremvax/issues/1)). Sync only asked
relays about subscribed groups. On this branch, every sync also asks
for replies to you, in any group; **Replies to you** at the top of the
groups column lists them; and a group you only looked into says in its
header that Kremvax doesn't keep it up to date.

This is the scenario from the issue, with two windows side by side:
**you**, subscribed to `test.kremvax`, and **nooga**, subscribed to
nothing. It takes about ten minutes.

## 1. Get ready

In the repository, on the branch, build the command, the GUI and the
relay:

```bash
git switch replies-to-you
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
you()   { kremvax --home /tmp/k-you "$@"; }
nooga() { kremvax --home /tmp/k-nooga "$@"; }
```

## 2. Two people

You subscribe to `test.kremvax`. nooga subscribes to nothing, looks
into the group as Browse does, and starts a thread there:

```bash
you init --relay $RELAY
you profile set --name you
you subscribe test.kremvax
nooga init --relay $RELAY
nooga profile set --name nooga
nooga browse test --scan
printf 'Subject: This is a test\n\nHello Kremvax!\n' | nooga post test.kremvax --file -
nooga sync
you sync
```

**You should see**, after `nooga sync`, `You are not subscribed to any
groups, so only replies to you were fetched.`, and after `you sync`, `2
new` from the relay: nooga's thread and profile.

## 3. Open both windows

```bash
target/debug/kremvax-gui --home /tmp/k-you &
target/debug/kremvax-gui --home /tmp/k-nooga &
```

Put them side by side. Each says whose it is in its title bar, after
**Kremvax**.

## 4. nooga looks into the group

In **nooga**'s window:

- The status line at the bottom says `Synced at …: no new replies to
  you. You aren't subscribed to any groups, so no other posts were
  fetched.` Before this branch, it said `nothing new.`
- **Replies to you**, above Subscribed and Browse, has no count.
- Choose **Browse**, then **test.kremvax**. **You should see** the
  thread `This is a test` with 0 replies, and in the header, in amber,
  beside **Scan** and **Subscribe**: `Kremvax doesn't keep this group up
  to date. Scan to look again, or subscribe; replies to you arrive
  either way.`

Leave the thread closed for now: a post on screen is marked read as
soon as it is drawn, which would clear the count you are about to see.

## 5. You reply

In **your** window, `test.kremvax` shows nooga's thread with a dot. Open
it, choose **Reply** on nooga's post, write something such as `Hey
nooga!`, and post it.

**You should see** the reply in the thread at once. The window syncs
right after you post, and then the status line says `Nothing waiting to
be sent.`

## 6. nooga hears back

In **nooga**'s window, choose **Sync** at the top (it would also sync on
its own within five minutes).

**You should see:**

- a **1** beside **Replies to you**;
- in the status line, `Synced at …: 1 new reply to you. You aren't
  subscribed to any groups, so no other posts were fetched.`;
- in Browse, `This is a test` now with 1 reply and a dot.

This is the difference from the issue: before this branch, nooga's sync
fetched nothing, and the thread stayed at 0 replies until **Scan** or
**Subscribe**.

Now choose **Replies to you**. The middle column lists `This is a test`
with `test.kremvax` beside it, and the header says `1 reply in 1
thread, 1 new.` Open the thread: your reply is there, marked **new**.
Once it has been drawn, the count beside Replies to you goes away and
the header says `0 new`. The thread stays in the list.

Switching between **Subscribed** and **Browse** keeps Replies to you
selected; choosing a group leaves it.

## 7. The same from the command line

```bash
nooga replies
```

**You should see** `Replies to you: 1, 0 new` and your reply, from `you`
in `test.kremvax`, now read. Before the window marked it read it had a
`*`.

## 8. Clean up

Close both windows, stop the relay with Ctrl-C in the first terminal,
then:

```bash
rm -rf /tmp/k-you /tmp/k-nooga
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-21, dharmatech, Linux.** Claude ran parts 1 to 3 and opened
both windows on the desktop; dharmatech went through parts 4 to 6 in
them. It worked: your reply reached nooga's window, which subscribes to
nothing, and nooga read it there. Before this branch, the same steps
left nooga's thread with no replies.
