# Seeing a thread as a tree

Date: 2026-12-23. Status: layout B is built, on the branch
`proto/thread-tree`. dharmatech tried it by hand the same day ("I like
it"). How it works now is in [gui.md](gui.md), under "The tree".

## Summary

- **A thread can be read in two ways,** with a switch in its header: all
  its posts, one after another, or a tree with one line for each post
  over the one you are reading.
- **The tree is for finding your way:** who answers whom, who took part,
  and what is new, without scrolling through everything.
- **It is not a replacement.** For a thread of short posts, seeing them
  all at once is better.

## 1. The wish

Many Usenet and email clients list a thread's posts one to a line,
indented under what they answer. You see the shape of a discussion at a
glance, and can go straight to what someone in particular said. Kremvax
showed every post in full, as Reddit and Hacker News do, so a long thread
meant a lot of scrolling.

The choice belongs beside the thread, not in Settings: which way is better
depends on the thread.

## 2. Three layouts

- **A. The tree above all the posts.** Clicking a line scrolls to that
  post. The smallest change to how you read. Not built.
- **B. The tree above one post,** in the right-hand column. The classic
  layout. Built first, because it answers the real question: is it good to
  read one post at a time?
- **C. The tree in the middle column,** under its thread in the thread
  list, with one post on the right. Uses the space best, and changes the
  most. Not built.

A could be a third position on the switch, if reading one post at a time
turns out to hide too much of the discussion around it. C is worth trying
if the right-hand column feels cramped.

## 3. What a line shows

- **The start of what the author wrote.** Replies keep the subject, so a
  column of subjects would say the same thing on every line. Most replies
  begin with `NAME wrote:` and a quote, so both are skipped.
- **The subject only where it changes,** compared with the post it
  answers, and without the `(was: …)` after it.
- Who wrote it, in their color, with the mark for trust; the date; and a
  dot while it is new.

## 4. Left for later

- **Quotes pile up.** Reply quotes the whole post, with the quotes in it.
  Several replies deep, the new words are below a screen of old ones. That
  is so among all the posts too, but it stands out when you read one at a
  time. Older quotes could be folded when reading, or left out when
  replying.
- **Reply covers the tree.** The form takes the whole right-hand column.
  Keeping the tree, or the post, in view is
  [issue #5](https://github.com/dharmatech/kremvax/issues/5).
- **Folding a branch** of the tree.
- **More keys,** such as one for the next new post.
