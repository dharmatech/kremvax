# Kremvax as a Flatpak

**This is experimental.** The Flatpak is a way to try Kremvax's graphical
client on Linux. For everyday use, get [the archive](README.md)
instead: it's the full Kremvax, and the recommended way to run it.

## What you don't get

- **The command-line tool.** The Flatpak has only the graphical client.
- **The Emacs client.** [It](https://github.com/dharmatech/kremvax.el)
  needs the command-line tool.
- **Anything shared with another Kremvax.** The Flatpak keeps its own
  key, settings and posts, so it doesn't know about a Kremvax you already
  have on this computer.

It may also behave differently here and there, because it runs in a
sandbox: it can use the network, but it can't see your files. If
something is off, please
[say so](https://github.com/dharmatech/kremvax/issues), and mention that
it's the Flatpak.

## Install it

Get `kremvax-VERSION-linux-x86_64.flatpak` from the
[releases page](https://github.com/dharmatech/kremvax/releases), then:

```sh
flatpak install --user ./kremvax-*-linux-x86_64.flatpak
flatpak run io.github.dharmatech.kremvax
```

The first time, Flatpak may offer to add Flathub and download a runtime
from there, a few hundred megabytes that other Flatpaks share. Kremvax is
also in your applications menu, perhaps only after you log in again.

You can [check that it's genuine](README.md#check-that-its-genuine)
as you would the archive, naming the `.flatpak` file.

## Use a key you have

Choose **Use a key I already have** on the first screen, then paste it or
choose the file that holds it. Kremvax gets to see only the file you
choose.

It keeps its copy, with everything else, in
`~/.var/app/io.github.dharmatech.kremvax/`.

## Update it

It doesn't update itself, and `flatpak update` doesn't update it either.
Install the new `.flatpak` over the old one, with the same command as
before. Your key, settings and posts stay.

## Move to the full Kremvax

When you want the rest, take your key, settings and posts along:

1. Install [the archive](README.md), the same version as the
   Flatpak or a newer one, but don't start it yet.
2. Close the Flatpak's window, then copy its files. This copies nothing
   if you already have a Kremvax there, so it can't replace another key:

   ```sh
   app=~/.var/app/io.github.dharmatech.kremvax
   if [ -e ~/.config/kremvax ] || [ -e ~/.local/share/kremvax ]; then
     echo "There is a Kremvax here already. Nothing was copied."
   else
     mkdir -p ~/.config ~/.local/share
     cp -r $app/config/kremvax ~/.config/
     cp -r $app/data/kremvax ~/.local/share/
   fi
   ```

3. Start `kremvax-gui`, and check that you're still you: your name is at
   the top, and your groups are on the left.

## Remove it

```sh
flatpak uninstall --user io.github.dharmatech.kremvax
```

That leaves your key and the rest in place. Adding `--delete-data`
deletes them too, so make sure first that you have moved or don't need
them.

## Read more

- [Installing Kremvax](README.md)
- [Getting started](../../README.md#the-graphical-client)
- [All documentation](../README.md)
