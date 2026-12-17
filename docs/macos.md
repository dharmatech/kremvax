# Kremvax on a Mac

2026-12-17. Kremvax builds and runs on macOS, but nobody working on it
has a Mac, so it hasn't been tried on a real one yet. This page is for
the first people who do: how to build it, how to try it without
touching your real Nostr identity, and what to look at.

![Kremvax on macOS: the menu bar with kremvax-gui and Window, the
window's red, yellow and green buttons beside the title, subscribed
groups on the left and the threads of alt.folklore.computers in the
middle](images/kremvax-gui-macos.png)

*Kremvax on GitHub's Mac runner, a virtual machine with a small screen,
showing the made-up posts of the `sample-showcase` example.*

## What we know so far

CI builds Kremvax on GitHub's Mac machines for every push
(`.github/workflows/ci.yml`):

- On Apple Silicon (macOS 26), clippy and all the tests pass.
- The Intel build compiles and links. It is cross-built on the same
  machine, and not run.
- A job starts the graphical client with sample posts on a local relay
  and takes screenshots of the first-run screen and the main screen, in
  the light and dark themes. They look right, as above. Each run keeps
  them as `macos-screenshots`.

The Mac-specific code is small (`crates/kremvax-gui/src/desktop.rs`):

- a Kremvax menu with Services, Hide Kremvax, Hide Others, Show All and
  Quit Kremvax;
- a Window menu with Minimize, Zoom and Close Window;
- their shortcuts: Command-Q, Command-H, Option-Command-H, Command-M
  and Command-W;
- quitting when the window closes;
- coming to the front when it starts.

The screenshots show the menus are there, but nobody has clicked them
yet.

Known rough edges:

- It is built from source only. There is no `.app` to download yet, so
  the Dock shows a generic icon, and the application menu is called
  `kremvax-gui`.
- Kremvax picks the light or dark theme when it starts, following the
  system. Changing the system's appearance while it runs doesn't switch
  it (the same as on Linux). `--light` or `--dark` fixes the theme.
- Times are shown in UTC.

## Building

You need the Xcode Command Line Tools, which include git, and rustup:

```sh
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Then:

```sh
git clone https://github.com/dharmatech/kremvax.git
cd kremvax
cargo run --release -p kremvax-gui
```

The first build installs Rust 1.100.1 (pinned in `rust-toolchain.toml`)
and several hundred crates, and takes a few minutes. Use `--release`:
a debug build of the graphical client is noticeably slower.

The full Xcode app shouldn't be needed. GPUI, the framework the client
is built with, compiles its Metal shaders when the program starts, not
when it's built, so the Command Line Tools are enough. If the build
asks for Xcode or for `metal`, please report it.

## Trying it without your real identity

Kremvax keeps its files in `~/Library/Application Support/kremvax/`:
`config.toml`, `secret.key`, and the two stores, `events.db` and
`state.db`. With `--home DIR`, or `KREMVAX_HOME=DIR`, it keeps
everything under DIR instead (`DIR/config.toml` and `DIR/data/`), which
leaves your usual files alone.

The safest first try is the same as the screenshots: a relay on your
own Mac, filled with made-up posts, and a separate home. In one
terminal, start the relay and leave it running:

```sh
cargo run -p kremvax-client --example local-relay 7777
```

In another, fill it and start the client:

```sh
cargo run -p kremvax-client --example sample-showcase ws://127.0.0.1:7777
cargo run --release -p kremvax-gui -- --home /tmp/kremvax-test
```

On the first screen, remove the two public relays and add
`ws://127.0.0.1:7777`. Then subscribe to `comp.lang.lisp`, or find the
groups under **Browse**. `sample-showcase` prints the keys of two
people; trust them in Settings to see the trust marks. The README's
[Trying it](../README.md#trying-it) section describes the screens.

To try it with other people, keep the public relays. Posts there are
public. Put test posts in `test.kremvax`, and talk about Kremvax in
`nostr.apps.kremvax`.

## What to check

Anything that looks or feels wrong to a Mac user is worth reporting,
not only what is on this list.

Building:

1. Did it build with only the Command Line Tools? How long did the
   first build take?

Starting, the menus and the window:

2. The window opens in front of the terminal, and the menu bar shows
   `kremvax-gui` and **Window**.
3. Command-Q quits, and so does **Quit Kremvax** in the menu.
4. Command-W, **Close Window** and the red button close the window, and
   Kremvax quits.
5. Command-M and **Minimize** minimize the window. Does clicking
   Kremvax's Dock icon bring it back?
6. Command-H hides Kremvax, Option-Command-H hides the other apps, and
   **Show All** shows them again.
7. **Zoom** and the green button do what they do in other apps.
8. Dragging the top bar moves the window, and double-clicking it zooms
   or minimizes it, as set in System Settings (Desktop & Dock). The
   window resizes from its edges, down to a minimum size.

Text:

9. In the name field, the group name field and a new thread:
   Command-C, Command-X, Command-V, Command-A, Command-Z and
   Command-Shift-Z; Option-arrows move by word, and Command-arrows to
   the ends of the line.
10. Letters you type with Option on your usual keyboard layout (ą, ę
    and ł on a Polish one), accents typed in two steps (Option-E, then
    E, for é), and the emoji picker (Control-Command-Space). If you use
    an input method, such as Japanese or Chinese, its candidate window.

How it looks:

11. Text is sharp on a Retina screen, and bold shows. The client brings
    its own fonts (Noto Sans).
12. The light and dark themes both read well, and the theme matches the
    system's appearance when Kremvax starts.
13. Trackpad scrolling in the group list, the thread list and a long
    thread is smooth, with momentum.
14. If you have two displays, one Retina and one not, moving the window
    between them.

The rest:

15. **Copy** next to your public key in Settings puts the `npub` on the
    clipboard.
16. On the first screen, **Use a key I already have**, then **Choose
    file…**, opens the Mac's file chooser. Try it with a throwaway key,
    not your real one. This hasn't been tried on Linux either.
17. A link in a post opens in your browser.
18. The secret key is readable only by you:
    `ls -l /tmp/kremvax-test/data/secret.key` shows `-rw-------`.
19. The command-line tool: `cargo run -p kremvax-cli -- help` ends by
    naming `~/Library/Application Support/kremvax`, and
    `cargo run -p kremvax-cli -- --home /tmp/kremvax-test post test.kremvax`
    opens your `$EDITOR` (or vi) on a draft.
20. Sync with the public relays, post in `test.kremvax` and reply to
    yourself. Quit while a sync is running.

## Reporting

Please open a [GitHub issue](https://github.com/dharmatech/kremvax/issues),
or post in `nostr.apps.kremvax`. Say:

- your Mac (Apple Silicon or Intel) and macOS version;
- which commit you built (`git describe --tags --always`);
- what you did, what you expected, and what happened, with the
  terminal's output;
- screenshots: Command-Shift-4, then Space, captures one window.

What works is worth hearing too, so it can come off this list.
