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

If you use Flatpak, there's [one of those](#as-a-flatpak) too, with only
the graphical client.

## What it runs on

64-bit Intel and AMD computers, with Ubuntu 22.04, Debian 12, Fedora 36
or anything newer. Other distributions work if they have glibc 2.35 or
later; Alpine doesn't use glibc, so build from source there.

If `kremvax-gui` says it can't find `libxkbcommon-x11.so.0`:

```sh
sudo apt install libxkbcommon-x11-0     # Ubuntu, Debian
sudo dnf install libxkbcommon-x11       # Fedora
```

## As a Flatpak

Get `kremvax-VERSION-linux-x86_64.flatpak` from the
[releases page](https://github.com/dharmatech/kremvax/releases), then:

```sh
flatpak install --user ./kremvax-*-linux-x86_64.flatpak
flatpak run io.github.dharmatech.kremvax
```

Kremvax is also in your applications menu, perhaps only after you log in
again. The first time, Flatpak may offer to add Flathub and download a
runtime from there, a few hundred megabytes that other Flatpaks share.

It runs in a sandbox: it can use the network, but it can't see your
files. It keeps its own key, settings and posts in
`~/.var/app/io.github.dharmatech.kremvax/`, apart from any other Kremvax
on your computer.

**To use a key you have**, choose **Use a key I already have** on the
first screen, then paste it or choose the file that holds it. Kremvax
gets to see only the file you choose.

**To bring everything over** from a Kremvax you already use on this
computer, copy its files before you start the Flatpak for the first time:

```sh
app=~/.var/app/io.github.dharmatech.kremvax
mkdir -p $app/config $app/data
cp -r ~/.config/kremvax $app/config/
cp -r ~/.local/share/kremvax $app/data/
```

After that the two go their own ways.

**To remove it**, run `flatpak uninstall --user
io.github.dharmatech.kremvax`. That leaves the key and the rest in place;
adding `--delete-data` deletes them too.

## Check that it's genuine

Kremvax holds your secret key, so it's worth a moment. Download
`SHA256SUMS` from the same release, and check that the file arrived
whole:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

GitHub also signs a statement of which commit each download was built
from. With the [GitHub CLI](https://cli.github.com), version 2.49 or
later (Ubuntu 26.04 comes with 2.46, which is too old):

```sh
gh attestation verify kremvax-*-linux-x86_64.tar.gz --repo dharmatech/kremvax
```

For the Flatpak, name the `.flatpak` file instead.

## Updating

Kremvax doesn't update itself, and `flatpak update` doesn't update it
either. Download the new version, then replace the programs, or install
the new `.flatpak` over the old one with the same command as before. Your
key, settings and posts are kept elsewhere, so they stay.

## Read more

- [Getting started](../README.md#the-graphical-client)
- [All documentation](README.md)
