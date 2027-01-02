# One person's posts

Date: 2027-01-02. Status: built, in no release yet. dharmatech agreed to the
design after a review. How it works now is in [gui.md](gui.md), under "One
person's posts".

## Summary

- **A click on a person's name lists their posts,** newest first, from every
  group stored on your computer.
- **It works as [Latest posts](latest-posts.md) does:** a click shows one
  post, and the up and down keys go through them.
- **An arrow above the list leads back** to the list you came from, as you
  left it.

## The wish

Someone writes a good post, and you want to see what else they wrote. Or you
remember who said something, but not in which group. `kremvax posts --by`
listed one person's posts first, and this is the same list in the window.

## Decisions

1. **Ways in:** the name over a post on the right, **Posts by NAME** in its ⋯
   menu, an `@name` in a post, and your own name in the top bar. Names in the
   lists stay as they are: a click there opens the post or thread, and a name
   that did something else would be hit by mistake.
2. **The list goes by key,** and its header says so. Anyone can copy a name, so
   the header has the short key, the same marks as the person's posts, and the
   warning when they are not the one of that name you trust.
3. **The reading mode hides nothing here.** You asked for this person. So the
   switch for people you don't know isn't above this list, where it would do
   nothing.
4. **Mutes still apply,** and the header says how many posts they leave out.
   **Show** lists those too. A post opened from there shows its text at once:
   a second Show on each would be one too many.
5. **The arrow is not Back.** It names the list it leads to, and finds it at the
   same place, with as many posts and what was shown of muted threads. It leads
   there from a second person too. **Back** is for what was open on the right,
   and doesn't change the list.
6. **The list you came from stays marked** in the left column, since that is
   where the arrow leads. Choosing it there starts it at its top, as always.
7. **"Stored on this computer",** says the header. Groups you don't follow are
   only as fresh as your last look at them in Browse, and nothing is asked of
   your relays.
8. **A draft is safe.** Your own name in the top bar lists your posts beside the
   draft, and the keyboard stays with it. Opening a post still throws the draft
   away ([issue #6](https://github.com/dharmatech/kremvax/issues/6)).

## Left out

- **A page about a person,** with what their profile says.
- **Trust and mute buttons in the header.** Both are in the ⋯ menu of each of
  their posts.
- **Only their posts in one group,** and a box to look for people.
  `kremvax posts GROUP --by PERSON` does the first.
- **Asking relays for more of their posts.**
