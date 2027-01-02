# Building Kremvax from source

For the newest code, or where there's no
[download](README.md#download-it).

## What you need

- **Rust, through [rustup](https://rustup.rs).** Kremvax needs one
  particular version, and rustup fetches it the first time you build.
- **git, a C compiler, and two libraries** for the graphical client. On
  Ubuntu and Debian:

  ```sh
  sudo apt install git build-essential libxkbcommon-x11-dev libfontconfig-dev
  ```

  On Fedora the libraries are `libxkbcommon-x11-devel` and
  `fontconfig-devel`. The command-line tool doesn't need them.

On a Mac you need the Xcode Command Line Tools instead:
[Kremvax on a Mac](../macos.md#building) has the details.

## Build and install it

```sh
git clone https://github.com/dharmatech/kremvax.git
cd kremvax
cargo install --locked --path crates/kremvax-gui
cargo install --locked --path crates/kremvax-cli
```

The first is the graphical client, `kremvax-gui`; the second is the
command-line tool, `kremvax`. The
[Emacs client](https://github.com/dharmatech/kremvax.el) needs only the
second.

Cargo may warn that the default toolchain was "implicitly overridden".
That's expected: Kremvax picks its own version of Rust. Don't follow the
suggestion to use `cargo +stable install`, which may pick a version that's
too old.

The first build takes about five minutes on a fast computer, and longer
on a slow one. Then start the graphical client from anywhere:

```sh
kremvax-gui
```

## Where it goes

Cargo puts both programs in `~/.cargo/bin`, its usual place for them. If
your shell can't find `kremvax-gui`, open a new terminal; if it still
can't, add that folder to your `PATH`.

If you have the download too, your shell runs whichever comes first on
your `PATH`. `which kremvax-gui` says which one that is.

## Update it

In the `kremvax` folder, get the new code and install it over the old:

```sh
git pull
cargo install --locked --path crates/kremvax-gui
cargo install --locked --path crates/kremvax-cli
```

Your key, settings and posts are kept elsewhere, so they stay.

## Run it without installing

To try a change, or just to have a look:

```sh
cargo run --release -p kremvax-gui
cargo run --release -p kremvax-cli -- help
```

## Remove it

```sh
cargo uninstall kremvax-gui kremvax-cli
```

That leaves your key, settings and posts in place. The build itself
takes up a few gigabytes in the `target` folder; `cargo clean` deletes
that.

## Read more

- [Getting started](../using/README.md)
- [Installing Kremvax](README.md)
- [All documentation](../README.md)
