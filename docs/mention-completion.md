# Completing names while typing an @mention

Date: 2026-12-22. Status: built. dharmatech tried it by hand the same
day ("Feels right"), and it was built as sections 3 and 4 say. How it
works now is in [gui.md](gui.md), under "Writing mentions". The wish is
[issue #8](https://github.com/dharmatech/kremvax/issues/8), which
follows from mentions themselves
([#7](https://github.com/dharmatech/kremvax/issues/7), spec section
4.4).

## Summary

- **Typing `@` and a letter in the compose form lists the people you
  trust** whose names match, nearest first.
- **Picking one puts a chip in the text.** It reads `@nooga ✓`, and the
  text underneath is that person's `nostr:npub1…` link, so it always
  means the person you picked.
- **The rules for posting don't change,** and neither does the spec.
  `@name` typed without picking works as it does now.
- **The pop-up is ours to build.** GPUI Kit has chips and it has a
  completion menu, but not both in one text box.

## 1. What picking someone should insert

Today `@name` stays text while you write, and is looked up when you post
(`write_mentions` in `crates/kremvax-client/src/mention.rs`). Putting
`@name` in the text isn't enough for a list you pick from:

- Two people you trust can go by the same name. Picking one has to say
  which, or the post is still refused.
- A name with a space, such as Alan Kay, can't be written as an `@word`
  at all: the word ends at the space (`name_len` in `text.rs`), and is
  compared with the whole name. If they have no other name, you have to
  paste their npub.

Options:

1. **Insert `@name`.** Solves neither.
2. **Insert the link as plain text.** Names the right key, but puts 69
   characters of it in the middle of your sentence.
3. **Insert `@name`, and remember the key on the side.** What is
   remembered has to follow every edit, and posting needs a new way to
   pass it on.
4. **Insert the link, drawn as a chip** (recommended). Names the right
   key, reads well, and posting already understands the link.

If chips don't feel right in use, option 3 is the next to explore, on a
branch of its own.

## 2. What GPUI Kit offers

First read in 0.13, and checked again in 1.1.

- **Chips** ("inline tokens": `InlineToken`, `InputContent`,
  `set_tokens`, `replace_range_with_token`) work in `InputState` and
  `TextareaState`. A chip has a text, which is what `value()` returns,
  and a label, which is what is drawn. It is deleted, copied and undone
  as one piece.
- **The completion menu** (`CompletionProvider`) exists only on
  `EditorState`, the code editor, which refuses chips.
- **For a pop-up of our own:** `range_to_bounds` says where the `@` is
  drawn, and `capture_action` on a parent takes the arrow keys, Enter,
  Tab (`IndentInline`) and Escape before the text area does.
  `Textarea::on_token_hover` can drive a chip's tooltip.

## 3. Proposal

1. **The pop-up.** Typing `@` and a letter lists the people you trust,
   directly or through others, nearest first. The letters can start any
   word of their display name or name, so `@kay` finds Alan Kay. Each
   row has the name, ✓, "via gavr" for trust through others, and the
   short npub, which tells two people with one name apart. Nothing pops
   up in code, in a quote, or in an email address.
2. **Keys.** Up and Down choose, Enter or Tab picks, Escape closes it
   until the next `@`. Clicking picks too. Ctrl+Enter still posts.
3. **The chip.** Every `nostr:` mention in the text is drawn as a chip,
   however it got there: picked, pasted, or in the quote of a reply,
   which shows raw keys today. It says what the mention will say in the
   post, with the same tooltip. Chips are worked out from the text after
   each change (`text::mentions`), not kept separately, so letters typed
   against one, which break the link, turn it back into the raw link.
4. **Typing without picking** works as it does now: `@nooga` is looked
   up when you post.
5. **In the library:** the list of people who can be mentioned by name,
   and finding the `@word` being typed, so that another client can use
   them.

Someone you have just trusted is listed once a sync has fetched their
profile, as `@name` works now.

## 4. Decisions

Agreed 2026-12-22, to be checked by using it:

1. **A bare `@`:** wait for a letter (recommended), or list the people
   nearest you at once. **Agreed:** wait, so that `@` and Enter at the
   end of a line doesn't pick someone by accident.
2. **Mentions in a quote,** which tell nobody: chips that look the same
   as others (recommended), or different. **Agreed:** the same, as in a
   post you read.
3. **Two chips for two people called nooga** look the same: the tooltip
   tells them apart (recommended), or the chip shows the short npub too.
   **Agreed:** the tooltip, as in a post you read.

## 5. What the prototype showed

It changed the compose form and added two functions to `mention.rs`. It
was driven by screenshots against a local relay, with eight test people,
two of them called nooga. That was on GPUI Kit 0.13; the list and the
chips work on 1.1 too.

These worked: picking with the arrow keys and Enter, with Tab, and with
the mouse; picking the second nooga, which told that one and not the
other; `@kay` for Alan Kay; "via gavr"; deleting, undoing, copying and
pasting a chip; no pop-up in code or in an email address; Escape; and
chips in the quote of a reply.

It fell short of the proposal in ways the real thing had to fix:

- It lists people at a bare `@`, before the first letter.
- Chips have no tooltip.
- The list stops at six people, and doesn't scroll.
- Undoing a pick takes two steps: the space added after the chip, then
  the chip.
- A quoted mention of someone you don't trust stays a raw link, because
  it only knows the names of people you trust.

Not tried: Ctrl+Enter while the list is open, typing `@` in a quote, a
pop-up at the bottom edge of the window, and the dark theme.

## 6. The second round, and building it

2026-12-22, on GPUI Kit 1.1. All of the above was fixed or tried by
screenshot, then dharmatech tried it by hand on the desktop, and said to
build it. Chips stay, so option 3 of section 1 wasn't explored.

Settled along the way:

- **Only typing opens the list.** Moving the caret into an `@word`
  doesn't, so the arrow keys still move through the text. Clicking
  elsewhere closes the list.
- **A pick adds a space after the chip,** unless a space follows (the
  caret then skips it) or punctuation does. The pick and its space are
  one step to undo, which brings the list back. Typing a comma after a
  pick leaves `@nooga ✓ ,`.
- **Whoever a link names is looked up,** so a quoted mention of someone
  you don't trust is a chip too, without the ✓.
- **Inline code counts as code** before its closing backtick is typed.
- **Six people show at a time,** with a scrollbar. The list goes above
  the line near the bottom of the window.
- **A word of a name can go on past punctuation:** `@spärck-j` finds
  Karen Spärck-Jones.

The walkthrough is
[2026-12-22-mention-completion.md](walkthroughs/2026-12-22-mention-completion.md).
Neither the proposal nor the choice was posted on the issue.
