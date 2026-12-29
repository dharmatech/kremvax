# Groups with a dot

Date: 2026-12-29. Status: decided and built, after a trial by hand.

Browse shows only groups with a dot in the name, such as
`comp.lang.lisp`. One-word groups, such as `asknostr`, are the hashtags of
other Nostr clients, and are left out. This replaces decision 9 of the
[Phase 3 design](../phase-3-design.md), which listed them in a folded
**Other clients** section.

## What went wrong

A group counted as Kremvax's if any post in it had exactly our `t` tags:
one for the group and one for each name above it. For `comp.lang.lisp`
that is three tags, which nobody writes by accident. For a one-word group
it is one tag, the word itself.

An Amethyst post in `siamstr` whose only hashtag is `#siamstr` has that
tag too. So `siamstr` and `bitpals` turned up in Browse among the Kremvax
groups. Each one also made every full scan ask the relays for 90 days of
comments with that hashtag.

## What we do instead

- **Browse** lists names with a dot. A top-level name, such as `nostr`, is
  a heading for the groups under it. What other clients post to `#nostr`
  isn't shown or counted there.
- **New threads** need a name with a dot. `kremvax post emacs` says so,
  and suggests a name such as `comp.editors.emacs`.
- **Following a one-word group** still works, by typing its name. You can
  read it, reply in it, and sync it. It stays out of Browse, even after
  you reply there.
- **A full scan** still receives one-word posts, because relays can't be
  asked for dotted names only. It drops them, unless you follow the group.
- **For names with a dot,** the check of the `t` tags stays as it was.

The post format doesn't change, and nothing already stored is deleted.

## Why

On Nostr, a one-word name is a hashtag everyone shares. Names with a dot
are in effect our own space: neither the relay survey of 2026-12-14 nor the
author's own store had one from another client. The rule can be
explained in a sentence, and it needs no guess about who wrote a post.

The store had 55 posts in one-word groups. None was a reply or a like from
Kremvax, and the author followed none of the groups.

Usenet has a precedent. RFC 1849 ("Son of 1036") reserved newsgroup names
of one component for use within a single host. The current standard,
RFC 5536, allows them.

**The cost:** you can no longer stumble on a community like `asknostr` in
Browse. You have to know its name.

## What else we considered

| Option | Why not |
|---|---|
| **Ask for a subject line** in one-word groups before counting them as ours | It would sort today's posts correctly, but it is still a guess. Kremvax's own replies to other clients' posts normally have no subject. |
| **Mark Kremvax posts** with an app name, a format version or a label | Old posts have no mark, so the old rule would have to stay as well. Anyone can copy a mark, and it could shut out other apps that write compatible posts. |
| **An event kind of our own** | Other Nostr clients could no longer read or answer our posts. |
| **A checkbox** to show one-word groups | A setting to maintain in three clients. It is easy to add later if someone asks, and hard to take away. |

## When to look again

A full scan takes at most 2,000 posts from each relay, from the last 30
days. The author's store had 47 from that window. If scans ever fill up
with posts they then drop, a mark is worth another look: with a NIP-32
label, one query would find every post that carries it.
