# Walkthrough: a relay that was down catches up

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-23 for commit `5985e1f` on the `retry-missed-relays`
> branch, which builds on v0.1.0-alpha.18. Linux.

Kremvax sends each post to all your relays, and counts it as sent once
one of them accepts it. Until this branch, that was the end of it: a
relay that was down at that moment never got the post, and people who
use only that relay never saw it. Now Kremvax notes the relays that
missed a post and offers it to them again at later syncs, for a week.

Two windows side by side: **Donald Knuth**, on two relays of which one
is down, and **Alan Kay**, who uses only the one that is down. It takes
about five minutes.

## 1. Get ready

In the repository, on the branch, build the command, the GUI and the
relay:

```bash
git switch retry-missed-relays
cargo build -p kremvax-cli -p kremvax-gui
cargo build -p kremvax-client --example local-relay
```

In a first terminal, start one relay. The other, on port 7792, stays
down for now:

```bash
target/debug/examples/local-relay 7791
```

In a second terminal, also in the repository, make the two people:

```bash
export PATH="$PWD/target/debug:$PATH"
UP=ws://127.0.0.1:7791
DOWN=ws://127.0.0.1:7792
knuth() { kremvax --home /tmp/k-knuth "$@"; }
kay()   { kremvax --home /tmp/k-kay "$@"; }
knuth init --relay $UP --relay $DOWN
knuth profile set --name "Donald Knuth"
knuth subscribe test.kremvax
kay init --relay $DOWN
kay profile set --name "Alan Kay"
kay subscribe test.kremvax
knuth sync
```

**You should see**, after `knuth sync`, that 7792 was `not reached`, and
at the end `1 item still to reach ws://127.0.0.1:7792`: Knuth's profile.

## 2. Open both windows

```bash
target/debug/kremvax-gui --home /tmp/k-knuth --light &
target/debug/kremvax-gui --home /tmp/k-kay --dark &
```

## 3. Knuth posts

In **Knuth**'s window, choose **New thread** and post something in
`test.kremvax`. The window syncs right after. Then choose **Details** at
the bottom right.

**You should see** `Everything you wrote has reached a relay.`, and
below it, under **Not on every relay yet**, `2 items still to reach it`
beside 7792: the post and the profile.

## 4. The relay comes back

In a third terminal, start the relay that was down:

```bash
target/debug/examples/local-relay 7792
```

In **Knuth**'s window, choose **Sync**. (It also syncs on its own every
five minutes, so it may have got there first.)

**You should see**, in Details, `2 items accepted` beside 7792, and
**Not on every relay yet** gone.

## 5. Kay reads it

In **Kay**'s window, choose **Sync**.

**You should see** Knuth's thread, though Kay's only relay was down when
it was written.

## 6. Clean up

Close both windows, stop both relays with Ctrl-C, then:

```bash
rm -rf /tmp/k-knuth /tmp/k-kay
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-23, dharmatech, Linux.** Claude ran parts 1 and 2, with other
ports and homes, and opened both windows on the desktop; dharmatech went
through the rest in them. It worked: the thread reached the relay that
had been down, and Kay read it there.

dharmatech also added a third relay in Settings, a throwaway one that
refuses every post, posted again, and removed it. The relay's log shows
that it was offered the new post once. That relay isn't in the
repository; the tests in
`crates/kremvax-client/tests/missed.rs` have one like it.
