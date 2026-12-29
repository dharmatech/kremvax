# Phase 3 design: hierarchy, discovery and spam defense

Date: 2026-12-14. Status: a proposal, with decisions 8 and 9 (section
7) made on 2026-12-14. Step 3a is built, with Browse as a foldable
tree of groups. On 2026-12-15, step 3b was replaced by the trust
roadmap in section 8, which also changes decision 4; its step 1,
muting, was built and tried on 2026-12-15, step 2, trust, was
built on 2026-12-15 and tried on 2026-12-16, and step 3, trust that
spreads, was built and tried on 2026-12-16. Step 4, reading modes, was
built and tried the same day, and all four are in 0.1.0-alpha.5. Step 5
waits for real spam; 3c and 3d wait too. How trust works now is in
[web-of-trust.md](web-of-trust.md). The survey program is in
`spikes/discovery`; its full output is summarized in section 1 and the
appendix.

Phase 3 answers five questions:

1. How does a client find which groups exist under `comp` or
   `comp.lang`, show how active they are, and keep that locally?
2. Which event lists recommended groups (curated directories), who
   publishes it, and how does a user choose whom to trust? (Spec open
   question 6.)
3. How do subscriptions follow a user across devices? (Open question 4.)
4. How does Kremvax keep spam out, cheaply and offline?
5. What changes in the spec, the library, the GUI and the CLI, and in
   what order?

Open question 8 (the NIP-89 `client` tag) is answered on the way, in
section 4.6.

## Summary

| Question | Recommendation |
|---|---|
| Exploring the hierarchy | A *scan* is a sync for a part of the hierarchy you don't subscribe to: one `#t` query per relay, stored like any other posts, with its own sync position. *Browse* draws the tree from the local store, with threads, posts, people and last activity per group. No new event kinds. |
| Curated directories | A directory is a NIP-51 *interest set* (kind 30015): one `t` tag per group, with an optional description, and a `kremvax` label so directories can be found. You trust a directory by adding it, as a news admin chose which hierarchies to carry. Kremvax starts with one directory, which you publish. |
| Subscriptions across devices | Kind 10073, as in the open topical communities draft, with the groups encrypted to yourself by default. A three-way merge keeps two devices (or another client on the same key) from undoing each other. |
| Spam defense | Hide, never delete, and always let the reader look. In order: your mute list (NIP-51 kind 10000); a *standing* for every author (you, trusted through follow lists, known through replies, or unknown); a setting for what to do with unknown authors (show, collapse or hide); and proof of work as a way for strangers to be seen. Relays that require AUTH work but are not needed. No moderators. |
| Plan | Four steps: 3a explore, 3b hide, 3c directories, 3d lists across devices. Each is useful on its own and the first two publish nothing. |
| Revised plan (2026-12-15) | After 3a, a trust roadmap replaces 3b: mute, trust, trust that spreads, reading modes, each tried on a local relay against a simulated bad actor before the next. Trust lists are published so that trust can spread. Section 8. |

The decisions you need to make are listed in section 7.

## 1. What the survey found

`spikes/discovery` is a small program that only sends `REQ`, `COUNT`
and `CLOSE` messages, so it cannot publish anything. It ran on
2026-12-14 against nos.lol and relay.primal.net (the default relays),
and fetched follow lists from purplepag.es. What it found shapes every
answer below:

1. **Hashtag groups are rare and quiet.** In the last 90 days nos.lol
   held 92 kind 1111 posts rooted at a hashtag (`#K: ["#"]`): 76 threads
   in 45 groups from 46 people, almost all from one client (Amethyst).
   relay.primal.net held 25. None had a subject tag, none had a dotted
   name, and none of the recent threads had a reply in the draft's style.
   For comparison, nos.lol received about 6,200 kind 1111 comments of
   all sorts in the last seven days. Kremvax groups will start out
   nearly alone.
2. **The `t` index works and costs nothing today.** `#t` queries for
   `comp`, `comp.lang`, `sci` and `rec` returned nothing on either relay.
   Common words do collide: `#t: ["nostr"]` returned 94 kind 1111 posts
   on nos.lol, none of them in a group called `nostr`. In a 30-day
   sample taken later the same day (24 posts on nos.lol, 46 on
   relay.primal.net), about half were comments on notes (`K` is `1`)
   or on NIP-72 communities (`K` is `34550`). Those carry an `E` tag,
   so spec 0.3 took them for replies; spec 0.4 ignores a comment whose
   `K` names another event kind (section 5.2). Most of the rest were
   comments on web pages, which classification already ignored.
3. **Kind 10073 is barely used.** Each relay held one or two kind 10073
   events. Between them they named a single group, and none had private
   entries. The draft is still an unmerged pull request; its last change
   (February 2026) moved subscriptions from kind 30073 to 10073.
4. **NIP-51 lists are common, curated directories are not.** Each relay
   held about 800 interest lists (kind 10015; 30% with private entries)
   and 160 to 280 interest sets (kind 30015). The sets are personal: a
   median of zero or one hashtag each. Nobody publishes a directory of
   topics today.
5. **Mute lists are everywhere; shared ones are not.** At least 1,000
   people per relay updated a mute list (kind 10000) in the last eight
   days; half keep some entries private (a few still with the older
   NIP-04 encryption), and the median list has one public entry. Shared
   mute sets (kind 30029) and subscriptions to them (kind 10026) exist,
   but only two to four of each.
6. **Moderated communities still run.** NIP-72 is now marked
   "unrecommended", yet relays hold 240 to 420 community definitions.
   nos.lol received 815 approvals in 90 days and relay.primal.net 2,000
   in three weeks, from 20 to 33 moderators.
7. **Outsourced trust is live.** At least 1,000 people per relay
   updated a NIP-85 trusted-provider list (kind 10040) in the last
   month, almost all naming a provider for `30382:rank`. Nobody ranks
   hashtags with it yet (no kind 30385 events about `#` identifiers).
8. **Proof of work is used a little.** 38 of the 92 hashtag posts on
   nos.lol carried a NIP-13 nonce, mostly committing to 16 bits. Neither
   default relay asks for proof of work, authentication or payment
   (NIP-11).
9. **The follow graph is big and doesn't reach strangers.** Of the 46
   people posting in hashtag groups on nos.lol, 70% have a follow list
   and 24% have neither a profile nor a follow list (they wrote 30% of
   the posts). A two-hop web of trust built from one of them, a person
   following 149 others, took 74 follow lists (18 MB, 7 seconds), held
   15,000 keys, and still let in only 13 of the 46 posters (28%).
   Starting from people with 594 and 977 follows took 39 MB and 103 MB
   and let in 46% and 50%. Among everyone who wrote any kind 1111
   comment on nos.lol over five days (682 people), the same test let in
   50% to 61%; 13% of those commenters had neither a profile nor a
   follow list, and they wrote 24% of the comments. purplepag.es held
   follow lists for only about half of the people followed, so the real
   two-hop sets are somewhat larger.
10. **COUNT works.** Both strfry relays answer NIP-45 `COUNT` exactly,
    including for `#t` and `#I` filters; nos.lol stops counting at
    10,000. Neither relay sends NIP-67 completeness hints.
11. **Most other clients tag themselves.** 74% of the hashtag posts on
    nos.lol and all of those on relay.primal.net carry a NIP-89 `client`
    tag.

## 2. Exploring the hierarchy

### 2.1 What the client needs

A group exists as soon as someone posts to it (spec section 3.3), so
the only record that `comp.lang.lisp` exists is its posts. To show the
tree under `comp`, a client has to see posts under `comp`. Every
Kremvax post carries a `t` tag for its group and each ancestor, so one
query per relay finds everything under any prefix:

```json
{"kinds": [1111], "#t": ["comp"], "since": T}
```

### 2.2 Recommendation: scan and browse

**Scan** is sync for a prefix you don't subscribe to:

- One `#t` query per relay, paged exactly as sync pages (spec section
  7), starting 90 days back the first time.
- Every result is classified as in spec section 5.2; anything that is
  not a Kremvax thread or reply is dropped, which removes hashtag
  collisions.
- What is kept is stored in `events.db` like synced posts, so a group
  you are looking at can be read offline and answered at once.
- A reply's thread may not be stored yet. As sync does, the scan
  fetches missing threads by id; until one arrives, the reply is
  counted under the group its `t` tags name, which is only an estimate.
- The client keeps a position per relay and prefix, in the same table
  as sync positions (filter key `t:comp`), so scanning again later asks
  only for what is new.
- As built: a scan of `comp` also asks for threads in the group `comp`
  itself (`#I`), sharing sync's position for that query, so groups from
  clients that write no index tags can be scanned too. A reply whose
  thread is still missing is asked about again at the next scan.
- As built, Browse: the tree comes from `kremvax_core::hierarchy`. A
  branch line counts everything under it and says how many groups that
  is. A name that is only a branch with one name under it is not drawn
  on its own line, so `rec.music.bach` shows as one line until a second
  group appears under `rec`. Branches start folded. A group from other
  clients that has Kremvax groups under it (on public relays, `nostr`
  could be one) stays in the main tree as their branch rather than
  being listed twice. (Replaced: see decision 9.) Selecting a group
  shows a Scan button for it and the groups under it. There is no filter
  box yet.

**Browse** reads only the local store. It groups every stored thread
and reply by group name, and builds the tree from the names: if
`comp.lang.lisp` has posts, `comp.lang` and `comp` appear as branches
even when nobody posted at those levels. Each node shows:

- threads and posts in the last 30 days, and in total;
- how many people posted;
- the time of the last post;
- whether you subscribe, and which directories recommend it
  (section 3).

Counts leave out posts the reader would not see: muted authors, and
unknown authors when the setting hides them (section 5).

**The top level.** No query lists every top-level name. The first
level of the tree comes from directories (section 3), your
subscriptions, and names found by earlier scans. A scan of `comp`
fills in everything under it. There is also one query for "every group
rooted at a hashtag", `{"kinds": [1111], "#K": ["#"]}`. It returned
25 to 100 posts per relay, which is cheap today but has no bound, so
Kremvax should offer it as a capped "other groups" scan (for example,
the last 30 days and 2,000 posts), not run it on its own. The groups it
finds are mostly single words from other clients (`asknostr`,
`foodstr`, `til`). Names outside the spec's grammar, such as `#español`
or names in Arabic script, are ignored, as they are now (open question
5).

**Peek before subscribing.** Selecting a group in Browse shows its
thread list from the store, as for a subscribed group, with a Subscribe
button. If the group has never been scanned, selecting it scans that
group alone.

### 2.3 What is stored

Nothing new for the posts themselves: they go in `events.db`. In
`state.db`, scan positions go in `sync_positions`. The tree and its
counts are computed from the store when asked; at the sizes the survey
saw, a local `#t` query over a few thousand events is instant. If that
ever becomes slow, a cache table can come later without changing the
interface. Posts from groups you only looked at can be dropped by the
retention policy planned for Phase 4.

### 2.4 Alternatives considered

- **COUNT per group (NIP-45).** Both default relays answer `COUNT` for
  `#t` and `#I` filters, so the client could show "12 posts under
  `comp.lang` this month" without downloading anything. But a count
  needs a name you already know, so it doesn't discover groups; it
  counts spam and unrelated hashtag posts it cannot check; and khatru
  and rust-nostr's relay may not support it. It could later give a size
  estimate before a large scan.
- **Events that define groups** (NIP-72 kind 34550, NIP-29 kind 39000
  with its new `parent` and `child` tags, the Bulletin Boards draft's
  kind 30891). Each gives a group an owner, and NIP-29 ties it to one
  relay. That contradicts "a group exists when used", and NIP-72 is now
  marked unrecommended.
- **An indexing service** that crawls relays and publishes activity,
  for example NIP-85 kind 30385 assertions about hashtags. It would be
  quick, but it depends on a service, doesn't work offline, and nobody
  publishes such assertions for hashtags yet.

## 3. Curated directories (open question 6)

### 3.1 What a directory is for

Browse shows what exists, including dead groups and junk. A directory
says which groups someone recommends and what they are about, like
Usenet's `newsgroups` file and the Big-8 hierarchy's `checkgroups`
announcements. News admins chose whose `checkgroups` to honor for each
hierarchy; a Kremvax reader chooses whose directories to show.

### 3.2 Recommendation: a NIP-51 interest set

A directory is a kind 30015 event (a NIP-51 *interest set*):

```json
{
  "kind": 30015,
  "content": "",
  "tags": [
    ["d", "comp"],
    ["title", "comp: computers"],
    ["description", "Programming languages, systems and tools."],
    ["L", "kremvax"],
    ["l", "directory", "kremvax"],
    ["t", "comp.lang.lisp", "Lisp, Scheme and Racket"],
    ["t", "comp.lang.rust", "The Rust programming language"],
    ["t", "comp.os.plan9", "Plan 9 from Bell Labs"]
  ]
}
```

- One `t` tag per group, in the spec's name grammar. An optional third
  element describes the group. Other clients read the second element
  only, so they see an ordinary interest set.
- `content` stays empty. In NIP-51 it holds encrypted private items,
  so it can't carry the descriptions.
- The NIP-32 label `kremvax`/`directory` marks the set as a directory,
  so that `{"kinds": [30015], "#L": ["kremvax"]}` finds every Kremvax
  directory on a relay, and a curator's personal interest sets are
  never mistaken for directories.
- `d` is the curator's own name for the set. A directory may cover one
  hierarchy (`comp`) or groups from anywhere.
- It is an addressable event: the curator edits it by publishing a new
  version, and the client keeps the newest.

**Who publishes.** Anyone. Kremvax should start with one directory
published by you, as the author of the project, so a new user sees a
sensible tree before any scan. The client knows it by its `naddr`,
like `DEFAULT_RELAYS`, and the user can remove it. A copy of the same
list compiled into the client would show the tree on a first run with
no network; that is a decision for you (section 7).

**How a user chooses whom to trust.** By adding a directory, the same
way they add a relay: paste an `naddr`, or an `npub` to take every
Kremvax directory that person publishes. Directories are fetched
during sync and stored. Browse merges all the user's directories into
one tree and shows, for each group, who recommends it. Nothing is
trusted implicitly. Later, "find directories" could list the
`#L: kremvax` directories published by people in the user's web of
trust (section 5); that is not needed for Phase 3.

### 3.3 Alternatives considered

- **Kind 10073 or kind 10015 of a curator.** Each person has only one
  of each, and they mean "what I read", not "what I recommend". A
  "subscribe to what this person subscribes to" button could use them
  later.
- **NIP-72 communities, and the proposed NIP-51 community sets (kind
  34554).** They list owned community definitions (`a` tags to kind
  34550), not open hashtag groups.
- **NIP-29 subgroups.** The hierarchy lives on one relay and is edited
  by group admins.
- **NIP-32 labels (kind 1985) with `L` = `#t`.** One event per
  statement, not replaceable, so removing a group needs a deletion
  request. Better for "this group is about X" annotations than for
  maintained lists. Relays held a few hundred such labels, from about
  30 people.
- **The Collaborative Directories draft (kinds 30890 and 30891,
  May 2026).** Many authors edit one directory, and each reader
  resolves the current version through a web of trust. Interesting,
  but complex, with no implementations, and the Bulletin Boards draft
  claims the same two kind numbers.
- **A new Kremvax kind.** Possible, but every existing client already
  understands kind 30015.

## 4. Subscriptions across devices (open question 4)

### 4.1 Recommendation

Publish subscriptions as the draft's kind 10073, with the groups
encrypted to yourself (NIP-44) unless you choose otherwise. A setting
offers three choices:

- **Off:** subscriptions stay on this computer, as now.
- **Private (recommended default):** groups go in the encrypted
  `content`. Relays and other people see that you have a list, roughly
  how long it is, and when it changes, but not what is in it.
- **Public:** groups go in `I` tags, so anyone can see them, and
  clients that implement the draft can show them.

```json
{
  "kind": 10073,
  "tags": [["I", "#comp.lang.lisp"]],
  "content": "<NIP-44, to yourself: {\"communities\": [\"#comp.os.plan9\"]}>"
}
```

Kremvax writes the draft's encrypted format (a JSON object with a
`communities` array). It also reads the NIP-51 format (a JSON array of
tags) when decrypting, since the draft says it follows NIP-51 but
writes something else, and either may win.

### 4.2 Merging

A replaceable event keeps only the newest version, so two devices that
change subscriptions while apart would undo each other: the one that
publishes last wins. Kremvax avoids that with a three-way merge. It
remembers the list as last published or fetched (the *base*). At sync
it fetches the newest kind 10073 (*remote*) and combines it with the
local list:

- a group in both local and remote stays;
- a group added on either side since the base is added;
- a group removed on either side since the base is removed.

If the result differs from remote, Kremvax publishes it, and it
becomes the new base. Entries Kremvax doesn't understand, such as the
draft's relay and geohash communities, are kept as they were. The same
merge serves the mute list (section 5), so it is written once, in the
library, with tests.

### 4.3 Alternatives considered

- **Keep subscriptions local.** Simplest, but a second computer starts
  empty.
- **NIP-51 kind 10015 (interests).** Common, and readable by many
  clients, but other clients use it for "hashtags in my home feed".
  Subscribing to `comp.lang.lisp` in Kremvax would add it to the
  user's feed in Amethyst or Primal, and unsubscribing would remove a
  hashtag they followed there.
- **NIP-78 application data (kind 30078).** Private to Kremvax, so no
  other client can show it. Worth considering for read marks later.
- **Public only.** What the draft shows first. Reading habits are
  more private than posts; Usenet kept `.newsrc` on your own machine.

### 4.4 Read marks

Read marks stay local in Phase 3. They change with every post read,
so publishing them would mean a large event that changes constantly.

### 4.5 Where lists are published

To the configured relays, the same as posts. Per-user relay lists
(NIP-65) remain out of scope.

### 4.6 The client tag (open question 8)

Leave it out. Most other clients add a NIP-89 `client` tag (74% of
hashtag posts on nos.lol), but it tells every reader which program
wrote a post and helps nobody read it. NIP-89 itself says clients
should let users opt out. Close the question.

## 5. Spam defense

### 5.1 What to defend against

Today there is almost nothing to defend against: all the hashtag
groups together see a few posts a week. But anyone can post to any group with a new
key, so when spam comes it will most likely be:

1. floods from throwaway keys into busy groups;
2. a few persistent people;
3. posts from other clients that share a hashtag (already dropped by
   classification).

Kremvax should be ready without making a small community feel closed.

### 5.2 The measures compared

| Measure | Stops | Cost to the client | Offline, local-first | Cost to honest newcomers | Use today |
|---|---|---|---|---|---|
| Mute list (NIP-51 kind 10000) | known people, threads, words, groups | none | yes | none | very common |
| Web of trust from follow lists (NIP-02) | throwaway keys | 18 to 100 MB once for two hops, then updates | yes, after the first fetch | hidden unless someone you trust follows them: the two-hop sets measured let in 28% to 61% of real posters | follow lists are universal |
| Standing from replies (someone you trust answered them) | nothing; it lets people in | none | yes | lets in anyone who gets an answer | new |
| Proof of work (NIP-13) | lazy floods | free to check; 16 bits take a quarter second to write, 20 bits about 6 seconds (section 5.4) | yes | a short wait when posting | 41% of hashtag posts on nos.lol, mostly 16 bits |
| Relay rules (NIP-42 AUTH, paid or invite relays, NIP-43) | whatever the operator rejects | support AUTH | no: depends on an operator | pay or ask; posts may be visible only on that relay | not on the default relays; nostr.wine charges 18,888 sats to join |
| Per-group moderators (NIP-72 approvals) | whatever moderators don't approve | fetch approvals | partly | invisible until approved | 20 to 33 active moderators per relay |
| Shared mute sets (NIP-51 kinds 30029 and 10026) | whatever a chosen curator flags | small | yes | depends on the curator | almost none |
| Reports (NIP-56) from people you trust | a signal, not a block | small | yes | easy to game | some |
| Trusted assertions (NIP-85 ranks) | low-ranked keys | small | no: depends on a provider | depends on the provider | common for profiles |
| Content rules (same text in many groups, link-only posts) | cross-post floods | small | yes | false positives | none standard |

Cheap, offline and local-first: the mute list, standing from replies,
proof-of-work checks, content rules, and the web of trust once its
follow lists are fetched. Not: relay rules and NIP-85 ranks, which
depend on an operator or provider, and moderators, who must be online
to approve posts.

The web of trust is strong but blunt. It is cheap enough to compute
locally, but used as a hard filter it would hide many, often most, of
the people who actually post today. It should decide what is shown
first, not what exists.

### 5.3 Recommendation: hide, never delete

Every measure below decides only what the reader sees. Nothing is
deleted, every hidden post can be shown, and every count says how
many are hidden.

1. **Mute list.** Mute an author, a thread, a word, or a group (a
   muted group disappears from Browse; muting is not unsubscribing).
   Kept locally; published as kind 10000 when list publishing is on
   (section 4), merged the same way, private entries by default. If
   the same key already has a mute list from another client, Kremvax
   keeps every entry it finds there.
2. **Standing.** Every author has one:
   - *you*;
   - *trusted*: in your web of trust, up to two hops from your trust
     roots;
   - *known*: you replied to them, or a trusted person replied to them
     in the same thread;
   - *unknown*: everyone else;
   - and *muted* overrides all of these.

   **Trust roots** are your own key's follow list, if it has one, plus
   any `npub` you name. Naming your main Nostr identity's `npub` lets a
   separate Kremvax key borrow its web of trust, read-only. Kremvax adds
   a local "trust this author" action that does not publish a kind 3
   follow list: a kind 3 written by Kremvax would replace the list
   another client keeps for the same key, a well-known way to lose all
   your follows.
3. **What to do with unknown authors**, one setting:
   - *show* them like everyone else (recommended default while groups
     are small);
   - *collapse* their posts into a line such as "2 posts from people
     you don't know: show", and list threads they started at the end;
   - *hide* them, with only a count.

   When you have no trust roots at all, every author is unknown, so
   collapse and hide would collapse everything; the setting says so
   and offers to add a trust root.
4. **Proof of work as a way in.** Kremvax checks the proof of work on
   every post (free). In collapse and hide modes, a post from an
   unknown author is shown anyway if its id has at least N leading
   zero bits and its nonce tag commits to at least N. Kremvax mines N
   bits on its own posts, in the background while the post waits in
   the outbox. The number N is yours to choose (section 7).
5. **Relays with rules.** Make NIP-42 AUTH work (rust-nostr has an
   authenticator), so a user can add a paid or invite-only relay. Not
   a default, and Kremvax doesn't depend on it. A relay run for a
   Kremvax community, with a web-of-trust or invite policy, fits Phase
   4.

Out of Phase 3: per-group moderators and approvals (NIP-72), which
give groups owners; NIP-85 ranks, which need a provider; reports;
content rules. Shared mute sets are the ownerless form of moderation,
like Usenet's NoCeM notices that readers chose to honor. They reuse
the mute list and the directory trust model, so they can come right
after Phase 3, once there is spam worth sharing lists about.

### 5.4 The cost of proof of work

Measured with rust-nostr's miner on one core of this machine (an Intel
i9-10885H), mining a typical reply:

| Bits | Average | Slowest |
|---|---|---|
| 12 | 0.03 s | 0.09 s (of 20) |
| 16 | 0.24 s | 1.1 s (of 20) |
| 20 | 5.6 s | 14 s (of 8) |

Each extra bit doubles the expected time, and the time varies a lot
from post to post. rust-nostr's single-threaded miner manages about
200,000 attempts a second, because it encodes the whole event again for
each attempt; its multi-threaded miner, or one that rewrites only the
nonce, would be many times faster. A post waits in the outbox anyway,
so mining can happen there without holding up the writer.

A spammer with a graphics card makes billions of attempts a second.
Proof of work stops lazy floods, not determined ones. It is worth
having because checking it is free and it gives strangers a way to be
seen, but it is not the main defense.

## 6. Changes

### 6.1 Spec (version 0.4)

- Section 3.3: how clients explore the hierarchy (scans and the
  "other groups" query), and that a group's activity is computed from
  posts.
- New section 3.4, Directories: the kind 30015 convention above.
- New section 4.7, Proof of work: an optional NIP-13 `nonce` tag on
  threads and replies.
- New section 5.7, Hiding posts: mutes, standing, and the unknown
  authors setting, as rules for what a client shows (never what it
  stores).
- New section 8, Lists a user publishes: kind 10073 (public and
  private entries, both encrypted formats read, the draft's written),
  kind 10000, and the three-way merge. Later sections are renumbered.
- Section 6: new filters for scans (`#t` with `since`), other groups
  (`#K: ["#"]`), your own lists (`{"kinds": [10073, 10000, 3],
  "authors": [me]}`), follow lists of trust roots, directories
  (`{"kinds": [30015], "authors": [...], "#d": [...]}`), and finding
  directories (`#L: ["kremvax"]`).
- Section 9: drop the 10073 and directory items; keep moderation by
  others, relay communities and the rest.
- Section 10: close questions 4, 6 and 8.

### 6.2 kremvax-core (pure rules, unit tests)

- `hierarchy`: build the group tree from names and per-group counts;
  totals per branch.
- `directory`: read and build kind 30015 directories (invalid names
  and unknown tags ignored, descriptions optional).
- `lists`: the kind 10073 and kind 10000 formats, public and private,
  both encrypted formats (the draft's and NIP-51's), and NIP-04 entries
  when reading other clients' mute lists; `merge(base, local, remote)`.
- `pow`: the committed and actual difficulty of an event.
- `standing`: an author's standing from trust roots, follow lists,
  mutes and the replies in a thread.

### 6.3 kremvax-client (tests through rust-nostr's in-process relay)

- `scan(prefix)` and `browse(prefix) -> Vec<GroupNode>`. Tests: groups
  at several levels across two relays, hashtag collisions dropped,
  replies whose thread arrives later, a second scan asking only for new
  posts.
- `add_directory`, `remove_directory`, `directories`; directories
  fetched in sync; the starter directory.
- `mute`, `unmute`, `mutes`; `set_trust_roots`, `trust_author`,
  `refresh_trust`, `standing(pubkey)`; the unknown-authors setting.
  `PostView` gains a standing and whether it is collapsed;
  `ThreadSummary` and `GroupSummary` gain hidden counts. Tests:
  fixture follow lists on the local relay, each setting, proof of work
  letting a stranger in.
- `set_list_sharing(Off | Private | Public)` and a sync step that
  fetches, merges and publishes kinds 10073 and 10000. Tests: two homes
  with the same key subscribe while apart, then both sync and agree;
  a removal on one side sticks; entries from other clients survive;
  the encrypted round trip.
- Mining on own posts when N > 0, off the async threads; NIP-42 AUTH
  against a local relay that requires it.
- `state.db` schema version 2 (directories, mutes, trust, list bases,
  settings), with a migration from version 1 and a test for it.

### 6.4 GUI

- A **Browse** view: the tree with counts and "recommended by", a
  filter box, a scan button per branch; selecting a group shows its
  threads with Subscribe.
- The thread view: collapsed lines for hidden posts; a menu on each
  post with Mute author, Mute thread and Trust author.
- Settings: Directories (add, remove), List sharing (off, private,
  public), Trust roots, Unknown authors (show, collapse, hide), Muted
  (remove entries), proof of work bits.
- The first-run screen mentions list sharing, since it publishes.

### 6.5 CLI

```text
kremvax browse [PREFIX] [--scan] [--days N]
kremvax directory add|remove|list [NADDR|NPUB]
kremvax mute add|remove|list [author NPUB | thread ID | word WORD | group NAME]
kremvax trust roots|add|remove|refresh [NPUB]
kremvax config sharing off|private|public
kremvax config unknown show|collapse|hide
kremvax config pow BITS
kremvax threads GROUP --all        # include hidden threads
```

### 6.6 Phased plan

| Step | In | Publishes anything? |
|---|---|---|
| 3a Explore | scan, browse, peek, the "other groups" scan; spec 3.3 and section 6 queries | no |
| 3b Hide | local mutes, trust roots (read-only), standing, the unknown-authors setting, proof-of-work checks; spec 5.7 | no |
| 3c Directories | reading directories, the starter directory, add and remove; publishing your first directory (with your OK) | only the starter directory, by you |
| 3d Across devices | kinds 10073 and 10000 with the merge; mining proof of work on own posts; NIP-42 AUTH; spec 4.7 and 8 | yes, when sharing is on |

Out of Phase 3: moderators and approvals (NIP-72), shared mute sets
(right after), NIP-85 ranks, reports, content rules, a community relay,
read marks across devices, NIP-65 relay lists, NIP-77 sync, cross-posting,
kind 1 replies, retention (Phase 4).

All tests run against local relays. Publishing anything to a public
relay, including the starter directory, waits for your OK.

**Revised 2026-12-15:** 3b is replaced by the trust roadmap in section
8, which also brings publishing a trust list forward from 3d. 3c and
3d wait.

## 7. Decisions for you

1. **Subscription sharing default:** private (recommended), public, or
   off until the user turns it on.
2. **Directories:** a NIP-51 interest set with the `kremvax` label
   (recommended), or a Kremvax-only kind.
3. **The starter directory:** will you curate and publish it? Should
   the client also carry a built-in copy for offline first runs?
4. **Trust:** a local "trust this author" list plus a borrowed `npub`,
   never publishing a kind 3 (recommended), or let Kremvax publish
   follow lists, carefully merged.
   **Decided 2026-12-15:** neither. Trust is published, so that it can
   spread, as a Kremvax list of its own (a NIP-51 follow set, kind
   30000), never as a kind 3. "Don't trust" stays private. Section 8.2.
5. **Unknown authors default:** show (recommended while groups are
   small), collapse, or hide.
   **Planned 2026-12-15:** show everyone, with collapse and trusted only
   one setting away; confirmed when step 4 of section 8 is tried.
6. **Proof of work:** how many bits Kremvax mines on its own posts and
   asks of unknown authors (one number, N). 16 takes a quarter second
   and is what Amethyst uses, but stops almost nothing; 20 takes about
   6 seconds on one core, in the background (recommended); 0 turns it
   off.
   **Deferred 2026-12-15** to step 5 of section 8, when real spam calls
   for it.
7. **The `client` tag:** leave it out and close open question 8
   (recommended).
8. **Scope and order:** 3a to 3d as above, or a smaller Phase 3 (for
   example 3a and 3b, with directories and sharing in Phase 4).
   **Decided 2026-12-14:** build 3a only for now, and choose the next
   step after using it. Within 3a, first a flat alphabetical list of
   groups with their counts and peek-before-subscribe, then the
   foldable tree once the list has been tried. The list was tried on
   2026-12-14 and the tree followed.
   **Revised 2026-12-15:** after 3a, the trust roadmap of section 8
   replaces 3b, one step at a time, each tried before the next.
9. **The "other groups" scan:** show single-word hashtag groups from
   other clients under their own branch (recommended), or leave them
   out of Browse.
   **Decided 2026-12-14:** show them, in their own section after the
   Kremvax groups, folded by default and labelled by origin ("Other
   clients"). The split is mechanical: a group is listed with the
   Kremvax groups if any of its stored posts carries index tags (spec
   section 3.3), otherwise under Other clients; not by the shape of the
   name, and not by the `client` tag. Carrying index tags means having
   exactly the group's index tags and no other `t` tags: on 2026-12-14,
   Amethyst threads in `xmr` and `krypto` carried their group's name
   among other hashtags (`XMR`, `monero`, `bitcoin`).
   **Replaced 2026-12-29:** Browse lists only names with a dot, and there
   is no Other clients section. For a single word the check can't work: a
   post whose only hashtag is the group's own name looks like one of ours.
   See [Groups with a dot](design/dotted-groups.md).

## 8. The trust roadmap (2026-12-15)

### 8.1 Why the plan changed

The first community to invite is Emacs users, many of them from the
Emacs subreddit. People who remember Usenet will ask how Kremvax keeps
from drowning in spam, with no gatekeeper. The answer has to be
convincing before the invitation goes out.

Two cases matter:

1. **One spammer.** Mute them, and everything they wrote is gone.
2. **One person with a thousand keys,** each posting once. Muting a
   thousand keys one at a time is not an answer. Listing the good
   instead of the bad is: if strangers can be collapsed or hidden with
   one setting, a thousand new keys are a thousand strangers.

Listing the good needs trust, and the invitees will be strangers too:
new Kremvax keys, with no follow lists and no web of trust (section 1,
finding 9). They will bootstrap it themselves. People who know each
other from Reddit swap `npub`s there and trust each other in Kremvax,
and the web grows from that. Reddit does the identity check that Nostr
can't.

Kremvax doesn't gate who can post, as an invitation-only site such as
Lobsters does. Anyone can post; each reader chooses what they see.

### 8.2 What changes from section 5.3

- **Trust is published,** so that it can spread: each user's trust list
  is a NIP-51 follow set (kind 30000) with a Kremvax `d` tag, separate
  from any kind 3 follow list, so Kremvax never replaces a list another
  client keeps. It is public on purpose. The `d` value, chosen in step
  2, is `kremvax-trust` (section 8.5).
- **Depth is a setting.** An author is trusted if they are within N
  hops of you through trust lists: 1 is only the people you trust
  yourself, 2 (the default) adds the people they trust, and so on, up
  to a cap of 3 (chosen in step 3, section 8.6). Trust lists are
  deliberate vouches and stay small, so a hop costs far less than a hop
  through follow lists (section 1, finding 9). If borrowed follow lists come
  back as trust roots, they count separately, at most one hop.
- **"Don't trust" is private** and overrides any inherited trust. The
  people you don't trust don't vouch for anyone on your behalf either:
  their trust lists stop counting for you, so everyone who was trusted
  only through them is unknown again. It is never published; sharing
  what you hide is the job of shared mute lists, which readers opt
  into (step 5).
- **Kremvax shows why** an author is trusted: "trusted via alice →
  bob". A careless vouch can be traced to whoever made it.
- **The order,** strongest first: muted; your own "don't trust"; your
  own trust; trust inherited within your depth; known (someone you
  trust replied to them in the thread); unknown.
- **The unknown-authors setting** is offered as reading modes: *show
  everyone* (the default), *collapse unknown authors*, and *trusted
  only*. Known authors are shown in every mode, so a thread doesn't
  lose the people its trusted members are answering.
- **Mutes stay local** through step 4. Publishing them as kind 10000
  stays with 3d.

### 8.3 Steps

Each step is built in the library, then the CLI, then the GUI, and
comes with a scenario to try on a local relay (section 8.4). Each step
is tried before the next is started, and each scenario shows why the
next step is needed, so together they also make a demonstration.

| Step | In | Scenario |
|---|---|---|
| 1 Mute | Mute and unmute an author or a thread; muted posts hidden everywhere with a count, and shown on request; kept locally, publishes nothing. **Built 2026-12-15:** `kremvax mute author\|thread`, `unmute`, `muted`, `--all` on `threads` and `show`; a ⋯ menu on each post, stubs with Show, and a Muted list in Settings; `state.db` schema 2. | **One spammer:** one key floods several groups and replies into real threads. Mute it, and it is gone everywhere. |
| 2 Trust, one hop | `trust`, `untrust` and `trusted`; trusting from an author's name or a pasted `npub`; the trust list published (section 8.2); a mark beside trusted authors. No filtering yet. **Built 2026-12-15:** `kremvax trust\|untrust PERSON` (an `npub`, a post, or a name that only one person uses) and `trusted`, with ✓ beside trusted authors in `threads` and `show`; Trust and Untrust in the ⋯ menu, a "trusted" mark on posts and a check in the thread list, a flag on authors who copy a trusted person's name (section 8.5), and a Trusted list in Settings with a field for a pasted `npub`; the list published as described in section 8.5; `state.db` schema 3. | **The impersonator:** someone copies a real person's name and profile, and only the real one has the mark. Also two homes (`KREMVAX_HOME`) swapping `npub`s and trusting each other, as the Reddit bootstrap will. `sample-bad-actors impersonator` copies whoever wrote the most posts (or `--copy PERSON`) and asks, in their busiest thread and a new one, to be trusted in their place. |
| 3 Trust that spreads | Fetching the trust lists of trusted people; the depth setting; "trusted via" paths; private "don't trust". **Built 2026-12-16:** each sync fetches the trust lists of everyone within the depth minus one hop; a trust depth from 1 to 3, default 2, in Settings, `config.toml` (`trust_depth`) and `kremvax trust-depth [N]`; `✓ via bob` in `threads` and `show` and "trusted via bob" on posts, with the whole path in a tooltip; `kremvax distrust\|undistrust PERSON`, Don't trust in the ⋯ menu (checked while it holds) and in Settings, marked ✗ and "not trusted"; `kremvax trusted --all` and a Trusted through others list in Settings; `state.db` schema 4. Section 8.6. | **The chain and the bad vouch:** A trusts B, B trusts C, C trusts D; changing the depth changes who is marked. Then a friend vouches for a troll, and "don't trust" undoes it. `sample-bad-actors chain` and `sample-bad-actors bad-vouch` play them, each in a thread of its own in `test.kremvax`. |
| 4 Reading modes | Show everyone, collapse unknown authors, trusted only; known authors through replies; hidden posts keep their place in the thread as one line; hidden counts in thread lists and groups. **Built 2026-12-16:** one mode for every group, in `config.toml` (`reading_mode`), `kremvax reading-mode [everyone\|collapse\|trusted]`, a Show / Collapse / Hide switch above the GUI's thread list and radio buttons in Settings; known means replied to by the user or someone trusted within the depth, in that thread; collapse makes each run of hidden posts one line (with Show), trusted only leaves them out (Show them in the thread's header) and draws the tree again; strangers' threads behind a line at the end of thread lists; hidden counts in thread lists, `groups` and the groups list, and Browse; reading a group went from 1.35 s to 0.02 s under the flood. Section 8.7. | **The flood:** a thousand new keys each post once, some into real threads. Collapse turns them into one line; trusted only removes them; a real newcomer who got a reply stays visible. Also a test of how the GUI copes with a thousand posts. |
| 5 Later | Only when real spam calls for it: proof of work (decision 6), shared mute lists (NoCeM-style, opt in), a per-group reading mode, a community relay with per-group relays, NIP-42 AUTH, muting words and groups. | Each with its own scenario. |

The invitation to the Emacs community follows step 4.

### 8.4 Simulating bad actors

The scenarios run against a relay on this machine (the `local-relay`
example, or khatru), never a public one: spam posted to nos.lol or
relay.primal.net would pollute real relays and could get keys or
addresses flagged. A `sample-bad-actors` example, beside
`sample-groups`, publishes each scenario with made-up keys and, like
`sample-groups`, refuses any relay that isn't on this machine. Real
identities for trying trust are separate homes, selected with
`KREMVAX_HOME`.

### 8.5 The trust list (step 2)

The trust list is a NIP-51 follow set with the `d` tag `kremvax-trust`
and a `title` for clients that show follow sets. Each person is a `p`
tag, oldest trust first; the content is empty:

```json
{
  "kind": 30000,
  "tags": [
    ["d", "kremvax-trust"],
    ["title", "Kremvax trust"],
    ["p", "<hex key>"],
    ["p", "<hex key>"]
  ],
  "content": ""
}
```

How step 2 keeps and publishes it:

- **The list in `state.db` is the one that counts.** Every change signs
  the whole list again, stores it, and queues it for the next sync in
  place of any older version still waiting. Untrusting the last person
  publishes an empty list, so relays don't keep the old one.
- **Each version is dated after the last,** even within one second: a
  replaceable event with the same date as the one it replaces may lose
  to it (NIP-01 keeps the lower id).
- **Replaced, not merged.** A list published from another computer with
  the same key is overwritten. Merging lists across devices belongs
  with section 4.2. An imported key (spec section 8) is the exception:
  the trust list can't change until a sync has fetched the version
  already on relays, and that sync takes it on. After that, a list
  published from another computer is overwritten as above.
- **Profiles of trusted people are fetched at every sync,** so someone
  trusted by a pasted `npub` is named before they post in a group you
  follow.
- **Names are checked, not trusted.** A person can be named by any name
  in a stored profile, but a name two people use is refused with both
  keys. After an impersonator copies a profile, trusting by name stops
  working and the keys show which is which.
- **A copy is flagged where it posts.** An author you don't trust who
  goes by a name of someone you do (display name or name, without
  regard to case) is marked `!` in the CLI and tagged "not the NAME you
  trust" in the GUI, with a warning sign in the thread list. A real
  stranger who happens to share a name gets the flag too; it says only
  that the key differs.
- **Trusting a second person by the same name warns.** If you already
  trust someone with a name the new person's profile also uses, the CLI,
  the notice after the ⋯ menu (which has Undo) and Settings say so, with
  both keys. Trusting by key or from a post doesn't go through a name,
  so this is where a copy would slip in.
- **Trust doesn't undo a mute.** Muted is strongest (section 8.2); a
  muted person you trust is still hidden, and marked.

### 8.6 Trust that spreads (step 3)

Decided with the user on 2026-12-16:

- **Depth: default 2, cap 3.** A setting in the GUI's Settings, the
  config file (`trust_depth`) and the CLI (`kremvax trust-depth [N]`).
  A depth outside 1 to 3 is refused, in the config file too.
- **Fetching.** After fetching posts, each sync fetches trust lists a
  hop at a time: the lists of everyone within the depth minus one hop,
  so at depth 2 the lists of the people you trust. They are stored
  like other events, and the newest list of each person counts. Going
  deeper marks more people after the next sync (the GUI syncs at once
  when it syncs on its own); going shallower takes effect at once,
  offline. Sync also fetches the profiles of everyone trusted, so the
  people trust passes through are named.
- **Showing why.** Direct trust keeps ✓ and "trusted". Trust through
  others shows the path after "via": `carol ✓ via bob` in the CLI, or
  `via alice → bob` three hops out, and a "trusted via bob" tag in the
  GUI with the whole path, "you → bob → carol", in a tooltip. The
  shortest path wins; of two as short, the one through whoever you
  trusted first, then the order of their lists.
- **"Don't trust": `kremvax distrust` and `undistrust`.** Kept in
  `state.db` (schema 4, a `distrusts` table) and never published. It
  overrides trust through others, and the person's own list stops
  counting, so everyone trusted only through them loses the mark.
  Trust and "don't trust" exclude each other: not trusting someone you
  trust takes them off your public list (published at the next sync),
  and trusting them again lifts it. `kremvax trusted` lists them in a
  second section; the GUI marks them "not trusted" (✗ in the CLI, a
  crossed circle in the thread list).
- **Mutes stop lists too.** Muted is still the strongest standing
  (section 8.2): a muted person who is trusted keeps the mark, but
  their list stops counting, as with "don't trust". Muting a troll a
  friend vouched for also drops the troll's own vouches.
- **Copies.** The flag on copied names (section 8.5) now compares
  closeness: an author is flagged when someone trusted more closely
  goes by one of their names. An untrusted copy of anyone trusted is
  flagged as before; a copy of someone you trust directly is flagged
  even when a careless friend vouches for it; two people with the same
  name, trusted as closely, are not. The warning on trusting a second
  person by a name counts people trusted through others too, and says
  whom their trust came through.
- **Not yet:** nothing is hidden or shown because of trust (reading
  modes are step 4), and trust lists are fetched in full at each sync,
  one event per person, without a sync position.

The scenarios: `sample-bad-actors chain` (Avery trusts Blake, Blake
trusts Casey, Casey trusts Drew, each posting in one thread in
`test.kremvax`; trust Avery and change the depth) and
`sample-bad-actors bad-vouch` (Frankie vouches for Gale and for Rex, a
troll whose list vouches for two sock puppets; trust Frankie, then
`distrust` Rex). Both were run with the CLI against a local relay, and
`bad-vouch` in the GUI.

### 8.7 Reading modes (step 4)

Decided with the user on 2026-12-16:

- **Three modes, one setting.** Show everyone (the default), collapse
  unknown authors, and trusted only, for every group; a mode per group
  waits for step 5. The names are `everyone`, `collapse` and `trusted`,
  in the config file (`reading_mode`, where another name is refused)
  and in `kremvax reading-mode [MODE]`. The GUI has a switch above the
  thread list, "People you don't know: Show, Collapse, Hide", and the
  same choice in Settings, under the trust depth. There is no one-off
  flag, and `--all` on `threads` and `show` still shows only what was
  muted.
- **Known, in that thread only.** An author is known in a thread when
  the user, or someone they trust within the trust depth, replied to
  one of their posts there. It doesn't pass on: a known person's reply
  makes nobody else known. The user's own replies count, so a newcomer
  they answer stays. The order of section 8.2 holds: someone the user
  chose not to trust is unknown even where someone trusted replied to
  them, and a muted person's replies make nobody known.
- **What hidden looks like.** In collapse mode each run of hidden posts
  keeps its place in the thread as one line, "3 posts from people you
  don't know", with Show in the GUI. A run is a hidden post and the
  hidden posts after it at its depth or deeper, so a line never
  spans two places in the tree. In trusted mode hidden posts are left
  out and counted in the thread's header, where the GUI's "Show them"
  shows them all, tagged "unknown"; a hidden post with a shown reply
  under it stays as a line of its own, and the tree is drawn again for
  the posts left in, so no branch leads nowhere. In both modes threads
  started by people the user doesn't know move behind a line at the end
  of thread lists, as muted threads do (`threads` counts them below the
  list). Hidden posts are counted in thread lists (`HIDDEN` in the CLI,
  "+150" beside Replies in the GUI), in `groups` and the GUI's groups
  list, and in Browse.

Decided while building it:

- **A thread's first post is always shown** when the thread is opened:
  it is what the reader chose to open, from behind the line or not.
- **Behind the line** goes a thread whose starter is unknown and which
  has no reply left to show. A thread where the user or someone trusted
  posted has something to show, so it stays listed.
- **Hidden posts are like muted ones:** never unread, never moving a
  thread up the list, and marked read only when shown (in the GUI,
  when a revealed post scrolls into view; the CLI doesn't show them).
  Muted posts count as muted, not as unknown, in every mode.
- **Browse keeps counting everything,** and says beside each group how
  many of its posts the mode hides. Browse is for finding groups, and
  in a group the user has never read, everyone is unknown: counting
  only what the mode shows would make every new group look empty.
- **Sample people keep their keys.** The named people in the `chain`,
  `bad-vouch` and `flood` scenarios get keys made from their names, so
  the flood's Frankie is the one trusted in `bad-vouch`. Anyone can
  sign as them, which only matters on a relay on this machine.

**Speed.** The flood was measured before anything was built: with 704
threads in `test.kremvax` (about 1,500 events synced), `kremvax threads`
took 1.35 s (5.2 s in a debug build) and `kremvax groups` 1.36 s, while
`show` on the 153-post thread took 0.02 s. The trust web was not the
cause: building it and naming the authors took about 5 ms. The cause
was the store: asked for the replies to a list of threads by their ids,
nostr-sqlite joins every stored comment with its tags and looks for
each id in each, so the cost grew with the number of threads times the
number of comments. Reading a group now reads every comment once and
sorts the replies into threads in memory: `threads` and `groups` take
0.02 s (0.08 s in a debug build) in every mode, `show` 0.02 s. With the
web this cheap, it isn't kept in memory between calls. The GUI reads
the thread list and the groups again each time posts are marked read,
so this mattered most there.

The scenario: `sample-bad-actors flood` makes a thousand new keys, two
in three with a made-up profile, each posting once: 700 threads in
`test.kremvax`, 150 replies in Nova's question (some to each other,
some to Frankie's answer), and 150 in the threads already on the relay.
Nova, a newcomer nobody trusts, asks in `test.kremvax`; Frankie answers
and Nova thanks them. With Frankie trusted, collapse lists two threads
and puts 702 behind the line, and Nova's question shows Nova, Frankie
and Nova's thanks between lines of 67, 9, 13 and 61 posts from people
you don't know; trusted only leaves the three. It was run with the CLI
and in the GUI against a local relay.

## Appendix: reproducing the survey

```sh
cd spikes/discovery
cargo run --release -- survey wss://nos.lol wss://relay.primal.net
cargo run --release -- wot wss://nos.lol wss://purplepag.es hashtag
cargo run --release -- wot wss://nos.lol wss://purplepag.es comments
cargo run --release -- pow 12 16 20
cargo run --release -- count wss://nos.lol '{"kinds":[1111],"#t":["comp"]}'
```

The program is its own Cargo workspace, so it doesn't touch the main
workspace or its lock file. It only reads: it sends `REQ`, `COUNT` and
`CLOSE`, never `EVENT` or `AUTH`. Relay information documents (NIP-11)
were read with `curl -H "Accept: application/nostr+json"`.

Sources read: NIP-02, 11 (limits), 13, 29, 32, 42, 43, 45, 51, 56,
67, 70, 72, 73, 85, 89 and 7D at
[nostr-protocol/nips](https://github.com/nostr-protocol/nips); the
open topical communities draft
([damus-io/dips#4](https://github.com/damus-io/dips/pull/4), file
`05.md` as of 2026-02-10); and the open NIP pull requests for
Collaborative Directories
([nostr-protocol/nips#2354](https://github.com/nostr-protocol/nips/pull/2354)),
NIP-51 community sets
([nostr-protocol/nips#2056](https://github.com/nostr-protocol/nips/pull/2056)),
Bulletin Boards
([nostr-protocol/nips#1815](https://github.com/nostr-protocol/nips/pull/1815))
and Moderation Services
([nostr-protocol/nips#1957](https://github.com/nostr-protocol/nips/pull/1957)).
