# JSON for the next three features of kremvax.el

Date: 2026-12-24. Status: built as decided, with all eight decisions taken
as recommended.

The [Emacs client](https://github.com/dharmatech/kremvax.el) is about to
get three things the GUI already has: folding older quotes, a tree view of
a thread, and completing names after `@`. It draws what `kremvax --json`
prints and copies no rules, so the [JSON](../json-output.md) has to give it
more first. This is one Kremvax release, 0.1.0-alpha.21. The
reference for what was built is [json-output.md](../json-output.md).

## The proposal

| Addition | What it is for | Feature name |
|---|---|---|
| `older_quotes` in each post of `show` | Folding older quotes | `older_quotes` |
| `show POST --peek`, and `mark-read POST...` | Reading one post at a time | `read_marks` |
| `excerpt` and `new_subject` in each post of `show` | A post's line in the tree | `excerpts` |
| `mentionable` | Completing names | `mentionable` |
| `new_posts` in `sync` | Saying how many posts there are to read | `new_posts` |

The feature names go in `kremvax version`, as for earlier additions.

All the output here is a prototype's, on a private relay.

**Older quotes.** For a post by nooga, three replies deep, `show` gives:

```json
"older_quotes": [{ "start": 34, "end": 309 }]
```

Replacing that part of the body with a button leaves:

```text
Don Knuth wrote:
> Alan Kay wrote: [Show older quotes]
>
> Mine printed on paper. Ask @nobody about the noise.

Paper never crashed, @Alan Kay!
```

**The tree.** Every line comes from `excerpt`, `new_subject` and fields
that `show` already has:

```text
   Grace Hopper         Mine was a VT220, amber, borrowed from work. It weighe…
 ●   Alan Kay ✓         An ADM-3A. The arrow keys were on h j k l, and that is…
 ●     Don Knuth ✓      Mine printed on paper. Ask @nobody about the noise.
 ●       nooga ✓        Paper never crashed, @Alan Kay!
 ●     Don Knuth ✓      Why vi moves with hjkl · That deserves a thread of its…
```

**Names.** One of the people in `mentionable`, where `PERSON` is the usual
object, with how they stand with you:

```json
{ "person": PERSON, "names": ["Alan Kay", "alankay"], "write": "@alankay" }
```

**Sync.** Five replies and two changed profiles arrived. `new` counts all
seven, and `new_posts` is 5.

## Decisions

Decided 2026-12-24: all eight as recommended.

1. **How `show` gives the older quotes.**
   - a. As places in the body, `start` and `end`, as it gives mentions. If
     the line before says whose words they are, the place starts at the
     end of that line, so the button goes where the GUI has it.
   - b. As a second body, already folded. The places of the mentions
     wouldn't fit it, and opening a quote needs the first body anyway.

   Recommendation: a.
   **Decided:** places in the body.

2. **How to read without marking the whole thread read.**
   - a. `show POST --peek` marks nothing, as `likes --peek` does, and
     `mark-read POST...` marks exactly the posts you name, one or many.
     Plain `show` stays as it is.
   - b. `show --json` stops marking anything. In kremvax.el 0.1.0-alpha11,
     nothing would ever be read again.

   Recommendation: a.
   **Decided:** `--peek` and `mark-read`.

3. **Whether `excerpt` and `new_subject` are always in `show`.**
   - a. Always.
   - b. Only with an option, such as `show --tree`.

   Recommendation: a. With the older quotes, they add 13% to the output of
   a very big thread. `new_subject` also replaces a rule that kremvax.el
   has to work out for itself today.
   **Decided:** always.

4. **One rule for excerpts.** `likes` already has an `excerpt`, made by
   almost the same rule as the GUI's tree.
   - a. One rule for both, the tree's. In `likes`, the `*` of `*emphasis*`
     and the backticks of code go away. Its excerpts stay as short as now.
   - b. Leave `likes` alone, and keep two rules under one name.

   Recommendation: a.
   **Decided:** one rule.

5. **Where the names come from.**
   - a. A new command, `mentionable`: everyone you can mention by name,
     the nearest first. Emacs reads it once for each draft and matches the
     letters itself.
   - b. More fields in `trusted`. That also lists people who have no name,
     and splits those you trust yourself from the rest.
   - c. `mentionable LETTERS`, which matches as the GUI does, but runs
     Kremvax at every key.

   Recommendation: a. People set up completion in Emacs to their own
   taste, and it should work the same here.
   **Decided:** `mentionable`.

6. **What to write for someone whose `@name` isn't enough,** because two
   people share it or it has a space.
   - a. `write` is `@name` where that finds this person and nobody else,
     and otherwise their `nostr:npub1…` link.
   - b. `write` is always the link, as in the GUI, which draws it as a
     chip. Emacs would have to hide 69 characters in every draft.

   Recommendation: a. The cost: `@name` is looked up when you post. If
   someone nearer to you took the same name while you were writing, it
   would find them.
   **Decided:** `@name`, or else the link.

7. **What `new_posts` is.**
   - a. A number: the posts this sync brought that are unread in the groups
     you follow, plus new replies to you and mentions of you anywhere. Your
     mutes and the reading mode apply.
   - b. The ids of those posts. A first sync can bring thousands.
   - c. A number for each group.

   Recommendation: a. It is what the message in Emacs needs, and c can be
   added later.
   **Decided:** a number.

8. **What people see without `--json`.**
   - a. `--peek`, `mark-read` and `mentionable` work there too, and `sync`
     ends with `5 new posts to read.` `show` still prints every quote in
     full.
   - b. As a, and `show` folds older quotes unless you give `--all`.
   - c. Nothing new.

   Recommendation: a. In a terminal there is no button to open a quote
   with.
   **Decided:** the commands and the count, with quotes in full.

## What it costs

Release builds. The big home has 12,000 posts and 1,499 people trusted; its
thread has 998 posts, most of them quoting several others.

| | Small home, 5 posts | Big home |
|---|---|---|
| `show`, alpha.20 | 4 ms, 5 KiB | 572 ms, 2,308 KiB |
| `show --peek` | 4 ms, 6 KiB | 662 ms, 2,607 KiB |
| `mark-read`, one post | 3 ms | 3 ms |
| `mentionable` | 3 ms, 1 KiB | 301 ms, 778 KiB |
| Counting `new_posts` | not measured | 1.1 s, in a sync of 19 s |

These are the prototype's times. What was built takes the same for the
commands, and its count is too quick to see in a sync of 14 s.

## What doesn't break

kremvax.el 0.1.0-alpha11 ignores fields it doesn't know. I ran it on
alpha.20 and on what was built, with the same posts: the groups, a thread,
a sync and Replies to you came out identical. So did every field that
`show` had before.

## Left out

- **The lines that join the tree** (`├─`). `depth` is enough to draw them.
- **Marking a post unread.** None of the three features needs it.
- **Whether an `@` is in code or in a quote,** where it mentions nobody.
  Offering a name there does no harm.

## Work

- **kremvax-client:** the places of older quotes, beside `markdown_folded`,
  with a test that both fold the same quotes. `snippet` and `new_subject`
  move here from the GUI, which then uses them from here. What to write for
  each person, and the count in `sync`.
- **kremvax-cli:** the options, commands and fields, with tests of the
  program itself.
- **Documents:** `json-output.md`, `gui.md`, the help text, and a dated
  walkthrough.
- A hand-over note for kremvax.el, with a real sample of each addition.

Settled while building:

- `mark-read` also marks posts from people you muted or don't know, which
  `show` leaves alone. If one of the ids isn't a post, it marks none.
- `excerpt` has at most 240 characters, and 120 in `likes`. It is null for
  a deleted post.
- `new_subject` leaves out the old subject in `(was: …)`, as the GUI does.
