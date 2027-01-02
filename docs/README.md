# Kremvax documentation

Short pages that link to each other. Start with whatever interests you.

## Using Kremvax

- [Installing](installing/README.md): download it for Linux, or
  [build it from source](installing/from-source.md)
  ([experimental Flatpak](installing/flatpak.md))
- [Getting started](using/README.md): your first start, with a new key or
  one you have
- [The graphical client](using/graphical-client.md): a tour of the
  screens
- [Formatting in posts](using/formatting.md): which Markdown works
- [The command-line tool](using/command-line.md)
- [Practice on a private relay](using/practice.md), with sample groups
  and made-up spammers
- [Web of trust](web-of-trust.md): whose posts you see, with no
  moderators
- [Default relays](default-relays.md): where a new identity's posts go,
  and how we choose
- [Kremvax on a Mac](macos.md)
- [Walkthroughs](walkthroughs/README.md): step-by-step sessions, each
  written for the version of its day

## Building on Kremvax

- [The protocol](spec.md): the Nostr events Kremvax writes and reads
- [JSON output](json-output.md): use the command-line tool from another
  program, as the [Emacs client](https://github.com/dharmatech/kremvax.el)
  does
- [Working on the code](developing.md): where things live, and how to
  build and test them
- [Inside the graphical client](gui.md)

## Design notes

Why things are the way they are. Each is dated, and may describe plans
that have since changed.

- [Groups, discovery and spam defense](phase-3-design.md)
- [Keys and signers](key-handling.md)
- [Likes](likes.md)
- [Completing @mentions](mention-completion.md)
- [Seeing a thread as a tree](thread-tree.md)
- [The latest posts in one list](latest-posts.md)
- [One person's posts](person-posts.md)
- [Links from one post to another](post-links.md)
- [Groups with a dot](design/dotted-groups.md): why Browse leaves out
  one-word groups such as `asknostr`
- [JSON for the next three features of the Emacs
  client](design/json-for-emacs.md)
- [What Kremvax asks of relays](design/relay-traffic.md): how much, what
  it grows with, and what could be better
  ([what we measured](design/relay-traffic-measured.md))
- [Asking relays for less](design/relay-plan.md): every idea for it, one
  line each, in order ([why that order](design/relay-ranking.md), and [what
  relays accept](design/relay-limits.md))
- [The short check](design/short-check.md): a sync that costs next to
  nothing when nothing is new, and a whole one once a day
- [Backup relays](design/backup-relays.md): seeing where posts are, and
  keeping more copies
- [An archive of the posts](design/post-archive.md): what `kremvax export`
  writes, and what it proves
- [Testing against real relays](relay-testing.md)
- Early experiments: [the protocol](spike-protocol.md) and [the GUI
  framework](spike-gui.md)

### Ideas for later

Speculative notes. Nothing in them is decided.

- [Annotations](design/annotations.md): tagging posts "well written",
  "joke" or "bait and switch", weighed by whom you trust
