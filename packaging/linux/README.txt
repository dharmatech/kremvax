Kremvax @VERSION@ for Linux (x86_64)

This is an alpha: expect rough edges.

  kremvax-gui   the graphical client. Run ./kremvax-gui here.
  kremvax       the command-line tool, which the Emacs client uses too.
                ./kremvax help lists its commands.

To run them from anywhere, copy them to a folder on your PATH:

  install -Dm755 -t ~/.local/bin kremvax kremvax-gui

They need glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36, or
newer). kremvax-gui also needs a graphics driver and these libraries,
which most desktops have:

  Ubuntu, Debian:  sudo apt install libxkbcommon-x11-0
  Fedora:          sudo dnf install libxkbcommon-x11

Kremvax doesn't update itself. New versions and the documentation are at
https://github.com/dharmatech/kremvax

LICENSE-MIT and LICENSE-APACHE are Kremvax's own licenses. OFL.txt is for
the Noto Sans fonts, and THIRD-PARTY-LICENSES.txt for the libraries
built in.
