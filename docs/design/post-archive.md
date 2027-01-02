# An archive of the posts

Date: 2027-01-02. Status: `kremvax export` is built, not released yet.
Nothing has been published.

Kremvax's posts live on two public relays. An archive that anyone can download
lets people seed a new client, fill a relay, or keep a copy, so that the
network doesn't depend on those two. A read-only website can be made from the
same posts.

[The command-line tool](../using/command-line.md#export-the-posts) says how to
use it.

## The format

One signed Nostr event to a line, as JSON (JSONL). strfry, nak and nostream
read and write this already. No NIP defines it, and we don't add anything of
our own.

An event is written exactly as it was signed. In each file the oldest comes
first, and of the same second the one with the lowest id, so the same posts
always give the same bytes.

## Two layouts

**One file** has everything. It is for handing to someone, or loading into a
relay.

**A folder** is for publishing. It has a folder level for each part of a
group's name, and a file for each month:

```text
people.jsonl
comp/lang/lisp/2026-12.jsonl
comp/lang/lisp/2027-01.jsonl
nostr/apps/kremvax/2027-01.jsonl
```

- The month is that of the event's own date, in UTC.
- Likes and deletion requests are in the folder of their post's group, by their
  own date, so old months seldom change. A request that names posts in several
  groups is with the first.
- Profiles and trust lists are in `people.jsonl`.
- A part of a group's name has no dot, so no file can be taken for a group.
- Joined, the files have the same lines as the one file.

Why both? Measured with 50,000 made-up posts and 45,000 likes, in 200 groups
over a year:

| Layout | Files | On disk | Largest file | After one more hour (20 posts) |
|---|---|---|---|---|
| One file | 1 | 94 MB | 99 MB | the whole file changes |
| **A folder, by group and month** | 1,922 | 98 MB | 0.4 MB | 18 files change |
| A file for each post or like | 95,065 | 377 MB | 5 KB | 38 files change |

GitHub refuses files over 100 MiB, which the one file nearly is.

## What goes in

- The posts of every group stored here, followed or not, if their thread is
  stored too. Those that are muted, or that the reading mode hides, only with
  `--all`.
- The first post of a thread, though the reading mode hides its author, when an
  answer to it goes in. Without it, nobody could read the answer.
- The likes `show` counts, one for each person and post. `--all` adds those of
  people who are muted or hidden. Emoji reactions never go in, as Kremvax
  doesn't show them.
- The newest profile and trust list of each author, and the profiles of those
  who are mentioned or like something.
- Requests to delete what would have gone in otherwise. The deleted post stays
  out.

Three kinds never go in: what is still in the outbox, since it isn't public
yet; what only its author may pass on (NIP-70); and what has expired (NIP-40).
Something that expires later goes in until then.

## What it proves

**Who wrote each post.** Everyone can check the signatures, whoever gave them
the archive.

It doesn't prove:

- **That it is complete.** It has what one computer fetched, less what its user
  chose not to see.
- **That it is free of spam.** That depends on the reading mode it was made
  with.
- **When a post was written.** Its author's program sets the date.

## Worth knowing

- **Answers to a deleted first post** are in the archive, and Kremvax can't show
  them to someone who never had that post. It is the same on a relay that
  honors the deletion.
- **Who is missing can be seen.** Comparing an archive with a relay shows whose
  posts were left out, and so hints at mutes. To publish one, use an identity
  made for that.
- **Git remembers.** A deleted post leaves the files at the next export, and
  stays in the history of a repository. That has to be settled before anything
  is published.
- **Windows** can't have folders named `con`, `aux` or `nul`, so a group with
  such a part in its name can't be copied there.

## Loading it

- **Into a relay:** with the relay's own program, such as `strfry import`.
- **Into Kremvax:** there is no import command yet. Start [a local relay with
  the archive](../using/practice.md#posts-from-an-archive) and sync from it.

## Next

1. The website, made from the same posts, on one computer.
2. A note to the group, before anything is published.
3. Publishing the folder, with an update every hour.
4. `kremvax import`.

Related: [Backup relays](backup-relays.md).
