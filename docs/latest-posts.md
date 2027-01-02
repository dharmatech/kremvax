# The latest posts in one list

Date: 2027-01-01. Status: in alpha.29. dharmatech agreed to the design from a
sketch, and tried it by hand the same day ("It feels good, very intuitive").
How it works now is in [gui.md](gui.md), under "Latest posts".

## Summary

- **Latest posts** lists what other people wrote in all the groups you
  subscribe to, newest first: posts, not threads.
- **A click shows that post alone,** and marks only it read. **Show in
  thread** shows the thread around it, and **Back** returns.
- **It is `kremvax posts --others` in the window.** The list comes from the
  same place, so both list the same posts.

## The wish

A thread list says which threads have something new, and opening one shows
all of it. That is good for following a discussion, and slow for two other
things: seeing what came in since yesterday, across every group, and finding
a post again that you read this morning and meant to answer. Both want one
list of posts.

`kremvax posts` came first, and dharmatech used it before the window got the
same. That is the order for any new way to list posts: a query, then a
command, then the window.

## Decisions

1. **One post on the right, not its thread.** Going down the list is reading
   post by post. Opening each in its thread would move everything around it,
   and mark posts read that you haven't got to. The tree could have shown the
   post too, but then the up and down keys would be the tree's.
2. **Other people's posts, unless you want yours.** Half the posts in
   dharmatech's groups are their own. **Include mine** lists those too, and is
   remembered (`include_mine` in `config.toml`).
3. **No number on the entry.** The groups and Replies to you have theirs, and
   this one would only add them up.
4. **The header counts every post that is new,** not only those listed, and
   says how many the reading mode and your mutes leave out. This list mixes
   every group, so a flood of spam hits it hardest, and the reading mode
   above it clears that with one click.
5. **Posts you have read stay listed,** without their dot. A list of only new
   ones would drop each as you read it.
6. **Two lines for a post:** who, where and when, and then the subject and how
   the text starts. The subject takes at most 60% of its line, since every
   post of a thread has the same one and the text tells them apart.
7. **Show more, not Get more.** Get more, under a group's threads, asks your
   relays. This only goes further back in what is stored here.
8. **What you are looking at stays where it is.** New posts come in at the
   top. If you have scrolled down, the list stays at the rows you see, and
   none of them drops off its end. If you are at the top, you see what came
   in.
9. **Back doesn't go through the posts of the list.** Going from one to the
   next, by key or click, leaves the way back as it was, as in the tree. The
   list beside them already leads to each.

## Speed

With 3,000 posts from a flood (`sample-bad-actors`), reading the list takes
30 ms in a release build, and 10 ms with 60 posts in a debug build. It is read
again whenever a post is read and after each sync, and so are the groups,
which takes 80 ms with the same flood. So there is no reason yet to make it
faster.

## Left for later

- **A "you replied" mark** on posts you have answered, in `kremvax posts`
  first. The dot says what you have read, not what you still meant to answer.
- **Replies to you as a filter of this list,** or as it is: to be decided
  after some use. It also covers groups you don't subscribe to.
- **Only one group's posts.** `kremvax posts GROUP` has them. One person's are
  [a list of their own](person-posts.md) since 2027-01-02.
