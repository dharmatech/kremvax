# Links from one post to another

Date: 2026-12-29. Status: built. dharmatech tried it by hand the same day
("Feels right"). How it works now is in [gui.md](gui.md), under "Links to
posts", and in spec section 4.4.

## Summary

- **A post can link to another.** Copy link, in a post's ⋯ menu, gives a
  `nostr:nevent1…` link to paste into a post. That is Nostr's own way to
  refer to a post (NIP-21, NIP-27), and spec section 4.4 already had it.
- **A link shows the reader's own copy of the post:** `↗ Macros · Alan
  Kay ✓, 2026-12-23`, and over it how the post starts. The words around a
  link can't disguise where it goes.
- **A click opens the post in its thread, marked,** and Back returns.
- **A post that isn't stored here is never downloaded by itself.** The link
  says `⇣ a post you don't have yet`, and a click offers Download in the
  notice strip.

## Decisions

1. **No embedded quotes for now** (dharmatech, 2026-12-29). They would use
   the same links, so nothing written now is lost if they come later.
2. **Ask before a download** (dharmatech, 2026-12-29). Kremvax is local
   first: a click is instant, and the reader waits only when they chose
   to. The request also tells the relays what they are reading. A setting
   to always download may come later.
3. **Only the user's own relays are asked.** A link can name relays, but
   whoever wrote it could name one of theirs, to learn the addresses of
   those who follow it. Some posts won't be found because of this.
4. **A download brings the whole thread,** as a post is always shown in
   its thread: its first post, the replies, what was deleted, and the
   authors' names. Not the likes. It opens when it arrives, unless the
   reader has gone to another thread or is writing; then a notice says it
   is here.
5. **The author of a post linked to isn't told.** The link adds a `q` tag,
   as NIP-22 says, and no `p` tag. Quoting with `>` tells nobody either,
   and a mention still can.
6. **Back goes through every thread opened,** by a link or by a click in a
   list, up to 50, and finds each as it was left: the place, the opened
   quotes, the chosen post. Alt+Left, Cmd+[ on a Mac, and a mouse's back
   button do the same. It does nothing while a draft is open.
7. **A link to a post the reading mode hides shows it.** Following the link
   is asking for it.

## Not done yet

- The command-line tool and its JSON show the raw link in a post's text,
  and `↗ a post` for it in an `excerpt`.
- A missing post's link is told apart by its words and arrow only: GPUI Kit
  1.1 can't color one link differently from the others.
- Opening another thread while writing still loses the draft
  ([#6](https://github.com/dharmatech/kremvax/issues/6)), so a link is best
  copied before pressing Reply. That is to be fixed next.
