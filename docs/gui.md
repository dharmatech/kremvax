# The graphical client

Phase 2, 2026-12-13. The crate is `crates/kremvax-gui`; the binary is
`kremvax-gui`. It is built with GPUI Kit (see
[spike-gui.md](spike-gui.md) for why): 0.13 at first, and 1.1 since
2026-12-22. 1.0 was its first stable release, and moved from a snapshot
of GPUI to the official GPUI 0.3.0. The update needed no changes here.

## Rule: it only draws state and sends commands

Everything the screens show comes from `kremvax-client` as plain data
(`GroupSummary`, `ThreadSummary`, `ThreadView`, `PostView`, `SyncReport`,
`OutboxEntry`, `RepliesToYou`, `PostList`), and every change goes through a
`Kremvax` method. Sorting, unread counts, quoting a reply, checking a
draft and reading post bodies are all in the library, with tests, so
the command-line tool and the GUI behave the same. Phase 2 added to the
library:

- `text`: post bodies (spec section 4.4), parsed into paragraphs, quotes
  and code blocks, and written out as Markdown in which nothing but the
  conventions is interpreted (below).
- `Kremvax::reply_defaults`: a reply's subject and quoted body, as fields.
- `Kremvax::me`, `Kremvax::auto_sync`/`set_auto_sync` (the `auto_sync`
  setting in `config.toml`), `Paths::resolve` (`--home`, then
  `KREMVAX_HOME`, then the usual places) and `Paths::has_identity`.
- `view::list_time` and `view::describe_event`, for lists.
- Every `Kremvax` method takes `&self`, so one `Arc<Kremvax>` serves the
  whole GUI: a sync can run while the screens read.

## Screens

`app.rs` shows the first-run screen (`welcome.rs`) until an identity
exists, then the main screen (`workspace.rs`): groups, threads and the open
thread in three resizable columns, with a status line underneath. The
right-hand column also holds the compose form (`compose.rs`) and settings
(`settings.rs`).

The first-run screen makes a new key, or takes a key from another
client: pasted into a masked field, or read from a file picked in the
desktop's file chooser (its first line that isn't blank). As soon as the
text is a key, it shows the key's npub and looks up its profile on the
relays listed (`lookup_profile`), before anything is saved. Errors about
the key never repeat it.

### Browse (Phase 3a)

The left column switches between **Subscribed** and **Browse**. Browse
draws `Kremvax::browse` (`BrowseList`): the tree of groups with Kremvax
posts. Each line is a name relative to the line above it, with its posts
and people in the last 30 days. A branch line says how many groups it
holds and counts their posts (people are left out to fit), and its
chevron folds and unfolds it; branches start folded. A name that is only
a branch with one name under it shares a line with that name
(`GroupNode::compact`), so `rec`, `rec.music` and `rec.music.bach` are
one line. Opening Browse unfolds the branches above the selected group.
Opening Browse the first time since startup runs `Kremvax::scan(None)`;
**Scan relays** runs it again. One scan runs at a time; others wait in a
queue.

Choosing a group in Browse is a peek: the middle column shows its
threads from the store, as for a subscribed group, with its activity
and a **Subscribe** button instead of Unsubscribe. Selecting a branch
unfolds it too; its header says how many groups are under it. A
top-level name, such as `comp`, is only a heading, so selecting it just
folds or unfolds it: one-word groups are other Nostr clients' hashtags,
which Browse leaves out ([why](design/dotted-groups.md)). To read one,
subscribe to it by name; **New thread** from there says at once that a
new thread needs a group with a dot. **Scan** in the header scans the
selected group and the groups under it. If neither the group nor a group
above it has been scanned since startup, the peek scans that group
first. After that, sync doesn't refresh a peeked group, since it only
asks about subscribed ones, so the header says Kremvax doesn't keep the
group up to date, beside Scan and Subscribe, and that replies to you
arrive either way. Reading a peeked thread marks its posts read, as
anywhere. Switching back to Subscribed with a peeked group selected
selects the first subscribed group.

### Latest posts

At the top of the left column, **Latest posts** draws `Kremvax::posts`
(`PostList`), the list `kremvax posts` prints
([latest-posts.md](latest-posts.md) says how it was decided): other people's
posts in the subscribed groups, newest first, and with **Include mine** the
user's own (`include_mine` in `config.toml`, `Kremvax::set_include_mine`).

- **A click shows only that post** (`Workspace::open_alone`). Its whole
  thread is read all the same, as `OpenThread` with `alone` set, and the post
  is drawn as the tree draws its chosen one (`render_chosen`), so its heart,
  its menu, its links and its older quotes work. Reply is above it, and not
  beside the post too. It isn't a third `thread_layout`: an older `kremvax`
  would refuse a `config.toml` with a value it doesn't know.
- **Only that post is marked read** (`chosen_changed`, as in the tree).
- **Show in thread** opens the thread at the post, in the layout last used,
  as a link does. **Back** finds the post alone again, since `alone` is part of
  what `Workspace::places` keeps. Going from one post of the list to another
  adds nothing there.
- **Up and Down** go through the list while the list or the post has the
  keyboard (`next_post`). When the tree is shown they are the tree's.
  `focus_reading` decides who gets the keyboard. They do nothing behind a
  draft, which a click in any list would throw away
  ([issue #6](https://github.com/dharmatech/kremvax/issues/6)).
- **The selected row** is the post the reader is at (`current_post`), so it
  follows when they move through the tree.
- **Reading the list again,** after each post read and each sync, asks for the
  posts down to the last one listed (`PostQuery::down_to`), so that new ones
  push none off its end. `Listing::set` keeps the rows in view where they are,
  unless the list is at its top. Choosing the entry from another list starts
  at the latest 50 again.
- **A click isn't lost to a sync** that ends while the post is being opened:
  `read_again` reads the post being opened (`go_to`), not the one still on the
  screen.

The clock isn't among the icons GPUI Kit puts in a program, and an icon that
is missing draws nothing and says nothing. `assets.rs` adds it: add others
there.

### One person's posts

`Workspace::show_person` lists one person's posts in the middle column
([person-posts.md](person-posts.md) says how it was decided): what `kremvax
posts --by` prints, from every group stored here, whatever the reading mode
(`PostQuery::by`). Four things call it: the name over a post, the post's ⋯
menu, an `@name` in a post, and the user's own name in the top bar.

- **It lies over the list the reader was at.** `Showing::Person` only changes
  what is drawn. `group`, `threads`, `latest` and their places in the list stay
  as they were, and `PersonPosts::from` says which list is under it (`under`).
  From one person to another, `from` stays.
- **The arrow** (`leave_person`) goes back to that list and reads it again. It
  calls neither `show_latest` nor `select_group`, which start at the top. A
  group looked into from Browse is found in Browse again. One that was
  unsubscribed from meanwhile gives way to the first subscribed group, as
  `refresh_groups` does anywhere, and the arrow names that one.
- **Rows, keys and Show more are those of Latest posts.** Both lists are a
  `Listing`, and `listing` is the one that is shown. The rows leave out the
  name.
- **Mutes:** the header counts what they leave out, and **Show** asks for it too
  (`PostQuery::muted`). A post opened then shows its text (`GoTo::reveal`).
- **The name in the top bar is a `Button`.** GPUI Kit's `TitleBar` takes a press
  on anything else as the start of moving the window, and then there is no
  click. Nothing on the right changes, and while a draft is there it keeps the
  keyboard.

### Replies to you

Under it, above the Subscribed/Browse switch, **Replies to you** draws
`Kremvax::replies_to_you` (`RepliesToYou`): the threads where someone
answered one of your posts, posted in a thread you started, or mentioned
you outside a quote (issue #7), in any group, with how many of those
posts are unread. The header counts replies and mentions apart: a
mention there is a post that only mentions you. Sync fetches them
whatever you subscribe to (issue #1: someone who posted in a group they
only looked into from Browse never saw the answer). Selecting it shows
those threads in the middle column, the one with the newest reply to
you first, each with its group beside the subject. Opening one shows
the whole thread, as a peek does, and reading it marks the replies
read. Mutes and the reading mode apply, so the header counts what they
leave out. It stays selected when switching between Subscribed and
Browse; choosing a group leaves it.

The window syncs with `Kremvax::catch_up_with`. `pace.rs` says when: a timer
looks every minute whether it is time, going by whether the window is in
front (`observe_window_activation`). `Why` says what a sync is for, and with
that how thorough it is, and whether another program's sync a moment ago
(`Kremvax::last_checked`) will do instead.

The status line says what the last sync covered (`ui::sync_news`): new
replies to you and new mentions of you, then new likes of your posts, and
nothing new in your groups, or, with no subscriptions, that nothing else
was fetched.

### Likes of your posts

Under Replies to you, **Likes** draws `Kremvax::likes_of_you`
(`LikesOfYou`): the user's posts that people like, in any group, the
latest like first ([likes.md](likes.md), section 7, says how it was
decided). It is quieter than replies on purpose: the label is never bold,
and instead of a badge there is a small grey number, of the posts with new
likes, not of the people.

Selecting it lists the posts in the middle column, in rows of two lines:
who likes the post (`LikedPost::who`: `nooga and 2 others`, the new ones
first), and under that the subject of a thread or the first words of a
reply, with the group. The tooltip is the heart's (`ui::likes_tip`), and
the header counts what mutes and the reading mode leave out. Choosing a
row opens the thread scrolled to the post, which is shaded
(`Workspace::open_at`, `OpenThread::focus`) until the thread is chosen
from a thread list or another one is opened.

Drawing the list makes the likes old news (`Kremvax::mark_likes_seen`), so
the number goes away. The posts that had new likes keep their dot and bold
names until Likes is selected again (`Workspace::fresh_likes`), though
their likes are seen by then.

After a sync that brings new likes, the status line says `nooga and 2
others liked your post.`, or, of several posts, `2 of your posts have new
likes.`

### Likes

Each post has a heart beside Reply: an outline, filled and red while the
user likes the post, with how many people do ([likes.md](likes.md) says
how it was decided). Clicking it likes the post or takes that back
(`Kremvax::like`, `unlike`), redraws the thread, and syncs at once if
background sync is on. There is no notice: the heart says it. On the
user's own posts it is grey, not a button, and only there once someone
likes the post. Deleted posts and the stubs of muted posts have none.

Whose likes count is the library's business (`PostView::likes`). The
tooltip names up to five people (`Likes::named`), the user first, then
those they trust, and counts the others, who include everyone without a
profile. On a line of its own it says what isn't counted, such as `Not
counted: 950 from people you don't know.`

A post's buttons are a block that never wraps, at the top right. The
name, date and tags wrap beside it.

### The tree

A switch in the thread's header chooses between **All posts** and
**Tree** ([thread-tree.md](thread-tree.md) says how it was decided). The
choice holds for every thread and is kept in `config.toml`
(`thread_layout`, `Kremvax::set_thread_layout`).

The tree draws the same lines as the list of all the posts
(`OpenThread::items`), so the reading mode and mutes apply in the same
way, and a run of hidden posts is one line with **Show**. `tree.rs` works
out the guides that join a line to the post it answers (`guides`, from the
depths of the lines shown). The words on it come from the library: the
start of what its author wrote (`PostView::excerpt`, which skips quotes and
the `NAME wrote:` above them), and the subject where it changes
(`ThreadView::new_subject`). `kremvax show --json` gives the same two.
Excerpts are made with the bodies, off the main thread.

- **The post under the tree** is `OpenThread::chosen`. A thread opens at
  its first new post, or at its first post when nothing is new.
- **Only that post is marked read** (`Workspace::chosen_changed`), so the
  dots and the count of new posts go down as the reader gets to each.
- **Up and Down move between posts** while the tree or the post has the
  keyboard. Choosing a thread, a line or the switch gives it to them, and
  so does leaving the compose form.
- **Switching keeps the place.** The list scrolls to the chosen post and
  shades it. The tree starts at that post while it is in view, and
  otherwise at the one at the top.
- **The tree is as high as its lines need,** up to 300 pixels or where the
  divider was last dragged. The height isn't kept between runs.

### Writing mentions

The compose form's hint says that `@name` mentions someone you trust and
a pasted npub anyone. Posting writes the mentions in the library
(`Kremvax::post_draft`, spec section 4.4). An `@name` that two people
you trust go by, equally near, stops the post with the library's
message under the form, naming both keys. After posting, a notice says
whom the post mentioned, and, as a warning, which `@words` named nobody
you trust and stayed text.

Typing `@` and a letter lists the people you trust whose names match,
nearest first (issue #8; [mention-completion.md](mention-completion.md)
says how it was decided). The library says who can be mentioned
(`Kremvax::mentionable`), whom the letters match (`Mentionable::matches`:
the start of a name, or of a word in it) and which `@word` the caret is
in (`typing`, which finds none in code, quotes and email addresses).
`completion.rs` decides when the list is there, without drawing
anything, and `compose.rs` draws it:

- Only typing opens the list. Moving the caret into an `@word` doesn't,
  so that the arrow keys still move through the text.
- Up and Down choose, Enter and Tab pick, and Escape closes the list
  until the caret leaves the word. Ctrl+Enter posts and picks nobody.
- Six people show at once, and the rest scroll. The list goes above the
  line when there is no room under it.
- The people are read when the form opens, so someone whose profile
  arrives in a sync after that is listed in the next form.

Picking someone inserts their `nostr:npub1…` link, drawn as a chip that
reads `@name ✓`, with the tooltip a mention in a post has. So two people
with one name can both be mentioned, and so can someone whose name has a
space. Posting needs nothing new for it. Every `nostr:` mention in the
body is a chip, also one pasted or in the quote of a reply: after each
change, `draw_chips` finds the links in the text again and looks up
whoever is new. A link broken by a letter typed against it is text again.

### Links to posts

[post-links.md](post-links.md) says what links between posts do and how it
was decided. **Copy link**, in a post's ⋯ menu, copies `text::post_url`.
Pasted into the compose form it is drawn as a chip, by `draw_chips` as
mentions are. In a post, `PostView::links` says what each link leads to
(`LinkedPost`), or nothing when that isn't stored here.

- **A click** (`Workspace::follow`) opens the post in its thread, as
  choosing a post in Likes does. If the reading mode hides the post, the
  line it is behind is opened, or everyone's posts are shown.
- **Back** (`Workspace::go_back`) returns to the thread open before, however
  the reader left it. `show_thread` puts the whole `OpenThread` it replaces
  in `Workspace::places`, up to 50, so Back draws it at once as it was, and
  then reads it again for what came in since. Alt+Left (Cmd+[ on a Mac) is
  watched for with `observe_keystrokes` rather than bound as an action,
  which would need something in the window to have the keyboard.
- **A post that isn't here** is offered in the notice strip, with
  **Download**. `Kremvax::download` runs in the background, one at a time.
  When it is done the post opens, unless the reader has left the thread or
  is writing: then a notice says it is here.

### Raw JSON

**View raw JSON**, in a post's ⋯ menu, shows the event the post is
(`Kremvax::raw`) in a dialog (`raw.rs`), the only dialog so far. The library
writes it (`raw::formatted`): a line for each field and for each tag, where a
general JSON formatter gives every value of a tag a line of its own. Control
characters and those that reorder text are JSON escapes there, so a post can't
make its own JSON look like something else. The text is a Markdown code block,
which can be selected like a post's. **Copy** copies what is shown.
`kremvax raw` prints the same event on one line.

The dialog colors names, strings and numbers itself (`parts`), with the
theme's colors for code. GPUI Kit can color JSON too, with its `tree-sitter`
feature, but then does it in every post's `json` code blocks. Measured on
2027-01-02 in a release build, a block of 64,000 `[` held up the window for 3
seconds, and the time grows with the square of the length. Anyone can post
that. So code in posts stays uncolored.

Alt+Left does nothing while the dialog is open.

## Runtime bridge

nostr-sdk needs tokio; GPUI has its own executor on the main thread.
`backend.rs` starts a tokio runtime on two background threads for the
life of the program. A screen runs a command with `Backend::run`: the
command's future is spawned on tokio, and a GPUI task awaits the tokio
`JoinHandle` (which works from any executor) and hands the result to the
screen. Keeping the latest task in a field and replacing it drops stale
results, such as a thread list for a group no longer selected.

`examples/bridge-spike.rs` checks it: while a 3-second tokio job and a
real sync ran, the window kept drawing at the display's rate (89 frames
in 3.0 s on a 30 Hz display).

## Post bodies

[Formatting in posts](using/formatting.md) is the list for users: change it
along with what follows.

GPUI Kit's text view parses full GitHub-flavored Markdown with math and
HTML. Kremvax bodies are plain text with a few conventions, so the
library's `text::markdown` turns a body into Markdown in which:

- the conventions become Markdown: `*em*`, `**strong**`, `` `code` ``,
  `>` quotes (nested, and code inside quotes), fenced code, bare URLs as
  autolinks;
- lists become Markdown lists. Two numbered lists in a row are written with
  `.` and `)`, or the parser would join them. GPUI Kit draws the numbers of
  a list inside another as letters (A., then a.), and we leave it at that
  (dharmatech, 2026-12-30);
- a mention (`nostr:npub1…` or `nostr:nprofile1…`, issue #7) becomes a
  link to `nostr:npub1…` whose text the GUI chooses: `@name` from the
  mentioned person's profile, then ✓ if the user trusts them, or "(not
  trusted)", and "(not the NAME you trust)" for a copy of a trusted
  person's name, as a post's header says them. Over it, a tooltip gives
  the short npub and how trust reaches them, and a click lists that
  person's posts;
- a link to a post (`nostr:nevent1…` or `nostr:note1…`) becomes a link to
  `nostr:note1…` that says `↗ Macros · Alan Kay ✓, 2026-12-23`, or `⇣ a
  post you don't have yet`. Over it, a tooltip gives the group and how
  the post starts;
- every other ASCII punctuation character is escaped, so `<b>`, `# x`,
  `|`, `$x$`, `~~` and `[a](b)` show as typed;
- line breaks are hard breaks and repeated spaces are kept.

The GUI also turns off the text view's HTML parsing
(`MarkdownExtensions::raw_html(false)`). The library's tests parse the
output with the same parser and options GPUI Kit uses (`markdown` 1.0,
GFM and math) and check that nothing else turns into structure.

Older quotes are folded (`text::markdown_folded`; section 4 of
[thread-tree.md](thread-tree.md) says why): a quote inside a quote that takes
more than three lines of about 80 characters becomes a link, **Show older
quotes**. Its URL is `kremvax-quote:` and the quote's number in the post.
No post can hold such a link of its own, since only `http`, `https`,
mentions and links to posts become links. A click opens the quote or folds it again
(`Workspace::toggle_quote`), which writes the post's Markdown anew. What is
open (`OpenThread::quotes`) is the same in both views and lasts while the
thread is open, syncs included.

Image links are shown as links, not loaded: loading an image tells its
host who is reading. An opt-in setting could come later.

The name in a mention is always the one the reader's own store gives the
key, never text the author wrote: anyone can copy a name, and a label of
the author's choosing would let a post call someone else's key by a
trusted person's name. Sync fetches the profiles of people mentioned in
new posts, so they are named even when they have written nothing here.

### Clicks on links

GPUI Kit's text view (1.1, and 1.2.0 as read in its source) takes a press
that moves by even one pixel as selecting text, and then opens no link.
dharmatech noticed: links needed several clicks where buttons needed one. So
`ui::SteadyClicks` goes around each post's text and keeps moves from it until
they add up to more than 6 pixels, less than a letter's width. A selection
still starts where the button was pressed. Checked on 2026-12-29 with XTest,
moving the pointer between press and release: without it, a link opened with
no movement and never with one pixel; with it, always up to 5.5 pixels, and
not at 30, which selects. It goes for every link in a post: URLs, links to
posts, and Show older quotes.

## Fonts

GPUI Kit's default system font lost bold text on Linux (Phase 0). The
client bundles Noto Sans and Noto Sans Mono (copied from Ubuntu's
fonts-noto packages; SIL Open Font License in `assets/fonts/OFL.txt`) and
makes them the theme's fonts. Bold now renders.

## Checking it in screenshots

GPUI can't capture its own window on Linux, and reads the mouse through
XInput2, which `XSendEvent` can't fake. XTest can, but on the desktop's
XWayland it moves the shared pointer and GNOME may ask for
remote-control permission. A private rootful Xwayland avoids both:

```sh
Xwayland :7 -hidpi -geometry 1450x950 -decorate -noreset &
env -u WAYLAND_DISPLAY DISPLAY=:7 GPUI_X11_SCALE_FACTOR=2 cargo run -p kremvax-gui -- --home /tmp/k-test &
DISPLAY=:7 python3 tools/drive-x11.py Kremvax click 240 1643 type comp.lang.lisp key Return wait 2 shot out.png
```

`env -u WAYLAND_DISPLAY` matters in a Wayland session: without it GPUI
opens the window on your desktop instead of the private X server.

The Xwayland window must have your desktop's mouse over it, or Xwayland
delivers no pointer events to the X clients inside, XTest's included:
the pointer moves, but `XQueryPointer` reports no window under it and
clicks do nothing. A new Xwayland window usually opens under the mouse,
which is why this works most of the time. If clicks stop working, move
the mouse over the Xwayland window, or start Xwayland again.
`-hidpi` matters on a scaled display: without it the X screen gets the
logical size (1920×940 here) and the window is cut down. Coordinates for
`drive-x11.py` are window pixels, the same as in its screenshots.

The README's screenshot (`docs/images/kremvax-gui.png`, 2026-12-16) was
taken this way against the `sample-showcase` example on a local relay,
with a new home subscribed to twelve of its groups, Guy Steele and Ken
Thompson trusted (the example prints their keys), and a few older
threads read with `kremvax show`. Clicking comp.lang.lisp at (140,
402), then the first thread at (800, 334), gives the picture; `--light`
keeps the theme fixed.

On a Mac, CI takes the screenshots: the `macos-screenshots` job in
`.github/workflows/ci.yml` runs `.github/scripts/gui-screenshots.sh`,
which fills a local relay with `sample-showcase`, makes a reader
identity with the `kremvax` command-line tool, and captures the
first-run screen and the main screen, light and dark, with macOS's
`screencapture`. Each run keeps them for 30 days as `macos-screenshots`
(`gh run download RUN -n macos-screenshots`). It can't click, so the
main screen shows the first subscribed group and no open thread. After
the same builds as the job, the script runs on Linux too, against the
private Xwayland above:

```sh
env -u WAYLAND_DISPLAY DISPLAY=:7 GPUI_X11_SCALE_FACTOR=2 \
  CAPTURE="python3 tools/drive-x11.py Kremvax shot" \
  .github/scripts/gui-screenshots.sh /tmp/shots
```

Checked this way, against a local relay with throwaway identities: first
run with the public relays removed, subscribe, sync, the thread list, a
28-post thread eight levels deep (guide lines, changed subject, quotes,
code block, HTML shown as text, deleted placeholder), posts marked read
as they scroll into view, a reply and a new thread, "not sent yet" with
background sync off, a validation error, sync details with an
unreachable relay, unsubscribe, settings, and both themes. The other
side of the discussion was the `kremvax` command-line tool. Browse was
checked against the sample-groups example: the tree folded and
unfolded by chevron and by selection, compacted lines, a branch with
threads of its own, switching to Subscribed and back,
the header's Scan, and both themes. Trust (step 2 of the trust roadmap)
was checked against the sample-groups and sample-bad-actors impersonator
examples: the check beside the real author in the thread list and the
"trusted" tag on their posts, with neither on the copy; Trust and
Untrust in the ⋯ menu, the notice with the key and Undo; and in
Settings, a name two people use refused with both keys, a pasted npub
shown as "no profile yet" until a sync names it, Untrust on each row,
and one trust list waiting in Details after several changes. Trusting
the copy, from its menu or by pasting its npub, warns that another Ada
is trusted, with both keys; the warning notice wraps and keeps Undo in
reach. The copy's posts carry "not the Ada you trust", and its thread a
warning sign in the list. Trust that spreads (step 3) was checked
against the sample-bad-actors bad-vouch example at depth 3: "trusted
via Frankie" and "trusted via Frankie → Rex" tags, the path tooltip;
Don't trust in the ⋯ menu, checked while it holds, the notice saying
how many people lost trust with Undo, the "not trusted" tag and the
crossed circle in the thread list; Undo after trusting someone not
trusted puts the "don't trust" back; and in Settings the depth radio
buttons (going deeper syncs), Trusted through others with Don't trust
on each row, and Not trusted with Remove. Trusting a copy of someone
trusted through Frankie warns with "trusted via Frankie". Reading modes
(step 4) were checked against the sample-bad-actors flood example, with
Frankie trusted: 704 threads in Show; in Collapse two threads, a line
for the 702 started by people you don't know (Show lists them, dimmed),
"+150" beside Replies and crossed-eye counts in the groups list; Nova's
question with each run as one line in its place, and Show opening a run
of nine posts tagged "unknown"; Hide leaving Nova, Frankie and Nova's
thanks, with Show them revealing all 150 and scrolling through them;
the reading mode changed from Settings moving the switch; and Browse
counting the hidden posts beside each group and branch. Replies to you
(issue #1) were checked with two identities on a local relay: one that
subscribes to nothing posts in `test.kremvax` after looking into it,
the other answers from the command-line tool, and Sync on the first
brings the count beside **Replies to you** and "1 new reply to you" in
the status line; the entry lists the thread with its group, opening it
shows the reply and clears the count, and it stays selected across the
Subscribed/Browse switch. Peeking at `test.kremvax` in Browse shows the
note that Kremvax doesn't keep it up to date. Mentions (issue #7) were
checked with a thread that mentions a trusted nooga, a copy with the same
name, a key with no profile, nooga again in a quote, and a link in code:
`@nooga ✓` (the check mark comes from a fallback font, which works),
`@nooga (not the nooga you trust)`, a short npub, and the code as typed,
with the tooltips over each. Writing them was checked with four
identities: a reply from the compose form naming two trusted people and
one nobody trusts (the amber notice, the links in the posted reply), the
mention arriving in a window subscribed to nothing (status line, count,
"1 mention in 1 thread"), and `@nooga` once two trusted people go by
nooga (the red message under the form, nothing posted). Completing names
(issue #8) was checked with eleven trusted people, two of them called
nooga, and two more trusted through one of them: the list scrolled by
key and by wheel, picks by Enter, Tab and mouse, undo, Escape, the chips
and their tooltips in a quote and in new text, an `@word` that wraps to
the next line while it is listed, a window too short for the list to go
under the line, Ctrl+Enter with the list open, and both themes. Likes
were checked against the sample-bad-actors like-flood example: liking a
post and taking that back, the tooltip with names, with only a count,
and with likes left out, 1755 likes gone in Collapse, the grey count on
the user's own post, both themes, and the narrowest window, where the
first try pushed ⋯ onto a line of its own. Likes of your posts were
checked with six identities, one of which subscribes to nothing: the
number beside Replies to you's badge, the list, its tooltip and its dot,
a thread opened at a post far down, a like taken back and made again, a
flood on one post (`like-flood --post`) in Show and in Collapse, the dark
theme, and the narrowest window. The first try had too little room for
the count of a flood. Latest posts was checked with the showcase, posts for
the user and a group with a name of 42 letters: a post alone and in its
thread, Back, the keys, Show more, Include mine, the tooltips, both themes,
the narrowest window, and three floods in Show and in Hide. What a relay missed was checked with three local
relays, one up, one down and one that refuses posts: both of the others
under **Not on every relay yet** in Details, the refusal's reason, the
line gone once the relay that was down is back and has the posts, and
gone for the other when it is removed in Settings.

## Tests of the screens

The tests in `compose.rs` and `workspace.rs` drive the real form and the
main screen in a window that is never shown, with GPUI Kit's `test-support` feature (a dev-dependency only):
they press keys and read the text and its chips, or which post is chosen
in the tree and which are read. They can't see how it looks, but they tell
whether an update of GPUI Kit breaks the keys, the chips or undo. Commands
run on tokio's threads, which GPUI's test clock doesn't wait for, so the
tests draw frames until the result is there (`wait_until`). Press `secondary-…` for Ctrl, which is Cmd on a
Mac.

## GPUI Kit notes from Phase 2

- Title bars: the window asks the desktop to draw its title bar
  (server-side decorations). GNOME on Wayland never does (it doesn't
  implement the xdg-decoration protocol), so GPUI falls back to
  client-side decorations, and GPUI Kit's `TitleBar` at the top of each
  screen draws the window buttons and moves the window. Desktops that
  do draw title bars (KDE and other compositors with xdg-decoration,
  and X11 window managers) give the native one, and `TitleBar` is then
  a toolbar under it, holding the main commands, without window
  buttons. A native GNOME look would need libdecor, which GPUI doesn't
  use.

- `when` and other fluent helpers need
  `use gpui_kit::prelude::FluentBuilder`.
- In edition 2024, a helper `fn render_x(&self, cx: &mut Context<Self>)
  -> impl IntoElement` captures `cx` in its return type, so two such
  calls in one render can't both borrow it. The helpers return
  `AnyElement` instead.
- `uniform_list` rows are as wide as their content unless given
  `w_full()`, which misaligns columns.
- The component library's `TextView` sets raw HTML through
  `markdown_extensions(MarkdownExtensions::default().raw_html(false))`,
  and opens links in the browser by default.
- `TextareaState::set_value` leaves the cursor at the start;
  `set_selected_range(end..end)` moves it after a quote.
- The list's quirks from Phase 0 still apply; the thread view uses
  `reset_with_uniform_height`.
- The rows of a `uniform_list` don't take text styles from the elements
  around it: set `text_sm()` and the like on the row.
- The completion menu (`CompletionProvider`) works only in the code
  editor (`EditorState`), which refuses chips (inline tokens), so the
  list of names is Kremvax's own. `range_to_bounds` says where to put it,
  as of the last frame drawn: after an edit it takes one more frame.
- `capture_action` on a parent sees Up, Down, Enter, Tab
  (`IndentInline`) and Escape before the text area does.
- `set_tokens` replaces the chips without a step in the undo history,
  and refuses while an input method is composing or when a chip would
  surround the caret. `begin_undo_group` makes several edits one step.

## Not done yet

- Collapsing branches of a thread (the spike had it; it needs each
  post's number of descendants from the library).
- Keyboard navigation beyond Up and Down in the tree and in Latest posts
  (next unread, page down) and a scrollbar on the thread.
- Times are in UTC, as in the command-line tool.
- Windows (Phase 5). The Mac build is new and hasn't been tried on a
  real Mac; see [macos.md](macos.md).
- **Choose file…** on the first-run screen was not tried: under the
  private Xwayland used for screenshots, the desktop portal's file
  chooser would open on the desktop instead. Reading the chosen file has
  a unit test, and pasting was seen working.
