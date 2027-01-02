# Practice on a private relay

Posting to a public relay publishes your post to anyone, so to try
Kremvax privately, run a relay on your own machine. This one is
rust-nostr's; it keeps everything in memory until you stop it:

```sh
cargo run -p kremvax-client --example local-relay 7777
```

The commands on this page run in the folder with Kremvax's source;
[Building from source](../installing/from-source.md) says how to get it,
and what it needs.

Leave the relay running. In another terminal, start the graphical client
with a separate identity:

```sh
kremvax-gui --home /tmp/alice
```

On its first screen, remove the public relays and add
`ws://127.0.0.1:7777`.

The examples below refuse any relay that isn't on your machine: never
point simulated spam at a public relay.

## Posts from an archive

The relay can start with the posts that [`kremvax
export`](command-line.md#export-the-posts) wrote, a file or a folder:

```sh
cargo run -p kremvax-client --example local-relay 7777 kremvax.jsonl
```

It checks each post, and says how many it loaded. It never changes the
archive. Then `kremvax browse --scan` lists the groups in it, and a sync
fetches those you follow.

## Sample groups

To try Browse without public relays, fill the local relay with sample
groups (it refuses any relay that isn't on your machine):

```sh
cargo run -p kremvax-client --example sample-groups ws://127.0.0.1:7777
```

For the fuller sample in the [screenshot](graphical-client.md), about
twenty groups in the classic hierarchies and a long thread in
`comp.lang.lisp`, run `sample-showcase` the same way. It prints the keys
of two people to trust, so the trust marks show:

```sh
cargo run -p kremvax-client --example sample-showcase ws://127.0.0.1:7777
```

## Old threads

To see how Kremvax goes back in a group, `sample-old-threads` makes 230
threads in `comp.lang.smalltalk`, over the last 15 months, and a group that
has been quiet for five months, `rec.music.bach`:

```sh
cargo run -p kremvax-client --example sample-old-threads ws://127.0.0.1:7777
```

## A spammer

To see muting at work, let a made-up spammer loose on the same local
relay. It starts threads in several groups and replies to the threads
already there, then prints how to mute it:

```sh
cargo run -p kremvax-client --example sample-bad-actors -- spammer ws://127.0.0.1:7777
```

## An impersonator

To see trust at work, let a made-up impersonator copy a real person's
profile, name and all. It copies whoever wrote the most posts on the
relay (or the person named with `--copy NAME`), replies in their busiest
thread asking to be trusted in their place, and starts a thread saying
the same:

```sh
cargo run -p kremvax-client --example sample-bad-actors -- impersonator ws://127.0.0.1:7777
```

Both of them now have the same name and profile; trust the real one by
their `npub`, which the example prints, and only their posts are marked.

## A chain of trust, and a bad vouch

Two more scenarios show trust spreading. Each starts a thread of its
own in `test.kremvax` and prints what to do next:

```sh
cargo run -p kremvax-client --example sample-bad-actors -- chain ws://127.0.0.1:7777
cargo run -p kremvax-client --example sample-bad-actors -- bad-vouch ws://127.0.0.1:7777
```

In the chain, Avery trusts Blake, Blake trusts Casey and Casey trusts
Drew. Trust Avery, and the trust depth decides who else is marked. In
the bad vouch, Frankie vouches for Gale and for Rex, a troll whose own
list vouches for two sock puppets. Trust Frankie, and Rex is marked
"via Frankie"; don't trust Rex, and Rex and the puppets lose the mark
while Gale keeps it.

## A flood of strangers

The flood shows reading modes: a thousand new keys each post once, 700
of them starting threads in `test.kremvax` and the rest replying in the
threads already on the relay. Nova, a newcomer, asks a question there
that the flood piles into, and Frankie (the same Frankie as in the bad
vouch: the people in these scenarios keep their keys) answers:

```sh
cargo run -p kremvax-client --example sample-bad-actors -- flood ws://127.0.0.1:7777
```

Trust Frankie and sync, then switch the reading mode. Collapse turns
each run of the flood into one line and moves its threads to the end;
Hide leaves only Frankie, Nova and the people Frankie vouches for. Nova
stays in both, because Frankie answered them.

## Read more

- [Web of trust](../web-of-trust.md): how trust spreads, and what the
  reading modes show
- [The graphical client](graphical-client.md)
- [All documentation](../README.md)
