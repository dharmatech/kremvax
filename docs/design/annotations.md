# Annotations

Date: 2026-12-24. Status: an idea, not a plan. Nothing here is built or
decided.

An annotation is a short tag that a reader puts on someone's post: "well
written", "joke", "bait and switch". Anyone could add one, and whose you
see would depend on whom you trust.

## What they could say

| Kind | Examples |
|---|---|
| Quality | well written, insightful, funny |
| Where you stand | agree, disagree with the premise |
| What sort of post it is | joke, serious |
| Topic | lisp, emacs |
| Warning | bait and switch, scam |

Quality and agreement are separate on purpose. In a theology discussion,
you could tag a post "well written" because it makes its case well, and
also "disagree with the premise". A like can't say that.

## Example: bait and switch

Suppose posts can be edited. Someone writes a nice post, collects likes,
then changes it into a crypto scam. Newcomers see the likes and think the
scam is legitimate.

An "edited" mark and the old versions let a careful reader notice. An
annotation passes that on to everyone else: a reader who saw the change
tags the post "bait and switch".

- **A thousand tags from people you don't know** change nothing. Keys are
  free, so one person could have made all of them.
- **One tag from someone you trust** is worth a warning on the post.

Until annotations exist, the answer is the one Kremvax has now: mute the
author, or don't trust them.

## Whose annotations count

The [web of trust](../web-of-trust.md) already answers this for posts and
likes. Two things may need to differ:

- **Warnings need a stricter rule than likes.** A like counts if the
  thread would show you a post by that person, and in **Show** that is
  everyone. A warning should probably count only from people you trust,
  directly or through others.
- **Say who, not only how many.** "Avery says: bait and switch" can be
  checked with Avery. A score can't. Kremvax doesn't score people today.

Later, Kremvax could notice how reliable someone's tags are. If a person
tags obvious jokes "serious", their tags could count for less. That would
stay on your computer.

## How Nostr could carry them

[NIP-32](https://github.com/nostr-protocol/nips/blob/master/32.md)
defines labels, kind 1985, for this sort of thing. An annotation might
look like this:

```json
{
  "kind": 1985,
  "content": "This was a question about Lisp until yesterday.",
  "tags": [
    ["L", "kremvax"],
    ["l", "bait-and-switch", "kremvax"],
    ["e", "<post-id>", "<relay-hint>"],
    ["p", "<post-author>", "<relay-hint>"]
  ]
}
```

- `L` names the vocabulary, and `l` is the tag itself.
- `content` can say why.
- Taking one back would be a deletion request, as for a like.
- Fetching them could work as [likes](../likes.md) do, with a limit, and a
  separate request for the people you trust so a flood can't crowd them
  out.

Nostr also has reports
([NIP-56](https://github.com/nostr-protocol/nips/blob/master/56.md),
kind 1984) with a fixed list of types, such as spam and impersonation.
Bait and switch isn't one of them.

## Open questions

1. **Fixed list or free text?** A fixed list can be counted and filtered.
   Free text lets people invent tags, but "funny" and "humor" become two.
2. **Which version of an edited post?** "Well written" may be true only of
   the text its author has since replaced. An annotation could name the
   version it was made on.
3. **Can Kremvax spot a bait and switch by itself?** It could say "most
   likes are older than the last edit". But the author chooses the date
   on an edit, and could set it earlier than the likes.
4. **False accusations.** Tags are public, and people you trust can be
   wrong or in a quarrel. Should the author be told, or be able to answer?
5. **What do tags do?** Only show, or also filter ("hide jokes") and sort?
6. **Whose vocabulary?** NIP-32 asks for a clear namespace, and to reuse
   one that fits. `kremvax` above is a placeholder.
