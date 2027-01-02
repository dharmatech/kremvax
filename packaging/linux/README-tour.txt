Kremvax @VERSION@: programs for the tour, for Linux (x86_64)

You need these only for the guided tour of Kremvax's Emacs client:
https://github.com/dharmatech/kremvax.el

  local-relay        runs a relay on your own machine. Posts are kept in
                     memory, and are gone when it stops. It can start with
                     the posts in a file that `kremvax export` wrote.
  sample-showcase    fills it with made-up people and posts.
  sample-bad-actors  adds trouble: a flood of strangers, someone who
                     copies a trusted person's name, and more.

Run them here, as in ./local-relay. Each explains itself with --help.

The sample programs refuse any relay that isn't on this machine, so
nothing they make goes to a public relay.

They need glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36, or
newer).

Kremvax itself is a separate download:
https://github.com/dharmatech/kremvax/releases

LICENSE-MIT and LICENSE-APACHE are Kremvax's own licenses, and
THIRD-PARTY-LICENSES.txt is for the libraries built in.
