# Web of trust

Anyone can post to a Kremvax group, and nobody moderates it. Instead,
you say whom you trust, the people they trust count too, and you choose
how much to see of everyone else.

![A thread where Guy Steele is marked "trusted" and Mara Lindqvist is
marked "trusted via Guy Steele"](images/trust-marks.png)

## Trusting someone

In the graphical client, open the **⋯** menu on one of their posts and
choose **Trust**, or paste their `npub` in Settings. On the command line:

```sh
kremvax trust npub1...
```

Trust goes by key, not by name. Someone who copies a trusted person's
name and picture doesn't get the mark: their posts say **not the NAME
you trust**.

## How trust spreads

Your trust list is public, and so is everyone else's. Kremvax follows
the lists outward from you. Say you trust Avery, Avery trusts Blake, and
Blake trusts Casey:

```
Avery ✓
Blake ✓ via Avery
Casey ✓ via Avery → Blake
```

The mark always says how trust reached someone, so you can trace a bad
vouch to whoever made it.

The **trust depth** is how far this goes:

| Depth | Who is trusted |
|---|---|
| 1 | the people you trust |
| 2 (the default) | and the people they trust |
| 3 (the most) | and the people those trust |

Change it in Settings, or with `kremvax trust-depth 3`.

## When a vouch goes wrong

Choose **Don't trust** in the **⋯** menu, or run `kremvax distrust`. It
outweighs everyone else's vouch for that person. Their own trust list
stops counting for you too, so anyone trusted only through them loses the
mark. This stays on your computer and is never published.

Muting someone hides their posts, and also stops their list counting.

## People you don't know

The switch above the thread list decides what you see of everyone else:

- **Show** (the default): everything.
- **Collapse**: each run of their posts becomes one line you can open.
- **Hide**: their posts are left out, and counted.

Collapse and Hide also move the threads they start behind a line at the
end of the list.

A newcomer isn't shut out. When you or someone you trust replies to them,
their posts in that thread are shown. Someone with a thousand new keys is
still a thousand people you don't know.

On the command line, this is `kremvax reading-mode`.

## Why not use the follow list you already have?

Following someone means you want to read them. Trusting them in Kremvax
means you vouch for them to others. Kremvax keeps the two apart, and never
changes your follow list.

We also measured it. In December 2026 we took a few people who post on
nos.lol and followed their follow lists two hops out. That took 18 to
103 MB of lists, and recognized between 28% and 61% of the people who
were posting ([the survey](phase-3-design.md#1-what-the-survey-found),
finding 9).

The cost is that you start with an empty list. Swap `npub`s with a few
people you know, and it grows from there.

## What it doesn't do

- It doesn't score people. Someone is trusted, by a path you can see, or
  not.
- It doesn't read follow lists or mute lists from other clients.
- It finds trust lists only on the relays in your Kremvax settings.
- It doesn't merge lists. If you use one key on two computers, a change
  on either one publishes that computer's whole list in place of the
  other's.

## Read more

- [The trust list as a Nostr event](spec.md#48-trust-list), for other
  clients that want to read or write it
- [Try it against made-up trolls](../README.md#the-graphical-client), on
  a relay on your own computer
- [Why it was designed this way](phase-3-design.md#8-the-trust-roadmap-2026-12-15)
- [All documentation](README.md)
