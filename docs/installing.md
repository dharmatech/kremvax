# Installing Kremvax

On Linux you can download Kremvax ready to run. Anywhere else, or for the
newest code, [build it from source](../README.md#trying-it).

## Download it

1. Get `kremvax-VERSION-linux-x86_64.tar.gz` from the
   [releases page](https://github.com/dharmatech/kremvax/releases).
2. Unpack it and start the graphical client:

   ```sh
   tar xzf kremvax-*-linux-x86_64.tar.gz
   cd kremvax-*-linux-x86_64
   ./kremvax-gui
   ```

3. To run it from anywhere, copy the programs to a folder on your `PATH`:

   ```sh
   install -Dm755 -t ~/.local/bin kremvax kremvax-gui
   ```

The download also has `kremvax`, the command-line tool. The
[Emacs client](https://github.com/dharmatech/kremvax.el) needs only that
one.

## What it runs on

64-bit Intel and AMD computers, with Ubuntu 22.04, Debian 12, Fedora 36
or anything newer. Other distributions work if they have glibc 2.35 or
later; Alpine doesn't use glibc, so build from source there.

If `kremvax-gui` says it can't find `libxkbcommon-x11.so.0`:

```sh
sudo apt install libxkbcommon-x11-0     # Ubuntu, Debian
sudo dnf install libxkbcommon-x11       # Fedora
```

## Check that it's genuine

Kremvax holds your secret key, so it's worth a moment. Download
`SHA256SUMS` from the same release, and check that the file arrived
whole:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

GitHub also signs a statement of which commit each download was built
from. With the [GitHub CLI](https://cli.github.com):

```sh
gh attestation verify kremvax-*-linux-x86_64.tar.gz --repo dharmatech/kremvax
```

## Updating

Kremvax doesn't update itself. Download the new version and replace the
programs. Your key, settings and posts are kept elsewhere, so they stay.

## Read more

- [Getting started](../README.md#the-graphical-client)
- [All documentation](README.md)
