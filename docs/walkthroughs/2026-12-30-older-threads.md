# Walkthrough: older threads

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-30 for commit `a1713b6` on the
> `claude/goofy-mendel-7254b0` branch, after v0.1.0-alpha.26. Linux.

Until alpha.26, following a group brought only its threads of the last 30
days, and said nothing about the others. Now it brings the newest 100,
however old, and offers more.

One window, on a relay with made-up threads up to 15 months old. It takes
about three minutes.

## 1. Get ready

In the repository, on the branch, build everything:

```bash
cargo build -p kremvax-cli -p kremvax-gui
cargo build -p kremvax-client --example local-relay --example sample-old-threads
```

In a first terminal, start the relay:

```bash
target/debug/examples/local-relay 7791
```

In a second terminal, also in the repository, fill it, and make a reader who
follows `comp.lang.smalltalk`:

```bash
export PATH="$PWD/target/debug:$PATH"
target/debug/examples/sample-old-threads ws://127.0.0.1:7791
kremvax --home /tmp/k-reader init --relay ws://127.0.0.1:7791
kremvax --home /tmp/k-reader relays
kremvax --home /tmp/k-reader subscribe comp.lang.smalltalk
```

**You should see** one relay, `ws://127.0.0.1:7791`, after `relays`.

## 2. Get more

```bash
kremvax-gui --home /tmp/k-reader --light &
```

**You should see** `100 threads, 133 new` above the thread list. The threads
are numbered from the oldest, so the newest is note 230. Scroll to the end.

**You should see** note 131, from half a year ago, and under it **There may
be older threads.** with a button, **Get more**. Choose it, and scroll to the
end again.

**You should see** note 31, and the line once more. Choose **Get more** again.

**You should see** `230 threads, 306 new`, and note 1 at the very end. The
line is gone, since the relay has no more.

## 3. Browse

Choose **Browse**.

**You should see** `rec.music.bach`, whose last post is five months old.
Alpha.26 doesn't find it. Choose it: its three threads are all there, and no
line offers more.

## 4. On the command line

Another reader, who starts from nothing:

```bash
kremvax --home /tmp/k-shell init --relay ws://127.0.0.1:7791
kremvax --home /tmp/k-shell subscribe comp.lang.smalltalk
kremvax --home /tmp/k-shell sync
kremvax --home /tmp/k-shell threads comp.lang.smalltalk
kremvax --home /tmp/k-shell threads comp.lang.smalltalk --older
```

**You should see** 100 threads and, at the end, how to get more; then
`Fetched 100 older threads in comp.lang.smalltalk.` and 200 threads.

## 5. Clean up

Close the window, stop the relay with Ctrl-C, then:

```bash
rm -rf /tmp/k-reader /tmp/k-shell
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-31, dharmatech, Linux.** Claude prepared the relay, the old
threads and the homes, and opened the window on the desktop; dharmatech
tried it there. It worked, and was a pleasure to use: best of all was
scrolling down and finding the line that says there may be older threads.
