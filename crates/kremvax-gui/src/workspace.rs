//! The main screen: groups, the selected group's threads, and the open
//! thread (or the compose and settings panes) in three columns, with the
//! sync status underneath.
//!
//! The left column shows either the subscribed groups or Browse: the
//! tree of every group seen so far, with how active each is. Branches
//! start folded and count everything under them. Selecting a group in
//! Browse shows its threads without subscribing (a peek), scanning it first
//! if it has not been scanned since Kremvax started. Sync doesn't refresh a
//! peeked group, and its header says so, beside Scan and Subscribe. A
//! top-level name, such as `comp`, is only a heading: selecting it folds or
//! unfolds it. Groups with such a name belong to other Nostr clients, and
//! are read by subscribing to them by name.
//!
//! At the top, **Latest posts** lists posts rather than threads: what other
//! people wrote in all the subscribed groups, newest first, and with Include
//! mine the user's own too. Choosing one shows that post alone, and marks
//! only it read. Show in thread shows the whole thread at that post, and Back
//! returns. The up and down keys move through the list.
//!
//! The name over a post, an `@name` in one, the post's menu and the user's own
//! name at the top each list **one person's posts** in the same way: every one
//! stored here, in any group, whatever the reading mode. An arrow above that
//! list leads back to the list the reader came from, as they left it. Mutes
//! still apply, and the list says so and offers to show what they leave out.
//!
//! Above the switch, **Replies to you** lists the threads holding replies
//! to the user's posts, posts in threads they started, and posts that
//! mention them, in any group,
//! subscribed or not, with how many are unread. Sync fetches them however
//! few groups the user subscribes to; opening one shows its thread as a
//! peek does.
//!
//! Below it, **Likes** lists the user's posts that people like, the latest
//! like first, with who and how many. It is quieter than replies: a small
//! grey count of the posts with new likes, which opening the list clears.
//! Choosing a post opens its thread there.
//!
//! Each post has a heart that likes it, filled while the user does, with
//! how many people like it, named in a tooltip. Likes count for the people
//! whose posts the thread would show: not for muted people, nor for people
//! the reading mode hides. A like is public, and sent like a post.
//!
//! Each post also has a menu for trusting, not trusting or muting its author,
//! or muting the thread. People you trust are marked "trusted" beside
//! their name, and people you trust through others "trusted via NAME",
//! with the whole path in a tooltip; people you chose not to trust are
//! marked "not trusted". The marks go by key, so someone who copies a
//! trusted person's name and profile doesn't get them, and is tagged "not
//! the NAME you trust" instead. Trusting publishes your trust list at the
//! next sync; not trusting is kept on this computer. Muted
//! threads move to the end of the thread list, behind a line that shows
//! them; a muted person's replies become one-line stubs that can be
//! shown. Muting publishes nothing.
//!
//! The reading mode, switched above the thread list or in Settings,
//! decides what is shown of people you don't know: everyone, or their
//! posts collapsed into one line for each run (with Show), or only people
//! you trust and the people they reply to. In the last two, threads
//! started by people you don't know move behind a line at the end of the
//! thread list, and what is hidden is counted there, in the thread's
//! header, in the groups list and in Browse.
//!
//! A switch in the thread's header chooses between all its posts, one
//! after another, and the tree: one line for each post, showing who
//! answers whom, with one post under it to read. Click a line, or move
//! with the up and down keys. A post is read once it has been shown there.
//!
//! A post can link to another ("Copy link" in a post's menu, pasted into a
//! new one). The link shows the subject and author of the reader's own copy,
//! and clicking it opens that post in its thread. Back, in the thread's
//! header, and Alt+Left return to what was open before, where the reader
//! left it. A link to a post that isn't stored here says so, and clicking it
//! asks first, in a notice, before a download.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable, TitleBar, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::raw::formatted;
use kremvax_client::text::Linked;
use kremvax_client::{
    Author, BrowseList, Downloaded, EventId, Fetched, GroupName, GroupNode, GroupSummary, Kremvax,
    LikesOfYou, ListedPost, Missed, Mute, Muted, OutboxEntry, PostList, PostQuery, PostView,
    PublicKey, ReadingMode, RepliesToYou, Result, ScanReport, Shown, SyncOptions, SyncReport,
    ThreadLayout, ThreadSummary, ThreadView, Timestamp, text, view,
};

use crate::backend::Backend;
use crate::compose::{Compose, ComposeEvent};
use crate::pace;
use crate::raw;
use crate::settings::{Settings, SettingsEvent};
use crate::tree::{self, Guide};
use crate::ui::{self, SteadyClicks};

/// Indentation per level of the thread tree.
const INDENT: f32 = 20.0;
/// Widest a post's text gets, for comfortable reading.
const MAX_BODY_WIDTH: f32 = 760.0;
/// Height of the line with a post's author, which its buttons are centered
/// on.
const NAME_LINE: f32 = 26.0;
/// Height of a row in the thread list.
const THREAD_ROW: f32 = 30.0;
/// How many posts a list of posts has at first, and how many more Show more
/// adds.
const LATEST: usize = 50;
/// Height of a row in such a list.
const LATEST_ROW: f32 = 50.0;
/// Height of a row in the list of the user's posts that people like.
const LIKED_ROW: f32 = 44.0;
/// Width of its column of counts: room for a heart and four digits.
const LIKED_COUNT: f32 = 60.0;
/// Posts written in this many days count as recent in Browse.
const RECENT_DAYS: u64 = 30;
/// Indentation per level of the Browse tree.
const BROWSE_INDENT: f32 = 16.0;
/// The narrowest the three columns get, whether the window is narrowed
/// or a divider dragged. Together they make the window's minimum width
/// (900, in lib.rs), so all three always fit. The groups column keeps
/// the Subscribed/Browse switch whole, and a name like
/// nostr.apps.kremvax with its count.
const GROUPS_MIN_WIDTH: f32 = 220.0;
/// The thread list's From, Replies and Latest columns take 310 of this,
/// leaving the subject some room.
const THREADS_MIN_WIDTH: f32 = 380.0;
/// Room for a post's header line: picture, name, date, "new", likes, Reply
/// and the menu.
const THREAD_MIN_WIDTH: f32 = 300.0;
/// Height of the tree above the post being read, until the divider is
/// dragged. A thread with fewer lines than fit gets only what it needs.
const TREE_HEIGHT: f32 = 300.0;
/// The least height of the tree, and of the post under it.
const TREE_MIN_HEIGHT: f32 = 60.0;
const POST_MIN_HEIGHT: f32 = 120.0;
/// How many threads Back can return through.
const PLACES: usize = 50;

pub struct Workspace {
    backend: Backend,
    me: Option<Author>,
    groups: Vec<GroupSummary>,
    /// The latest posts.
    latest: Listing,
    /// The last person whose posts were listed.
    person: Option<PersonPosts>,
    /// Has the keyboard while the reader moves through a list of posts.
    posts_focus: FocusHandle,
    /// The same, after a click in the post shown alone.
    alone_focus: FocusHandle,
    /// `None` until first read from the store.
    replies: Option<RepliesToYou>,
    /// The user's posts that people like; `None` until first read.
    likes: Option<LikesOfYou>,
    /// The posts that had new likes since Likes was last selected. They
    /// stay marked in the list, though seeing it made the likes old news.
    fresh_likes: HashSet<EventId>,
    likes_scroll: UniformListScrollHandle,
    showing: Showing,
    sidebar: Sidebar,
    browse: BrowseState,
    group: Option<GroupName>,
    /// The selected group's threads, muted ones included.
    threads: Vec<ThreadSummary>,
    /// What the thread list shows, worked out from `threads`.
    thread_rows: Vec<ThreadRow>,
    /// A relay may have older threads of the selected group.
    may_have_older: bool,
    /// The group whose older threads are being fetched.
    fetching_older: Option<GroupName>,
    /// The muted threads are listed too.
    show_muted: bool,
    /// The threads the reading mode moves to the end are listed too.
    show_unknown: bool,
    /// Some thread has replies the reading mode hides, so the Replies
    /// column counts them too.
    unknown_column: bool,
    thread_scroll: UniformListScrollHandle,
    open: Option<OpenThread>,
    /// The post being opened, until its thread has been read.
    go_to: Option<GoTo>,
    /// What was open before, the latest last, as the reader left it.
    places: Vec<Place>,
    /// The post being downloaded.
    downloading: Option<EventId>,
    /// How the open thread is shown.
    layout: ThreadLayout,
    tree_scroll: UniformListScrollHandle,
    /// Has the keyboard while the reader moves through the tree.
    tree_focus: FocusHandle,
    /// How high the reader likes the tree.
    tree_height: Pixels,
    pane: Pane,
    /// Lets clicks on links in posts go through.
    clicks: SteadyClicks,
    subscribe: Entity<InputState>,
    sync: SyncState,
    notice: Option<Notice>,
    _subscriptions: Vec<Subscription>,
    tasks: Tasks,
}

/// What the middle column lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Showing {
    /// The threads of `group`, if one is selected.
    Group,
    /// The latest posts in the subscribed groups; `group` is `None`.
    Latest,
    /// The threads holding replies to the user; `group` is `None`.
    Replies,
    /// The user's posts that people like; `group` is `None`.
    Likes,
    /// The posts of `person`, over the list they were opened from. `group`
    /// and `threads` are still that one's.
    Person,
}

/// A list of posts, newest first, and where the reader is in it.
struct Listing {
    /// `None` until first read.
    list: Option<PostList>,
    /// How many were asked for. There are more once others came in above
    /// them.
    count: usize,
    scroll: UniformListScrollHandle,
}

impl Listing {
    fn new() -> Self {
        Self {
            list: None,
            count: LATEST,
            scroll: UniformListScrollHandle::new(),
        }
    }

    fn posts(&self) -> &[ListedPost] {
        self.list.as_ref().map_or(&[], |l| &l.posts)
    }

    /// Take on the posts just read. Where the reader has scrolled down the
    /// list, it stays at what they see, whatever came in above. At its top,
    /// they see what came in. Nor is there a place to stay at when all of it
    /// has gone, as the reading mode can do.
    fn set(&mut self, new: PostList) {
        let top = -self.scroll.0.borrow().base_handle.offset().y;
        if let Some(old) = &self.list
            && top > Pixels::ZERO
        {
            let first = (top / px(LATEST_ROW)) as usize;
            let moved = old
                .posts
                .iter()
                .enumerate()
                .skip(first)
                .find_map(|(was, p)| {
                    let is = new.posts.iter().position(|q| q.id == p.id)?;
                    Some(is as f32 - was as f32)
                });
            self.scroll_to(match moved {
                Some(rows) => top + px(rows * LATEST_ROW),
                None => Pixels::ZERO,
            });
        }
        self.list = Some(new);
    }

    /// Scroll to `top` pixels down.
    fn scroll_to(&self, top: Pixels) {
        let list = self.scroll.0.borrow();
        list.base_handle.set_offset(point(Pixels::ZERO, -top));
    }
}

/// One person's posts, and the way back from them.
struct PersonPosts {
    /// Who: the key says it, and the name and the marks go with it.
    author: Author,
    /// The user muted them.
    muted: bool,
    posts: Listing,
    /// What mutes leave out is listed too.
    show_muted: bool,
    /// The list they were opened from, which the arrow leads to. Never
    /// another person's.
    from: Showing,
    /// That is a group the user looked into from Browse without following it.
    peeked: bool,
}

/// A post to open, and how.
#[derive(Clone, Copy)]
struct GoTo {
    post: EventId,
    /// Show only that post, not its thread around it.
    alone: bool,
    /// Show its text though the user muted its author.
    reveal: bool,
}

/// A message under the top bar.
struct Notice {
    text: String,
    tone: Tone,
    button: Option<NoticeButton>,
}

/// What a notice offers, besides being dismissed.
#[derive(Clone)]
enum NoticeButton {
    Undo(Undo),
    /// Ask the relays for a post a link leads to.
    Download(EventId),
    /// The same, once they were asked and didn't have it.
    TryAgain(EventId),
    /// Open a post that was downloaded.
    Open(EventId),
}

/// How a notice is colored.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Info,
    /// Done, but worth a second look.
    Warning,
    Error,
}

/// Something the reader can do from a post's menu and undo.
#[derive(Clone, Copy)]
enum Change {
    Mute(Mute),
    Trust(PublicKey),
    Distrust(PublicKey),
}

/// What the notice's Undo button does after a change.
#[derive(Clone)]
struct Undo {
    change: Change,
    /// Make the change (true) or take it back (false).
    on: bool,
    /// Who or what, for the next notice.
    label: String,
}

/// A line of the thread list.
#[derive(Clone, Copy)]
enum ThreadRow {
    /// `threads[ix]`.
    Thread(usize),
    /// The line that shows or hides the muted threads, with their number.
    Muted(usize),
    /// The line that shows or hides the threads started by people the user
    /// doesn't know, with their number.
    Unknown(usize),
    /// The line that offers to fetch older threads.
    Older,
}

/// What the right-hand column shows.
enum Pane {
    Thread,
    Compose {
        view: Entity<Compose>,
        _events: Subscription,
    },
    Settings {
        view: Entity<Settings>,
        _events: Subscription,
    },
}

/// What the left column shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sidebar {
    Subscribed,
    Browse,
}

#[derive(Default)]
struct BrowseState {
    /// `None` until first read from the store.
    list: Option<BrowseList>,
    scanning: bool,
    /// Scans asked for while another ran: `None` scans everything.
    queued: Vec<Option<GroupName>>,
    /// The scan of everything has been started since Kremvax started.
    scanned_everything: bool,
    /// Prefixes scanned since Kremvax started, so that peeking at a group
    /// scans it only once.
    scanned: HashSet<GroupName>,
    last: Option<LastScan>,
    /// Branches unfolded.
    open: HashSet<GroupName>,
}

enum LastScan {
    Done { at: Timestamp, report: ScanReport },
    Failed { at: Timestamp, error: String },
}

/// Work in flight whose result only matters if it is the latest: starting
/// another drops the older one's result. Other commands are detached.
#[derive(Default)]
struct Tasks {
    groups: Option<Task<()>>,
    browse: Option<Task<()>>,
    scan: Option<Task<()>>,
    threads: Option<Task<()>>,
    thread: Option<Task<()>>,
    sync: Option<Task<()>>,
    _timer: Option<Task<()>>,
}

/// Why the window syncs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Why {
    /// It is time, or the user came back to the window.
    Time,
    /// The user did something that others should see, such as a post.
    Change,
    /// The user asked for it.
    Asked,
    /// The user asked for everything in full.
    Whole,
}

impl Why {
    fn options(self, now: Timestamp) -> SyncOptions {
        SyncOptions {
            whole_after: match self {
                Self::Whole => Duration::ZERO,
                _ => pace::whole_after(now),
            },
            by_timer: self < Self::Asked,
            ..SyncOptions::default()
        }
    }
}

struct SyncState {
    running: bool,
    /// Another sync was asked for while one ran, such as after posting.
    again: Option<Why>,
    /// When the last one began.
    began: Option<Timestamp>,
    /// Whether the user has the window in front. It opens there, and not
    /// every desktop says so.
    in_front: bool,
    last: Option<LastSync>,
    outbox: Vec<OutboxEntry>,
    /// Relays that lack something another relay has.
    missed: Vec<Missed>,
    details: bool,
}

impl Default for SyncState {
    fn default() -> Self {
        Self {
            running: false,
            again: None,
            began: None,
            in_front: true,
            last: None,
            outbox: Vec::new(),
            missed: Vec::new(),
            details: false,
        }
    }
}

enum LastSync {
    Done {
        at: Timestamp,
        report: SyncReport,
    },
    Failed {
        at: Timestamp,
        error: String,
    },
    /// Another program did it, such as `kremvax sync` in a terminal, so that
    /// there was no need to. The window shows what that brought.
    Elsewhere {
        at: Timestamp,
    },
}

/// Sync, unless it is only that time has passed, nothing waits to be sent,
/// and another program has just done it.
async fn sync(kremvax: &Kremvax, why: Why) -> Result<LastSync> {
    let now = Timestamp::now();
    if why == Why::Time
        && let Some(at) = kremvax.last_checked()?
        && pace::just_now(Some(at), now)
        && kremvax.outbox()?.is_empty()
    {
        return Ok(LastSync::Elsewhere { at });
    }
    let report = kremvax.catch_up_with(&why.options(now)).await?;
    let at = Timestamp::now();
    Ok(LastSync::Done { at, report })
}

/// What no relay has yet, and the relays that lack something another has.
fn unsent(kremvax: &Kremvax) -> Result<(Vec<OutboxEntry>, Vec<Missed>)> {
    Ok((kremvax.outbox()?, kremvax.missed()?))
}

/// A thread the reader left, for Back.
struct Place {
    open: OpenThread,
    /// How it was shown.
    layout: ThreadLayout,
}

/// The thread being read.
struct OpenThread {
    view: ThreadView,
    /// One for each post.
    rows: Rc<Vec<PostRow>>,
    /// What the list shows: posts, and lines for posts the reading mode
    /// hides.
    items: Rc<RefCell<Vec<Item>>>,
    list: ListState,
    seen: Rc<RefCell<Seen>>,
    /// Posts by muted people that the reader chose to show.
    revealed: Rc<RefCell<HashSet<EventId>>>,
    /// Lines of hidden posts that the reader opened, by their first post.
    opened: HashSet<EventId>,
    /// Older quotes that the reader opened: each one's post, and its number
    /// in it.
    quotes: HashSet<(EventId, usize)>,
    /// Every post the reading mode hides is shown, as in Show everyone.
    show_hidden: bool,
    /// The post the thread was opened at, which is marked.
    focus: Option<EventId>,
    /// The post the tree shows.
    chosen: EventId,
    /// Only that post is shown, whatever the layout.
    alone: bool,
}

impl OpenThread {
    fn row(&self, id: EventId) -> Option<&PostRow> {
        self.rows.iter().find(|r| r.post.id == id)
    }

    /// The line `id` is on, unless the reading mode hides it.
    fn line_of(&self, id: EventId) -> Option<usize> {
        self.items
            .borrow()
            .iter()
            .position(|item| matches!(item, Item::Post(i) if self.rows[*i].post.id == id))
    }

    /// The post the reader is at among all the posts: the chosen one while
    /// it is in view, and otherwise the one at the top.
    fn post_in_view(&self) -> EventId {
        let view = self.list.viewport_bounds();
        let in_view = self
            .line_of(self.chosen)
            .and_then(|ix| self.list.bounds_for_item(ix))
            .is_some_and(|b| b.top() >= view.top() && b.top() < view.bottom());
        if in_view {
            return self.chosen;
        }
        let top = self.list.logical_scroll_top().item_ix;
        self.items
            .borrow()
            .iter()
            .skip(top)
            .find_map(|item| match item {
                Item::Post(i) => Some(self.rows[*i].post.id),
                Item::Hidden { .. } => None,
            })
            .unwrap_or(self.chosen)
    }

    /// Draw a post's body again, with the older quotes that are open.
    fn redraw_body(&self, id: EventId) {
        if let Some(row) = self.row(id)
            && let Some(body) = &row.post.body
        {
            let open = |n| self.quotes.contains(&(id, n));
            *row.markdown.borrow_mut() = Some(body_markdown(&row.post, body, open).into());
        }
    }

    /// Measure a post again among all the posts, as its height changed.
    fn remeasure(&self, id: EventId) {
        if let Some(ix) = self.line_of(id) {
            self.list.remeasure_items(ix..ix + 1);
        }
    }

    /// Put the chosen post at the top of all the posts, and mark it, to be
    /// found where the list can't put it at the top.
    fn show_chosen(&mut self) {
        self.focus = Some(self.chosen);
        if let Some(item_ix) = self.line_of(self.chosen) {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
        }
    }

    /// Whether a post is still new to the reader. The thread isn't read
    /// from the store again for each post they get to.
    fn is_new(&self, post: &PostView) -> bool {
        post.unread && !self.seen.borrow().marked.contains(&post.id)
    }
}

/// A line of the open thread.
#[derive(Clone)]
enum Item {
    /// `rows[ix]`.
    Post(usize),
    /// Posts the reading mode hides, by their places in `rows`, drawn as
    /// one line at `depth`. When `open`, the posts follow it.
    Hidden {
        posts: Rc<[usize]>,
        depth: usize,
        open: bool,
    },
}

/// The lines of `view` as the reading mode shows them, with the lines
/// in `opened` open, or every post when `show_hidden`.
fn thread_items(view: &ThreadView, opened: &HashSet<EventId>, show_hidden: bool) -> Vec<Item> {
    if show_hidden {
        return (0..view.posts.len()).map(Item::Post).collect();
    }
    let mut out = Vec::new();
    for line in view.lines() {
        match line.shown {
            Shown::Post(i) => out.push(Item::Post(i)),
            Shown::Hidden(posts) => {
                let open = opened.contains(&view.posts[posts[0]].id);
                out.push(Item::Hidden {
                    posts: posts.clone().into(),
                    depth: line.depth,
                    open,
                });
                if open {
                    out.extend(posts.into_iter().map(Item::Post));
                }
            }
        }
    }
    out
}

/// A post with what drawing it needs, worked out once.
struct PostRow {
    post: PostView,
    /// The body as Markdown for the text view, or `None` if deleted. It
    /// changes when an older quote in it is opened or folded.
    markdown: RefCell<Option<SharedString>>,
    /// The start of what its author wrote, for its line in the tree.
    excerpt: SharedString,
    /// The subject, where it is not that of the post it answers.
    new_subject: Option<SharedString>,
    color: Hsla,
    date: SharedString,
}

/// A post's body, made ready to draw.
struct Body {
    markdown: String,
    excerpt: String,
}

/// Unread posts that have been drawn, waiting to be marked read.
#[derive(Default)]
struct Seen {
    marked: HashSet<EventId>,
    pending: Vec<EventId>,
    scheduled: bool,
}

impl Workspace {
    pub fn new(backend: Backend, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscribe = cx.new(|cx| InputState::new(window, cx).placeholder("Group name"));
        let subscriptions = vec![
            cx.subscribe_in(&subscribe, window, |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.subscribe(window, cx);
                }
            }),
            // Not a key binding, which would need something in the
            // window to have the keyboard.
            cx.observe_keystrokes(|this, event, window, cx| {
                let Modifiers {
                    alt,
                    control,
                    shift,
                    platform,
                    ..
                } = event.keystroke.modifiers;
                let alone = |key: bool, others: [bool; 3]| key && !others.contains(&true);
                let back = match event.keystroke.key.as_str() {
                    "[" if cfg!(target_os = "macos") => alone(platform, [alt, control, shift]),
                    "left" => alone(alt, [platform, control, shift]),
                    _ => false,
                };
                // Not behind a dialog, where nobody would see it.
                if back && event.action.is_none() && !window.has_active_dialog(cx) {
                    this.go_back(window, cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.front_changed(window.is_window_active(), cx);
            }),
        ];
        let layout = backend.kremvax().thread_layout();
        let mut this = Self {
            backend,
            me: None,
            groups: Vec::new(),
            latest: Listing::new(),
            person: None,
            posts_focus: cx.focus_handle(),
            alone_focus: cx.focus_handle(),
            replies: None,
            likes: None,
            fresh_likes: HashSet::new(),
            likes_scroll: UniformListScrollHandle::new(),
            showing: Showing::Group,
            sidebar: Sidebar::Subscribed,
            browse: BrowseState::default(),
            group: None,
            threads: Vec::new(),
            thread_rows: Vec::new(),
            may_have_older: false,
            fetching_older: None,
            show_muted: false,
            show_unknown: false,
            unknown_column: false,
            thread_scroll: UniformListScrollHandle::new(),
            open: None,
            go_to: None,
            places: Vec::new(),
            downloading: None,
            layout,
            tree_scroll: UniformListScrollHandle::new(),
            tree_focus: cx.focus_handle(),
            tree_height: px(TREE_HEIGHT),
            pane: Pane::Thread,
            clicks: SteadyClicks::default(),
            subscribe,
            sync: SyncState::default(),
            notice: None,
            _subscriptions: subscriptions,
            tasks: Tasks::default(),
        };
        this.refresh_me(cx);
        this.refresh_groups(cx);
        this.refresh_outbox(cx);
        this.tasks._timer = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(pace::TICK).await;
                let alive = this.update(cx, |this, cx| {
                    if pace::is_due(this.sync.in_front, this.sync.began, Timestamp::now()) {
                        this.sync_by_itself(Why::Time, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        this.sync_by_itself(Why::Time, cx);
        this
    }

    // --- Commands ----------------------------------------------------------

    fn report(&mut self, error: impl ToString, cx: &mut Context<Self>) {
        self.notice = Some(Notice {
            text: ui::sentence(&error.to_string()),
            tone: Tone::Error,
            button: None,
        });
        cx.notify();
    }

    fn refresh_me(&mut self, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            |k| async move { k.me().await },
            |this, result, cx| match result {
                Ok(me) => {
                    this.me = Some(me);
                    cx.notify();
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    /// Read the subscribed groups, the replies to the user and the likes of
    /// their posts, with their counts.
    fn refresh_groups(&mut self, cx: &mut Context<Self>) {
        self.tasks.groups = Some(self.backend.run(
            cx,
            |k| async move {
                let groups = k.groups().await?;
                let replies = k.replies_to_you().await?;
                Ok::<_, kremvax_client::Error>((groups, replies, k.likes_of_you().await?))
            },
            |this, result, cx| match result {
                Ok((groups, replies, likes)) => {
                    this.groups = groups;
                    this.replies = Some(replies);
                    this.set_likes(likes, cx);
                    // In Browse, the selected group may be one being peeked at.
                    let peeked =
                        this.sidebar == Sidebar::Browse || this.person().is_some_and(|p| p.peeked);
                    if this.under() == Showing::Group && !this.follows_selected() && !peeked {
                        this.select_first(cx);
                    }
                    cx.notify();
                }
                Err(e) => this.report(e, cx),
            },
        ));
    }

    fn is_subscribed(&self, group: &GroupName) -> bool {
        self.groups.iter().any(|g| &g.group == group)
    }

    /// Whether a group is selected that the user follows.
    fn follows_selected(&self) -> bool {
        self.group.as_ref().is_some_and(|g| self.is_subscribed(g))
    }

    /// Select the first subscribed group, if there is one, in place of the
    /// selected one. Under a person's posts, they stay listed.
    fn select_first(&mut self, cx: &mut Context<Self>) {
        self.set_group(self.groups.first().map(|g| g.group.clone()));
        if self.showing == Showing::Group {
            self.refresh_threads(cx);
        }
    }

    fn show_subscribed(&mut self, cx: &mut Context<Self>) {
        self.sidebar = Sidebar::Subscribed;
        if self.showing == Showing::Group && !self.follows_selected() {
            self.select_first(cx);
        }
        cx.notify();
    }

    /// Show Browse, unfolded down to the selected group. The first time,
    /// scan every group as well.
    fn show_browse(&mut self, cx: &mut Context<Self>) {
        self.sidebar = Sidebar::Browse;
        if let Some(group) = &self.group {
            let mut above = group.lineage();
            above.pop();
            self.browse.open.extend(above);
        }
        self.refresh_browse(cx);
        if !self.browse.scanned_everything {
            self.start_scan(None, cx);
        }
        cx.notify();
    }

    fn refresh_browse(&mut self, cx: &mut Context<Self>) {
        if self.sidebar != Sidebar::Browse && self.browse.list.is_none() {
            return;
        }
        self.tasks.browse = Some(self.backend.run(
            cx,
            |k| async move { k.browse(None, RECENT_DAYS).await },
            |this, result, cx| match result {
                Ok(list) => {
                    this.browse.list = Some(list);
                    cx.notify();
                }
                Err(e) => this.report(e, cx),
            },
        ));
    }

    /// Scan `target`, or every group when it is `None`. One scan runs at a
    /// time; others wait their turn.
    fn start_scan(&mut self, target: Option<GroupName>, cx: &mut Context<Self>) {
        if target.is_none() {
            self.browse.scanned_everything = true;
        }
        if self.browse.scanning {
            if !self.browse.queued.contains(&target) {
                self.browse.queued.push(target);
            }
            return;
        }
        self.browse.scanning = true;
        cx.notify();
        self.tasks.scan = Some(self.backend.run(
            cx,
            move |k| async move { (k.scan(target.as_ref()).await, target) },
            |this, (result, target), cx| {
                let at = Timestamp::now();
                this.browse.scanning = false;
                // Peeking at a group whose scan failed doesn't try again;
                // the Scan button does.
                this.browse.scanned.extend(target);
                this.browse.last = Some(match result {
                    Ok(report) => {
                        this.browse.scanned.extend(report.prefixes.iter().cloned());
                        LastScan::Done { at, report }
                    }
                    Err(e) => LastScan::Failed {
                        at,
                        error: e.to_string(),
                    },
                });
                this.refresh_browse(cx);
                this.refresh_groups(cx);
                this.refresh_threads(cx);
                this.read_again(cx);
                if !this.browse.queued.is_empty() {
                    let next = this.browse.queued.remove(0);
                    this.start_scan(next, cx);
                }
                cx.notify();
            },
        ));
    }

    /// Show a group's threads from Browse, scanning it first if neither it
    /// nor a group above it has been scanned since Kremvax started.
    fn peek(&mut self, group: GroupName, cx: &mut Context<Self>) {
        let scanned = group
            .lineage()
            .iter()
            .any(|g| self.browse.scanned.contains(g));
        if !scanned && !self.is_subscribed(&group) {
            self.start_scan(Some(group.clone()), cx);
        }
        self.select_group(group, cx);
    }

    /// A group's place in Browse.
    fn browsed(&self, group: &GroupName) -> Option<&GroupNode> {
        self.browse.list.as_ref()?.find(group)
    }

    fn toggle_branch(&mut self, group: GroupName, cx: &mut Context<Self>) {
        if !self.browse.open.remove(&group) {
            self.browse.open.insert(group);
        }
        cx.notify();
    }

    /// The Browse lines for `tree`: each name, compacted (see
    /// [`GroupNode::compact`]), followed by the lines under it when it is
    /// unfolded. Each comes with its depth and its name relative to the
    /// line above it.
    fn browse_rows<'a>(
        &self,
        tree: &'a [GroupNode],
        parent: Option<&GroupName>,
        depth: usize,
        out: &mut Vec<(&'a GroupNode, usize, &'a str)>,
    ) {
        for node in tree {
            let node = node.compact();
            let label = match parent {
                Some(p) => &node.group.as_str()[p.as_str().len() + 1..],
                None => node.group.as_str(),
            };
            out.push((node, depth, label));
            if !node.children.is_empty() && self.browse.open.contains(&node.group) {
                self.browse_rows(&node.children, Some(&node.group), depth + 1, out);
            }
        }
    }

    fn select_group(&mut self, group: GroupName, cx: &mut Context<Self>) {
        if self.showing != Showing::Group || self.group.as_ref() != Some(&group) {
            self.showing = Showing::Group;
            self.set_group(Some(group));
        }
        self.refresh_threads(cx);
        cx.notify();
    }

    /// Start at the top of `group`, before its threads have been read.
    fn set_group(&mut self, group: Option<GroupName>) {
        self.group = group;
        self.show_muted = false;
        self.show_unknown = false;
        self.may_have_older = false;
        self.set_threads(Vec::new());
        self.thread_scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    /// List the latest posts in the subscribed groups. They start at the
    /// newest, however far down the list was read the last time.
    fn show_latest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.showing == Showing::Latest {
            self.refresh_threads(cx);
        } else {
            self.showing = Showing::Latest;
            self.group = None;
            self.show_muted = false;
            self.show_unknown = false;
            self.set_threads(Vec::new());
            self.latest.count = LATEST;
            self.latest.scroll_to(Pixels::ZERO);
            self.refresh_latest(None, cx);
        }
        self.posts_focus.focus(window, cx);
        cx.notify();
    }

    /// Read the latest posts, at least down to `down_to`.
    fn refresh_latest(&mut self, down_to: Option<EventId>, cx: &mut Context<Self>) {
        let query = PostQuery {
            others: !self.backend.kremvax().include_mine(),
            count: Some(self.latest.count),
            down_to,
            ..PostQuery::default()
        };
        self.tasks.threads = Some(self.backend.run(
            cx,
            move |k| async move { k.posts(&query).await },
            |this, result, cx| {
                if this.showing != Showing::Latest {
                    return;
                }
                match result {
                    Ok(latest) => {
                        this.latest.set(latest);
                        cx.notify();
                    }
                    Err(e) => this.report(e, cx),
                }
            },
        ));
    }

    /// The last of the latest posts listed, of those Include mine lists.
    fn last_listed(&self) -> Option<EventId> {
        let k = self.backend.kremvax();
        let mine = k.include_mine();
        let mut posts = self.latest.posts().iter().rev();
        posts
            .find(|p| mine || p.author.pubkey != k.public_key())
            .map(|p| p.id)
    }

    /// List one person's posts, in every group stored here, over the list the
    /// reader is at, which keeps its place for the way back. What is open on
    /// the right stays as it is, a draft too.
    fn show_person(&mut self, author: Author, window: &mut Window, cx: &mut Context<Self>) {
        let listed = self.person().map(|p| p.author.pubkey);
        if listed != Some(author.pubkey) {
            // From one person to another, the way back stays the same.
            let (from, peeked) = match self.person() {
                Some(other) => (other.from, other.peeked),
                None => {
                    let group = self.showing == Showing::Group && self.group.is_some();
                    let browsing = self.sidebar == Sidebar::Browse;
                    (self.showing, group && browsing && !self.follows_selected())
                }
            };
            self.person = Some(PersonPosts {
                author,
                muted: false,
                posts: Listing::new(),
                show_muted: false,
                from,
                peeked,
            });
            self.showing = Showing::Person;
        }
        self.refresh_threads(cx);
        if matches!(self.pane, Pane::Thread) {
            self.posts_focus.focus(window, cx);
        }
        cx.notify();
    }

    /// The person whose posts are listed, if that is what is.
    fn person(&self) -> Option<&PersonPosts> {
        let listed = self.showing == Showing::Person;
        self.person.as_ref().filter(|_| listed)
    }

    /// What the middle column lists, or would without a person's posts over
    /// it. The left column marks it, and the arrow leads there.
    fn under(&self) -> Showing {
        self.person().map_or(self.showing, |p| p.from)
    }

    /// From a person's posts, go back to the list under them, as the reader
    /// left it, and read it again for what came in since. Choosing it in the
    /// left column would start at its top.
    fn leave_person(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(peeked) = self.person().map(|p| p.peeked) else {
            return;
        };
        self.showing = self.under();
        // Only Browse has a group the user doesn't follow.
        if peeked && self.sidebar == Sidebar::Subscribed && !self.follows_selected() {
            self.show_browse(cx);
        }
        self.refresh_threads(cx);
        if matches!(self.pane, Pane::Thread) {
            match self.listing() {
                Some(_) => self.posts_focus.focus(window, cx),
                None => self.focus_reading(window, cx),
            }
        }
        cx.notify();
    }

    /// Read the person's posts, and how the user stands with them.
    fn refresh_person(&mut self, cx: &mut Context<Self>) {
        let Some(person) = self.person() else {
            return;
        };
        let pubkey = person.author.pubkey;
        // Without Show, those that mutes leave out are on their way out.
        let mut listed = person.posts.posts().iter().rev();
        let last = listed.find(|p| person.show_muted || !p.muted);
        let query = PostQuery {
            by: Some(pubkey),
            count: Some(person.posts.count),
            down_to: last.map(|p| p.id),
            muted: person.show_muted,
            ..PostQuery::default()
        };
        self.tasks.threads = Some(self.backend.run(
            cx,
            move |k| async move {
                let posts = k.posts(&query).await?;
                Ok::<_, kremvax_client::Error>((
                    k.author(&pubkey).await?,
                    k.mutes_author(&pubkey)?,
                    posts,
                ))
            },
            move |this, result, cx| {
                let person = this.person.as_mut();
                let Some(person) = person.filter(|p| p.author.pubkey == pubkey) else {
                    return;
                };
                match result {
                    Ok((author, muted, posts)) => {
                        person.author = author;
                        person.muted = muted;
                        person.posts.set(posts);
                        cx.notify();
                    }
                    Err(e) => this.report(e, cx),
                }
            },
        ));
    }

    /// List what mutes leave out of the person's posts, or leave it out again.
    fn toggle_muted_posts(&mut self, cx: &mut Context<Self>) {
        if let Some(person) = &mut self.person {
            person.show_muted = !person.show_muted;
            self.refresh_threads(cx);
            cx.notify();
        }
    }

    /// The list of posts the middle column shows, if that is what it shows.
    fn listing(&self) -> Option<&Listing> {
        match self.showing {
            Showing::Latest => Some(&self.latest),
            Showing::Person => self.person.as_ref().map(|p| &p.posts),
            Showing::Group | Showing::Replies | Showing::Likes => None,
        }
    }

    /// List more posts. They are all stored here: this asks no relay.
    fn show_more(&mut self, cx: &mut Context<Self>) {
        let listing = match self.showing {
            Showing::Person => self.person.as_mut().map(|p| &mut p.posts),
            _ => Some(&mut self.latest),
        };
        if let Some(listing) = listing {
            listing.count = listing.posts().len() + LATEST;
        }
        self.refresh_threads(cx);
    }

    /// List the user's own posts among the latest too, from now on, or not.
    fn set_include_mine(&mut self, on: bool, cx: &mut Context<Self>) {
        match self.backend.kremvax().set_include_mine(on) {
            Ok(()) => self.refresh_threads(cx),
            Err(e) => self.report(e, cx),
        }
        cx.notify();
    }

    /// The post the reader is at, to mark it in a list of posts: the one
    /// being opened, the one shown alone or under the tree, or else the one
    /// the thread was opened at.
    fn current_post(&self) -> Option<EventId> {
        if let Some(to) = self.go_to {
            return Some(to.post);
        }
        let open = self.open.as_ref()?;
        match self.layout {
            ThreadLayout::All if !open.alone => open.focus,
            _ => Some(open.chosen),
        }
    }

    /// Show the next of the posts listed, or the one before. From a post that
    /// isn't among them, the next is the newest.
    fn next_post(&mut self, forward: bool, cx: &mut Context<Self>) {
        // A key must not throw away a draft.
        if !matches!(self.pane, Pane::Thread) {
            return;
        }
        let Some(listing) = self.listing() else {
            return;
        };
        let posts = listing.posts();
        let at = self.current_post();
        let at = at.and_then(|id| posts.iter().position(|p| p.id == id));
        let next = match (at, forward) {
            (Some(at), true) => Some(at + 1),
            (Some(at), false) => at.checked_sub(1),
            (None, true) => Some(0),
            (None, false) => None,
        };
        let Some((next, id)) = next.and_then(|ix| Some((ix, posts.get(ix)?.id))) else {
            return;
        };
        // With the last one, bring Show more into view too.
        let total = listing.list.as_ref().map_or(0, |l| l.total);
        let last = next + 1 == posts.len() && total > posts.len();
        listing
            .scroll
            .scroll_to_item(next + usize::from(last), ScrollStrategy::Nearest);
        self.open_alone(id, cx);
    }

    /// Move through a list of posts with the up and down keys.
    fn posts_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(forward) = up_or_down(event) {
            self.next_post(forward, cx);
            cx.stop_propagation();
        }
    }

    /// Show the threads holding replies to the user in the thread list.
    fn show_replies(&mut self, cx: &mut Context<Self>) {
        if self.showing != Showing::Replies {
            self.showing = Showing::Replies;
            self.group = None;
            self.show_muted = false;
            self.show_unknown = false;
            let threads = self
                .replies
                .as_ref()
                .map(|r| r.threads.clone())
                .unwrap_or_default();
            self.set_threads(threads);
            self.thread_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.refresh_threads(cx);
        cx.notify();
    }

    /// List the user's posts that people like. Seeing the list makes the
    /// likes old news.
    fn show_likes(&mut self, cx: &mut Context<Self>) {
        if self.showing != Showing::Likes {
            self.showing = Showing::Likes;
            self.group = None;
            self.show_muted = false;
            self.show_unknown = false;
            self.set_threads(Vec::new());
            self.fresh_likes.clear();
            self.likes_scroll.scroll_to_item(0, ScrollStrategy::Top);
            if let Some(likes) = self.likes.take() {
                self.set_likes(likes, cx);
            }
        }
        self.refresh_threads(cx);
        cx.notify();
    }

    /// Take on the likes just read. While they are listed, they are seen.
    fn set_likes(&mut self, likes: LikesOfYou, cx: &mut Context<Self>) {
        if self.showing == Showing::Likes {
            let new = likes.posts.iter().filter(|p| p.new > 0).map(|p| p.id);
            self.fresh_likes.extend(new);
            let seen = likes.clone();
            let task = self.backend.run(
                cx,
                move |k| async move { k.mark_likes_seen(&seen) },
                |this, result, cx| {
                    if let Err(e) = result {
                        this.report(e, cx);
                    }
                },
            );
            task.detach();
        }
        self.likes = Some(likes);
    }

    /// Read what the middle column lists again.
    fn refresh_threads(&mut self, cx: &mut Context<Self>) {
        if self.showing == Showing::Person {
            self.refresh_person(cx);
            return;
        }
        if self.showing == Showing::Latest {
            self.refresh_latest(self.last_listed(), cx);
            return;
        }
        if self.showing == Showing::Likes {
            self.tasks.threads = Some(self.backend.run(
                cx,
                |k| async move { k.likes_of_you().await },
                |this, result, cx| match result {
                    Ok(likes) => {
                        this.set_likes(likes, cx);
                        cx.notify();
                    }
                    Err(e) => this.report(e, cx),
                },
            ));
            return;
        }
        if self.showing == Showing::Replies {
            self.tasks.threads = Some(self.backend.run(
                cx,
                |k| async move { k.replies_to_you().await },
                |this, result, cx| {
                    if this.showing != Showing::Replies {
                        return;
                    }
                    match result {
                        Ok(replies) => {
                            this.set_threads(replies.threads.clone());
                            this.replies = Some(replies);
                            cx.notify();
                        }
                        Err(e) => this.report(e, cx),
                    }
                },
            ));
            return;
        }
        let Some(group) = self.group.clone() else {
            return;
        };
        self.tasks.threads = Some(self.backend.run(
            cx,
            move |k| async move {
                let threads = k.threads(&group).await;
                let older = k.may_have_older(&group);
                (threads.and_then(|t| Ok((t, older?))), group)
            },
            |this, (result, group), cx| {
                if this.group.as_ref() != Some(&group) {
                    return;
                }
                match result {
                    Ok((threads, older)) => {
                        this.may_have_older = older;
                        this.set_threads(threads);
                        cx.notify();
                    }
                    Err(e) => this.report(e, cx),
                }
            },
        ));
    }

    /// Show `threads` in the thread list: the others first, then a line
    /// for those started by people the reader doesn't know, then a line
    /// for the muted ones, each followed by its threads if asked for. Last,
    /// in a group whose relays may have older ones, a line that says so.
    fn set_threads(&mut self, threads: Vec<ThreadSummary>) {
        self.threads = threads;
        self.unknown_column = self.threads.iter().any(|t| t.unknown > 0);
        let (muted, others): (Vec<usize>, Vec<usize>) =
            (0..self.threads.len()).partition(|&i| self.threads[i].muted.is_some());
        let (unknown, shown): (Vec<usize>, Vec<usize>) = others
            .into_iter()
            .partition(|&i| self.threads[i].unknown_starter);
        self.thread_rows = shown.into_iter().map(ThreadRow::Thread).collect();
        if !unknown.is_empty() {
            self.thread_rows.push(ThreadRow::Unknown(unknown.len()));
            if self.show_unknown {
                self.thread_rows
                    .extend(unknown.into_iter().map(ThreadRow::Thread));
            }
        }
        if !muted.is_empty() {
            self.thread_rows.push(ThreadRow::Muted(muted.len()));
            if self.show_muted {
                self.thread_rows
                    .extend(muted.into_iter().map(ThreadRow::Thread));
            }
        }
        if self.showing == Showing::Group && self.may_have_older {
            self.thread_rows.push(ThreadRow::Older);
        }
    }

    /// Fetch older threads of the selected group. One group at a time.
    fn get_older_threads(&mut self, cx: &mut Context<Self>) {
        let Some(group) = self.group.clone() else {
            return;
        };
        if self.fetching_older.is_some() {
            return;
        }
        self.fetching_older = Some(group.clone());
        self.notice = None;
        cx.notify();
        let task = self.backend.run(
            cx,
            move |k| async move { k.older_threads(&group).await },
            |this, result, cx| {
                this.fetching_older = None;
                match result {
                    Ok(report) => {
                        this.notice = ui::older_notice(&report).map(|text| Notice {
                            text,
                            tone: if report.unanswered().next().is_some() {
                                Tone::Warning
                            } else {
                                Tone::Info
                            },
                            button: None,
                        });
                        this.refresh_groups(cx);
                        this.refresh_browse(cx);
                        this.refresh_threads(cx);
                    }
                    Err(e) => this.report(e, cx),
                }
                cx.notify();
            },
        );
        task.detach();
    }

    fn toggle_muted_threads(&mut self, cx: &mut Context<Self>) {
        self.show_muted = !self.show_muted;
        let threads = std::mem::take(&mut self.threads);
        self.set_threads(threads);
        cx.notify();
    }

    fn toggle_unknown_threads(&mut self, cx: &mut Context<Self>) {
        self.show_unknown = !self.show_unknown;
        let threads = std::mem::take(&mut self.threads);
        self.set_threads(threads);
        cx.notify();
    }

    /// Change the reading mode, and redraw everything it changes.
    fn set_reading_mode(&mut self, mode: ReadingMode, cx: &mut Context<Self>) {
        let k = self.backend.kremvax();
        if k.reading_mode() == mode {
            return;
        }
        match k.set_reading_mode(mode) {
            Ok(()) => self.reading_mode_changed(cx),
            Err(e) => self.report(e, cx),
        }
    }

    /// Redraw what the reading mode changes: counts, lists, the open
    /// thread, and Settings if open.
    fn reading_mode_changed(&mut self, cx: &mut Context<Self>) {
        if let Pane::Settings { view, .. } = &self.pane {
            view.update(cx, |_, cx| cx.notify());
        }
        self.mutes_changed(cx);
    }

    /// Mute (`on`) or unmute an author or a thread, then redraw everything
    /// that may have changed. `label` names who or what, for the notice.
    fn set_mute(&mut self, mute: Mute, on: bool, label: String, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            move |k| async move {
                if on {
                    k.mute(mute).await
                } else {
                    k.unmute(mute).await
                }
            },
            move |this, result, cx| match result {
                Ok(_) => {
                    let text = match (on, mute) {
                        (true, Mute::Author(_)) => format!(
                            "Muted {label}. Their posts are hidden here; nothing was published."
                        ),
                        (true, Mute::Thread(_)) => format!(
                            "Muted the thread {label}. It's at the end of the thread list now."
                        ),
                        (false, Mute::Author(_)) => format!("Unmuted {label}."),
                        (false, Mute::Thread(_)) => format!("Unmuted the thread {label}."),
                    };
                    this.notice = Some(Notice {
                        text,
                        tone: Tone::Info,
                        button: Some(NoticeButton::Undo(Undo {
                            change: Change::Mute(mute),
                            on: !on,
                            label,
                        })),
                    });
                    this.mutes_changed(cx);
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    /// Trust (`on`) or stop trusting a person, then redraw the marks and
    /// send the new trust list if syncing on its own. `label` names them,
    /// for the notice, which warns if the user also trusts someone else
    /// by that name.
    fn set_trust(&mut self, pubkey: PublicKey, on: bool, label: String, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            move |k| async move {
                if on {
                    // Trusting lifts "don't trust"; Undo puts it back.
                    let was_distrusted = k.author(&pubkey).await?.distrusted;
                    k.trust(pubkey).await?;
                    Ok((k.namesakes(&pubkey).await?, was_distrusted))
                } else {
                    k.untrust(pubkey).await?;
                    Ok((Vec::new(), false))
                }
            },
            move |this, result: kremvax_client::Result<_>, cx| match result {
                Ok((namesakes, was_distrusted)) => {
                    // A name can be copied; the key says which person it is.
                    let key = view::short_npub(&pubkey);
                    let who = if label == key {
                        key.clone()
                    } else {
                        format!("{label} ({key})")
                    };
                    let warning = ui::namesake_warning(&label, &namesakes);
                    let text = match (on, &warning) {
                        (true, Some(warning)) => format!(
                            "You trust {who}. {warning} If {key} isn't the key they gave you, \
                             choose Undo."
                        ),
                        (true, None) => format!(
                            "You trust {who}: their posts are marked trusted. Your trust list \
                             is public and goes to your relays at the next sync."
                        ),
                        (false, _) => format!("You no longer trust {who}."),
                    };
                    let undo = if was_distrusted {
                        Undo {
                            change: Change::Distrust(pubkey),
                            on: true,
                            label,
                        }
                    } else {
                        Undo {
                            change: Change::Trust(pubkey),
                            on: !on,
                            label,
                        }
                    };
                    this.notice = Some(Notice {
                        text,
                        tone: if warning.is_some() {
                            Tone::Warning
                        } else {
                            Tone::Info
                        },
                        button: Some(NoticeButton::Undo(undo)),
                    });
                    this.trust_changed(cx);
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    /// Choose not to trust a person (`on`), or undo that, then redraw the
    /// marks. Kept on this computer; if they were on the trust list they
    /// come off it, and the new list is sent if syncing on its own. Undo
    /// puts them back on the list in that case.
    fn set_distrust(&mut self, pubkey: PublicKey, on: bool, label: String, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            move |k| async move {
                let through_others = || async {
                    let others = k.trusted_through_others().await?;
                    Ok::<_, kremvax_client::Error>(
                        others
                            .into_iter()
                            .map(|a| a.pubkey)
                            .filter(|pk| *pk != pubkey)
                            .collect::<HashSet<PublicKey>>(),
                    )
                };
                let before = k.author(&pubkey).await?;
                let others = through_others().await?;
                if on {
                    k.distrust(pubkey).await?;
                } else {
                    k.undistrust(pubkey).await?;
                }
                let after = k.author(&pubkey).await?;
                let others_now = through_others().await?;
                // The people whose trust came only through them.
                let changed = others.symmetric_difference(&others_now).count();
                Ok::<_, kremvax_client::Error>((before, after, changed))
            },
            move |this, result, cx| match result {
                Ok((before, after, changed)) => {
                    let who = ui::who(&before);
                    let was_listed = before.trusted_directly();
                    let mut text = if on {
                        format!(
                            "You don't trust {who}: they aren't trusted through anyone now, \
                             and their own trust list doesn't count for you."
                        )
                    } else {
                        format!("You no longer distrust {who}.")
                    };
                    if on && was_listed {
                        ui::add_sentence(
                            &mut text,
                            "They are off your trust list, which goes to your relays at the \
                             next sync",
                        );
                    } else if on {
                        ui::add_sentence(&mut text, "This stays on this computer");
                    } else if let Some(path) = after.trust_path() {
                        ui::add_sentence(&mut text, &format!("They are trusted via {path} again"));
                    }
                    if changed > 0 {
                        let people = ui::people(changed);
                        ui::add_sentence(
                            &mut text,
                            &if on {
                                format!("{people} trusted only through them are not trusted now")
                            } else {
                                format!("{people} are trusted through them again")
                            },
                        );
                    }
                    if !text.ends_with('.') {
                        text.push('.');
                    }
                    let undo = if on && was_listed {
                        Undo {
                            change: Change::Trust(pubkey),
                            on: true,
                            label,
                        }
                    } else {
                        Undo {
                            change: Change::Distrust(pubkey),
                            on: !on,
                            label,
                        }
                    };
                    this.notice = Some(Notice {
                        text,
                        tone: Tone::Info,
                        button: Some(NoticeButton::Undo(undo)),
                    });
                    if was_listed {
                        this.trust_changed(cx);
                    } else {
                        this.marks_changed(cx);
                    }
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    /// Like a post (`on`), or take that back, then redraw its thread and
    /// send it if syncing on its own, as after a post. No notice: the
    /// heart says it.
    fn set_like(&mut self, id: EventId, on: bool, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            move |k| async move {
                if on {
                    k.like(&id).await
                } else {
                    k.unlike(&id).await
                }
            },
            |this, result, cx| match result {
                Ok(_) => {
                    this.read_again(cx);
                    this.refresh_outbox(cx);
                    this.sync_by_itself(Why::Change, cx);
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    /// Make a change, or take it back.
    fn apply(&mut self, undo: Undo, cx: &mut Context<Self>) {
        match undo.change {
            Change::Mute(mute) => self.set_mute(mute, undo.on, undo.label, cx),
            Change::Trust(pubkey) => self.set_trust(pubkey, undo.on, undo.label, cx),
            Change::Distrust(pubkey) => self.set_distrust(pubkey, undo.on, undo.label, cx),
        }
    }

    /// Redraw what trust changes, the marks, and send the new trust list
    /// if syncing on its own, as after a post. The sync also fetches the
    /// trust lists a new trust or a deeper trust depth needs.
    fn trust_changed(&mut self, cx: &mut Context<Self>) {
        self.marks_changed(cx);
        self.refresh_outbox(cx);
        self.sync_by_itself(Why::Change, cx);
    }

    /// Redraw the marks beside people's names, in the thread list and the
    /// open thread, and what the reading mode hides, which trust decides.
    fn marks_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_groups(cx);
        self.refresh_browse(cx);
        self.refresh_threads(cx);
        self.read_again(cx);
        cx.notify();
    }

    /// Redraw what mutes change: counts, lists and the open thread.
    fn mutes_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_groups(cx);
        self.refresh_browse(cx);
        self.refresh_threads(cx);
        self.read_again(cx);
        cx.notify();
    }

    /// Show or hide the body of a muted person's post.
    fn toggle_revealed(&mut self, id: EventId, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        {
            let mut revealed = open.revealed.borrow_mut();
            if !revealed.remove(&id) {
                revealed.insert(id);
            }
        }
        open.remeasure(id);
        cx.notify();
    }

    /// Open or fold an older quote in a post.
    fn toggle_quote(&mut self, id: EventId, quote: usize, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        if !open.quotes.remove(&(id, quote)) {
            open.quotes.insert((id, quote));
        }
        open.redraw_body(id);
        open.remeasure(id);
        cx.notify();
    }

    /// Open or close a line of posts the reading mode hides, by its first
    /// post.
    fn toggle_hidden_line(&mut self, first: EventId, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        if !open.opened.remove(&first) {
            open.opened.insert(first);
        }
        let items = thread_items(&open.view, &open.opened, open.show_hidden);
        let ix = items.iter().position(|item| {
            matches!(item, Item::Hidden { posts, .. } if open.rows[posts[0]].post.id == first)
        });
        let old_len = open.items.borrow().len();
        *open.items.borrow_mut() = items;
        let new_len = open.items.borrow().len();
        match ix {
            // The line and what it shows: one line before and after,
            // with its posts after it when open.
            Some(ix) if new_len >= old_len => open.list.splice(ix..ix + 1, 1 + new_len - old_len),
            Some(ix) => open.list.splice(ix..ix + 1 + old_len - new_len, 1),
            None => open.list.reset(new_len),
        }
        cx.notify();
    }

    /// Show every post the reading mode hides in the open thread, or go
    /// back to the reading mode.
    fn toggle_show_hidden(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.show_hidden = !open.show_hidden;
        let items = thread_items(&open.view, &open.opened, open.show_hidden);
        let len = items.len();
        *open.items.borrow_mut() = items;
        let top = open.list.logical_scroll_top();
        open.list.reset_with_uniform_height(len, px(110.));
        if top.item_ix == 0 {
            open.list.scroll_to(top);
        }
        cx.notify();
    }

    /// Show threads another way, from now on, with the open one at the
    /// same post.
    fn set_layout(&mut self, layout: ThreadLayout, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout == layout {
            return;
        }
        self.layout = layout;
        if let Some(open) = &mut self.open {
            match layout {
                ThreadLayout::Tree => open.chosen = open.post_in_view(),
                ThreadLayout::All => open.show_chosen(),
            }
        }
        self.focus_reading(window, cx);
        self.chosen_changed(cx);
        if let Err(e) = self.backend.kremvax().set_thread_layout(layout) {
            self.report(e, cx);
        }
        // What was read in the tree is no longer new among all the posts.
        if let (ThreadLayout::All, Some(open)) = (layout, &self.open) {
            let id = open.view.id;
            self.open_thread(id, cx);
        }
    }

    /// Give the tree the keyboard, if it is shown.
    fn focus_tree(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout == ThreadLayout::Tree {
            self.tree_focus.focus(window, cx);
        }
    }

    /// Give the keyboard to what the up and down keys move through, if it is
    /// shown: the tree, or else the list of posts.
    fn focus_reading(&self, window: &mut Window, cx: &mut Context<Self>) {
        // Of the post being opened, if there is one.
        let whole = match (self.go_to, &self.open) {
            (Some(to), _) => Some(!to.alone),
            (None, open) => open.as_ref().map(|open| !open.alone),
        };
        let tree = self.layout == ThreadLayout::Tree && whole == Some(true);
        if self.listing().is_some() && !tree {
            self.posts_focus.focus(window, cx);
        } else if whole != Some(false) {
            self.focus_tree(window, cx);
        }
    }

    /// Show a post under the tree.
    fn choose(&mut self, post: EventId, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.chosen = post;
        }
        self.chosen_changed(cx);
    }

    /// Show the next post in the tree, or the one before.
    fn choose_next(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let Some(at) = open.rows.iter().position(|r| r.post.id == open.chosen) else {
            return;
        };
        // By their places in the thread, so that it also works from a post
        // the reading mode has just hidden.
        let next = {
            let items = open.items.borrow();
            let mut posts = items.iter().filter_map(|item| match item {
                Item::Post(i) => Some(*i),
                Item::Hidden { .. } => None,
            });
            if forward {
                posts.find(|i| *i > at)
            } else {
                posts.take_while(|i| *i < at).last()
            }
        };
        if let Some(next) = next.map(|i| open.rows[i].post.id) {
            self.choose(next, cx);
        }
    }

    /// Mark the chosen post read if it is shown alone, or if the tree is
    /// what is shown, and then bring its line into view too.
    fn chosen_changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(open) = &self.open else {
            return;
        };
        let tree = self.layout == ThreadLayout::Tree && !open.alone;
        if !(tree || open.alone) || !matches!(self.pane, Pane::Thread) {
            return;
        }
        if let Some(line) = open.line_of(open.chosen).filter(|_| tree) {
            self.tree_scroll
                .scroll_to_item(line, ScrollStrategy::Nearest);
        }
        if open.row(open.chosen).is_some_and(|r| open.is_new(&r.post)) {
            let seen = open.seen.clone();
            {
                let mut seen = seen.borrow_mut();
                seen.marked.insert(open.chosen);
                seen.pending.push(open.chosen);
            }
            self.flush_seen(&seen, cx);
        }
    }

    /// Open the thread that `post` is in, scrolled to it and with it
    /// marked.
    fn open_at(&mut self, post: EventId, cx: &mut Context<Self>) {
        self.go_to(post, false, cx);
    }

    /// Show only `post`.
    fn open_alone(&mut self, post: EventId, cx: &mut Context<Self>) {
        self.go_to(post, true, cx);
    }

    fn go_to(&mut self, post: EventId, alone: bool, cx: &mut Context<Self>) {
        self.pane = Pane::Thread;
        // From a list that shows what mutes leave out, its text shows too.
        let reveal = alone && self.person().is_some_and(|p| p.show_muted);
        self.go_to = Some(GoTo {
            post,
            alone,
            reveal,
        });
        self.open_thread(post, cx);
        cx.notify();
    }

    /// Show the thread around the post that is shown alone.
    fn show_in_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &self.open {
            self.open_at(open.chosen, cx);
            self.focus_reading(window, cx);
        }
    }

    /// Go back to what was open before, where the reader left it.
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A draft or Settings is in front of the thread; Cancel leads back.
        if !matches!(self.pane, Pane::Thread) {
            return;
        }
        let Some(Place { mut open, layout }) = self.places.pop() else {
            return;
        };
        if self.layout == ThreadLayout::All && layout == ThreadLayout::Tree && !open.alone {
            open.show_chosen();
        }
        let id = open.view.id;
        self.go_to = None;
        self.open = Some(open);
        self.focus_reading(window, cx);
        self.chosen_changed(cx);
        // Something may have come in since.
        self.open_thread(id, cx);
    }

    /// Follow the link to `to` in the post `from`. A post that isn't stored
    /// here is not asked for until the reader says so: a click then takes
    /// no time, and asks nothing of the relays.
    fn follow(&mut self, from: EventId, to: EventId, window: &mut Window, cx: &mut Context<Self>) {
        let here = self
            .open
            .as_ref()
            .and_then(|open| open.row(from))
            .is_some_and(|row| row.post.linked(&to).is_some());
        if here {
            self.open_at(to, cx);
            self.focus_reading(window, cx);
            return;
        }
        self.notice = Some(if self.downloading.is_some() {
            Notice {
                text: "A post is being downloaded. Try this one after it.".into(),
                tone: Tone::Info,
                button: None,
            }
        } else {
            Notice {
                text: "You don't have this post. Downloading it will ask your relays.".into(),
                tone: Tone::Info,
                button: Some(NoticeButton::Download(to)),
            }
        });
        cx.notify();
    }

    /// Ask the relays for a post and its thread, in the background.
    fn download(&mut self, id: EventId, cx: &mut Context<Self>) {
        if self.downloading.is_some() {
            return;
        }
        self.downloading = Some(id);
        self.notice = Some(Notice {
            text: "Downloading the post and its thread…".into(),
            tone: Tone::Info,
            button: None,
        });
        cx.notify();
        let from = self.open.as_ref().map(|open| open.view.id);
        let task = self.backend.run(
            cx,
            move |k| async move { k.download(&id).await },
            move |this, result, cx| {
                this.downloading = None;
                match result {
                    Ok(got) => this.downloaded(id, from, &got, cx),
                    Err(e) => this.report(e, cx),
                }
            },
        );
        task.detach();
    }

    /// Open the post that was downloaded, unless the reader has left the
    /// thread they asked for it in, `from`; or say why it isn't here.
    fn downloaded(
        &mut self,
        id: EventId,
        from: Option<EventId>,
        got: &Downloaded,
        cx: &mut Context<Self>,
    ) {
        let (text, tone, button) = match got.fetched {
            Fetched::Post { .. } => {
                self.refresh_groups(cx);
                self.refresh_browse(cx);
                self.refresh_threads(cx);
                let open = self.open.as_ref().map(|open| open.view.id);
                if matches!(self.pane, Pane::Thread) && open == from {
                    self.notice = None;
                    self.open_at(id, cx);
                    cx.notify();
                    return;
                }
                // Its links to the post can say what they lead to now.
                if let Some(open) = open {
                    self.open_thread(open, cx);
                }
                (
                    "The post you asked for is here now.".to_string(),
                    Tone::Info,
                    Some(NoticeButton::Open(id)),
                )
            }
            Fetched::ThreadMissing => (
                "The post is here now, but none of your relays has the thread it's in, so it \
                 can't be shown."
                    .to_string(),
                Tone::Warning,
                Some(NoticeButton::TryAgain(id)),
            ),
            Fetched::NotAPost => (
                "That link leads to something else on Nostr, not to a post Kremvax can show."
                    .to_string(),
                Tone::Warning,
                None,
            ),
            Fetched::NotFound => (
                "None of your relays has this post.".to_string(),
                Tone::Warning,
                Some(NoticeButton::TryAgain(id)),
            ),
        };
        let mut text = text;
        if !matches!(got.fetched, Fetched::Post { .. }) {
            let silent: Vec<String> = got.unanswered().map(|url| url.to_string()).collect();
            if !silent.is_empty() {
                ui::add_sentence(&mut text, &format!("No answer from {}.", silent.join(", ")));
            }
        }
        self.notice = Some(Notice { text, tone, button });
        cx.notify();
    }

    /// Show the thread `id` belongs to. When it is the thread already
    /// open, keep the reading position.
    fn open_thread(&mut self, id: EventId, cx: &mut Context<Self>) {
        self.tasks.thread = Some(self.backend.run(
            cx,
            move |k| async move {
                let view = k.thread(&id).await?;
                // Parsing bodies is done here, off the main thread.
                let bodies: Vec<Option<Body>> = view
                    .posts
                    .iter()
                    .map(|p| {
                        p.body.as_deref().map(|b| Body {
                            markdown: body_markdown(p, b, |_| false),
                            excerpt: p.excerpt(|to| link_text(p, to)).unwrap_or_default(),
                        })
                    })
                    .collect();
                Ok::<_, kremvax_client::Error>((view, bodies))
            },
            |this, result, cx| match result {
                Ok((view, bodies)) => this.show_thread(view, bodies, cx),
                Err(e) => {
                    this.go_to = None;
                    this.report(e, cx);
                }
            },
        ));
    }

    /// Read the open thread again for what has changed, or the one that is
    /// just being opened.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        let opening = self.go_to.map(|to| to.post);
        if let Some(id) = opening.or(self.open.as_ref().map(|open| open.view.id)) {
            self.open_thread(id, cx);
        }
    }

    fn show_thread(&mut self, view: ThreadView, bodies: Vec<Option<Body>>, cx: &mut Context<Self>) {
        let now = Timestamp::now();
        let rows: Vec<PostRow> = view
            .posts
            .iter()
            .cloned()
            .zip(bodies)
            .map(|(post, body)| {
                let (markdown, excerpt) = body.map(|b| (b.markdown, b.excerpt)).unzip();
                PostRow {
                    color: ui::person_color(&post.author.pubkey),
                    date: view::list_time(post.created_at, now).into(),
                    markdown: RefCell::new(markdown.map(SharedString::from)),
                    excerpt: excerpt.unwrap_or_default().into(),
                    new_subject: view.new_subject(&post).map(|s| s.to_string().into()),
                    post,
                }
            })
            .collect();
        let (seen, revealed, opened, quotes, show_hidden, focus, chosen, mut top, alone) =
            match &self.open {
                Some(old) if old.view.id == view.id => (
                    old.seen.clone(),
                    old.revealed.clone(),
                    old.opened.clone(),
                    old.quotes.clone(),
                    old.show_hidden,
                    old.focus,
                    Some(old.chosen).filter(|id| view.posts.iter().any(|p| p.id == *id)),
                    Some(old.list.logical_scroll_top()),
                    old.alone,
                ),
                _ => (
                    Rc::default(),
                    Rc::default(),
                    HashSet::new(),
                    HashSet::new(),
                    false,
                    None,
                    None,
                    None,
                    false,
                ),
            };
        let (mut opened, mut show_hidden) = (opened, show_hidden);
        let mut items = thread_items(&view, &opened, show_hidden);
        let go_to = self
            .go_to
            .take()
            .filter(|to| view.posts.iter().any(|p| p.id == to.post));
        let alone = go_to.map_or(alone && chosen.is_some(), |to| to.alone);
        if let Some(to) = go_to.filter(|to| to.reveal) {
            revealed.borrow_mut().insert(to.post);
        }
        let go_to = go_to.map(|to| to.post);
        if let Some(post) = go_to {
            let line = |items: &[Item]| {
                items
                    .iter()
                    .position(|item| matches!(item, Item::Post(i) if view.posts[*i].id == post))
            };
            if line(&items).is_none() {
                // The reading mode hides what the reader asks for: open the
                // line it is behind, or show everyone's posts if none is.
                let behind = items.iter().find_map(|item| match item {
                    Item::Hidden { posts, .. } => posts
                        .iter()
                        .any(|i| view.posts[*i].id == post)
                        .then(|| view.posts[posts[0]].id),
                    Item::Post(_) => None,
                });
                match behind {
                    Some(first) => _ = opened.insert(first),
                    None => show_hidden = true,
                }
                items = thread_items(&view, &opened, show_hidden);
            }
            let place = line(&items);
            top = place.map(|item_ix| ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
        }
        // The tree opens at the first new post, or at the first of all.
        let chosen = go_to.or(chosen).unwrap_or_else(|| {
            let new = view.posts.iter().find(|p| p.unread);
            new.map_or(view.id, |p| p.id)
        });
        let list = ListState::new(items.len(), ListAlignment::Top, px(100.));
        // Rows not yet laid out would count as zero height without this.
        list.reset_with_uniform_height(items.len(), px(110.));
        if let Some(top) = top {
            list.scroll_to(top);
        }
        // Reading the same thread again, as after a sync, goes nowhere. Nor
        // does going from one post alone to another, as in the tree: they are
        // in the list beside it.
        let moved = match &self.open {
            Some(old) if old.alone && alone => false,
            Some(old) => go_to.is_some() || old.view.id != view.id,
            None => false,
        };
        let old = self.open.replace(OpenThread {
            view,
            rows: Rc::new(rows),
            items: Rc::new(RefCell::new(items)),
            list,
            seen,
            revealed,
            opened,
            quotes,
            show_hidden,
            focus: go_to.or(focus),
            chosen,
            alone,
        });
        if let Some(mut open) = old
            && moved
        {
            if self.layout == ThreadLayout::All && !open.alone {
                open.chosen = open.post_in_view();
            }
            if self.places.len() == PLACES {
                self.places.remove(0);
            }
            self.places.push(Place {
                open,
                layout: self.layout,
            });
        }
        if let Some(open) = &self.open {
            for (id, _) in &open.quotes {
                open.redraw_body(*id);
            }
        }
        self.chosen_changed(cx);
    }

    /// Mark the unread posts drawn since the last call as read.
    fn flush_seen(&mut self, seen: &RefCell<Seen>, cx: &mut Context<Self>) {
        let ids = {
            let mut seen = seen.borrow_mut();
            seen.scheduled = false;
            std::mem::take(&mut seen.pending)
        };
        if ids.is_empty() {
            return;
        }
        let task = self.backend.run(
            cx,
            move |k| async move { k.mark_read(&ids) },
            |this, result, cx| match result {
                Ok(_) => {
                    this.refresh_groups(cx);
                    this.refresh_threads(cx);
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    /// Show the event a post is, in a dialog over the thread.
    fn show_raw(&mut self, post: EventId, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.backend.run_in(
            window,
            cx,
            move |k| async move { k.raw(&post).await.map(|event| formatted(&event)) },
            |this, result, window, cx| match result {
                Ok(json) => raw::open(json, window, cx),
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    fn subscribe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.subscribe.read(cx).value().to_string();
        if name.trim().is_empty() {
            return;
        }
        let group = match GroupName::parse(&name) {
            Ok(g) => g,
            Err(e) => return self.report(e, cx),
        };
        self.subscribe
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.subscribe_to(group, cx);
    }

    fn subscribe_to(&mut self, group: GroupName, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            {
                let group = group.clone();
                move |k| async move { k.subscribe(&group) }
            },
            move |this, result, cx| match result {
                Ok(_) => {
                    this.notice = None;
                    this.select_group(group, cx);
                    this.refresh_groups(cx);
                    this.refresh_browse(cx);
                    if this.backend.kremvax().auto_sync() {
                        this.start_sync(Why::Change, cx);
                    } else {
                        this.notice = Some(Notice {
                            text: "Subscribed. Sync to fetch the group's posts.".into(),
                            tone: Tone::Info,
                            button: None,
                        });
                    }
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    fn unsubscribe(&mut self, group: GroupName, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            move |k| async move { k.unsubscribe(&group) },
            |this, result, cx| match result {
                Ok(_) => {
                    this.refresh_groups(cx);
                    this.refresh_browse(cx);
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    fn refresh_outbox(&mut self, cx: &mut Context<Self>) {
        let task = self
            .backend
            .run(cx, |k| async move { unsent(&k) }, Self::show_outbox);
        task.detach();
    }

    fn show_outbox(
        &mut self,
        result: Result<(Vec<OutboxEntry>, Vec<Missed>)>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok((outbox, missed)) => {
                self.sync.outbox = outbox;
                self.sync.missed = missed;
                cx.notify();
            }
            Err(e) => self.report(e, cx),
        }
    }

    /// The window came to the front, or went behind others. Back in front, it
    /// syncs at once, unless it has just done that.
    fn front_changed(&mut self, in_front: bool, cx: &mut Context<Self>) {
        let back = in_front && !self.sync.in_front;
        self.sync.in_front = in_front;
        if back && !pace::just_now(self.sync.began, Timestamp::now()) {
            self.sync_by_itself(Why::Time, cx);
        }
    }

    /// Sync without being asked to, if the user wants that.
    fn sync_by_itself(&mut self, why: Why, cx: &mut Context<Self>) {
        if self.backend.kremvax().auto_sync() {
            self.start_sync(why, cx);
        }
    }

    fn start_sync(&mut self, why: Why, cx: &mut Context<Self>) {
        if self.sync.running {
            // The one that runs will do, if it is only time.
            if why > Why::Time {
                self.sync.again = self.sync.again.max(Some(why));
            }
            return;
        }
        self.sync.running = true;
        self.sync.began = Some(Timestamp::now());
        cx.notify();
        self.tasks.sync = Some(self.backend.run(
            cx,
            move |k| async move { (sync(&k, why).await, unsent(&k)) },
            |this, (result, unsent), cx| {
                this.sync.running = false;
                this.sync.last = Some(result.unwrap_or_else(|e| LastSync::Failed {
                    at: Timestamp::now(),
                    error: e.to_string(),
                }));
                this.show_outbox(unsent, cx);
                this.refresh_me(cx);
                this.refresh_groups(cx);
                this.refresh_browse(cx);
                this.refresh_threads(cx);
                this.read_again(cx);
                if let Pane::Settings { view, .. } = &this.pane {
                    view.update(cx, |settings, cx| settings.refresh(cx));
                }
                if let Some(why) = this.sync.again.take() {
                    this.start_sync(why, cx);
                }
                cx.notify();
            },
        ));
    }

    fn new_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let group = self.group.clone();
        let compose = cx.new(|cx| Compose::thread(backend, group.as_ref(), window, cx));
        self.show_compose(compose, window, cx);
    }

    fn reply(
        &mut self,
        parent: EventId,
        author: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = self.backend.run_in(
            window,
            cx,
            move |k| async move { k.reply_defaults(&parent).await },
            move |this, result, window, cx| match result {
                Ok(start) => {
                    let backend = this.backend.clone();
                    let compose =
                        cx.new(|cx| Compose::reply(backend, parent, author, start, window, cx));
                    this.show_compose(compose, window, cx);
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    fn show_compose(
        &mut self,
        compose: Entity<Compose>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription = cx.subscribe_in(&compose, window, |this, _, event, window, cx| {
            this.focus_reading(window, cx);
            match event {
                ComposeEvent::Posted(posted) => {
                    this.pane = Pane::Thread;
                    this.open_thread(posted.event.id, cx);
                    this.notice = ui::posted_notice(posted).map(|text| Notice {
                        text,
                        // An @word left as text may have been meant.
                        tone: if posted.unmatched.is_empty() {
                            Tone::Info
                        } else {
                            Tone::Warning
                        },
                        button: None,
                    });
                    this.refresh_groups(cx);
                    this.refresh_browse(cx);
                    this.refresh_threads(cx);
                    this.refresh_outbox(cx);
                    this.sync_by_itself(Why::Change, cx);
                }
                ComposeEvent::Cancelled => this.pane = Pane::Thread,
            }
            cx.notify();
        });
        self.pane = Pane::Compose {
            view: compose,
            _events: subscription,
        };
        cx.notify();
    }

    fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let name = self.me.as_ref().map(|m| m.name.clone()).unwrap_or_default();
        let settings = cx.new(|cx| Settings::new(backend, &name, window, cx));
        let subscription = cx.subscribe_in(&settings, window, |this, _, event, _, cx| {
            match event {
                SettingsEvent::Closed => this.pane = Pane::Thread,
                SettingsEvent::ProfileChanged => {
                    this.refresh_me(cx);
                    this.refresh_outbox(cx);
                }
                SettingsEvent::RelayRemoved => this.refresh_outbox(cx),
                SettingsEvent::MutesChanged => this.mutes_changed(cx),
                SettingsEvent::TrustChanged => this.trust_changed(cx),
                SettingsEvent::MarksChanged => this.marks_changed(cx),
                SettingsEvent::ReadingModeChanged => this.mutes_changed(cx),
            }
            cx.notify();
        });
        self.pane = Pane::Settings {
            view: settings,
            _events: subscription,
        };
        cx.notify();
    }

    // --- Drawing -----------------------------------------------------------

    /// The window's title bar, with the main commands in it.
    fn render_top_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        // A button: the title bar takes a press on anything else as the start
        // of moving the window.
        let me = self.me.clone().map(|me| {
            Button::new("my-posts")
                .small()
                .ghost()
                .max_w(px(260.))
                .text_color(muted)
                .label(me.name.clone())
                .tooltip("List your posts")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_person(me.clone(), window, cx);
                }))
        });
        let bar = h_flex()
            .flex_1()
            .pr_2()
            .gap_2()
            .items_center()
            .child(div().font_weight(FontWeight::BOLD).child("Kremvax"))
            .children(me)
            .child(div().flex_1())
            .child(
                Button::new("new-thread")
                    .small()
                    .label("New thread")
                    .on_click(cx.listener(|this, _, window, cx| this.new_thread(window, cx))),
            )
            .child(
                Button::new("sync")
                    .small()
                    .primary()
                    .label(if self.sync.running {
                        "Syncing…"
                    } else {
                        "Sync"
                    })
                    .loading(self.sync.running)
                    .disabled(self.sync.running)
                    .on_click(cx.listener(|this, _, _, cx| this.start_sync(Why::Asked, cx))),
            )
            .child(
                Button::new("settings")
                    .small()
                    .ghost()
                    .label("Settings")
                    .on_click(cx.listener(|this, _, window, cx| this.show_settings(window, cx))),
            );
        TitleBar::new().child(bar).into_any_element()
    }

    fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notice = self.notice.as_ref()?;
        let theme = cx.theme();
        Some(
            h_flex()
                .px_3()
                .py_1()
                .gap_2()
                .items_center()
                .bg(match notice.tone {
                    Tone::Info => theme.info.opacity(0.15),
                    Tone::Warning => theme.warning.opacity(0.2),
                    Tone::Error => theme.danger.opacity(0.15),
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .child(notice.text.clone()),
                )
                .children(self.render_notice_button(notice, cx))
                .child(
                    Button::new("dismiss")
                        .ghost()
                        .xsmall()
                        .label("Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    fn render_notice_button(&self, notice: &Notice, cx: &mut Context<Self>) -> Option<Button> {
        let button = notice.button.clone()?;
        let (id, label) = match &button {
            NoticeButton::Undo(_) => ("undo", "Undo"),
            NoticeButton::Download(_) => ("download", "Download"),
            NoticeButton::TryAgain(_) => ("download", "Try again"),
            // Opening it would throw away the draft being written.
            NoticeButton::Open(_) if matches!(self.pane, Pane::Compose { .. }) => return None,
            NoticeButton::Open(_) => ("open", "Open"),
        };
        let drawn = Button::new(id).xsmall().label(label);
        let drawn = match button {
            NoticeButton::Undo(_) => drawn.ghost(),
            _ => drawn.primary(),
        };
        Some(
            drawn.on_click(cx.listener(move |this, _, window, cx| match &button {
                NoticeButton::Undo(undo) => this.apply(undo.clone(), cx),
                NoticeButton::Download(id) | NoticeButton::TryAgain(id) => this.download(*id, cx),
                NoticeButton::Open(id) => {
                    this.notice = None;
                    this.open_at(*id, cx);
                    this.focus_reading(window, cx);
                }
            })),
        )
    }

    /// The left column: a switch between subscribed groups and Browse,
    /// then the chosen list.
    fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let tabs = TabBar::new("sidebar-tabs")
            .segmented()
            .selected_index(match self.sidebar {
                Sidebar::Subscribed => 0,
                Sidebar::Browse => 1,
            })
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                if *ix == 0 {
                    this.show_subscribed(cx);
                } else {
                    this.show_browse(cx);
                }
            }))
            .child(Tab::new().flex_1().label("Subscribed"))
            .child(Tab::new().flex_1().label("Browse"));
        let latest = self.render_latest_entry(cx);
        let replies = self.render_replies_entry(cx);
        let likes = self.render_likes_entry(cx);
        let body = match self.sidebar {
            Sidebar::Subscribed => self.render_subscribed(cx),
            Sidebar::Browse => self.render_browse(cx),
        };
        v_flex()
            .size_full()
            .bg(cx.theme().sidebar)
            .child(latest)
            .child(replies)
            .child(likes)
            .child(div().p_2().child(tabs))
            .child(body)
            .into_any_element()
    }

    /// The line that shows the latest posts. It has no number: the groups
    /// below say how many posts are new.
    fn render_latest_entry(&self, cx: &mut Context<Self>) -> AnyElement {
        self.render_entry(
            "latest-posts",
            assets::IconName::Clock,
            "Latest posts",
            Showing::Latest,
            false,
            cx,
        )
        .tooltip(|window, cx| {
            Tooltip::new("The latest posts in all the groups you subscribe to, in one list")
                .build(window, cx)
        })
        .on_click(cx.listener(|this, _, window, cx| this.show_latest(window, cx)))
        .test_support()
        .into_any_element()
    }

    /// The line that shows the replies to the user, whichever list is
    /// below it, with how many are unread.
    fn render_replies_entry(&self, cx: &mut Context<Self>) -> AnyElement {
        let unread = self.replies.as_ref().map_or(0, |r| r.unread());
        self.render_entry(
            "replies-to-you",
            IconName::Inbox,
            "Replies to you",
            Showing::Replies,
            unread > 0,
            cx,
        )
        .when(unread > 0, |row| row.child(unread_badge(unread, cx)))
        .tooltip(|window, cx| {
            Tooltip::new(
                "Replies to your posts, posts in threads you started, and posts that \
                 mention you, in any group",
            )
            .build(window, cx)
        })
        .on_click(cx.listener(|this, _, _, cx| this.show_replies(cx)))
        .test_support()
        .into_any_element()
    }

    /// The line that shows the likes of the user's posts, with how many
    /// posts have new ones: a small grey number, quieter than replies.
    fn render_likes_entry(&self, cx: &mut Context<Self>) -> AnyElement {
        let new = match self.showing {
            Showing::Likes => 0,
            _ => self.likes.as_ref().map_or(0, |l| l.new_posts()),
        };
        self.render_entry(
            "likes-of-you",
            IconName::Heart,
            "Likes",
            Showing::Likes,
            false,
            cx,
        )
        .when(new > 0, |row| {
            row.child(
                div()
                    .text_xs()
                    .px_1p5()
                    .text_color(cx.theme().muted_foreground)
                    .child(new.to_string()),
            )
        })
        .tooltip(move |window, cx| {
            Tooltip::new(match new {
                0 => "Your posts that people like, in any group".to_string(),
                1 => "1 of your posts has new likes".to_string(),
                n => format!("{n} of your posts have new likes"),
            })
            .build(window, cx)
        })
        .on_click(cx.listener(|this, _, _, cx| this.show_likes(cx)))
        .test_support()
        .into_any_element()
    }

    /// A line above the Subscribed/Browse switch that shows `what` in the
    /// middle column, with its label in `bold` or not.
    fn render_entry(
        &self,
        id: &'static str,
        icon: impl Into<Icon>,
        label: &'static str,
        what: Showing,
        bold: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let selected = self.under() == what;
        h_flex()
            .id(id)
            .px_3()
            .py_1p5()
            .gap_2()
            .items_center()
            .cursor_pointer()
            .border_b_1()
            .border_color(theme.border)
            .when(selected, |row| row.bg(theme.list_active))
            .when(!selected, |row| row.hover(|row| row.bg(theme.list_hover)))
            .child(Icon::new(icon).small().text_color(theme.muted_foreground))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(bold, |d| d.font_weight(FontWeight::BOLD))
                    .child(label),
            )
    }

    fn render_subscribed(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let rows = self.groups.iter().enumerate().map(|(i, g)| {
            let selected = self.group.as_ref() == Some(&g.group);
            let group = g.group.clone();
            h_flex()
                .id(("group", i))
                .px_3()
                .py_1()
                .gap_2()
                .items_center()
                .cursor_pointer()
                .when(selected, |row| row.bg(theme.list_active))
                .when(!selected, |row| row.hover(|row| row.bg(theme.list_hover)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(g.unread > 0, |d| d.font_weight(FontWeight::BOLD))
                        .child(g.group.to_string()),
                )
                .when(g.unknown_posts > 0, |row| {
                    row.child(hidden_count(("group-hidden", i), g.unknown_posts, cx))
                })
                .when(g.unread > 0, |row| row.child(unread_badge(g.unread, cx)))
                .on_click(cx.listener(move |this, _, _, cx| this.select_group(group.clone(), cx)))
        });
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                v_flex()
                    .id("group-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .when(self.groups.is_empty(), |list| {
                        list.child(
                            ui::hint(
                                "You haven't subscribed to any groups yet. Find some in \
                                 Browse, or type a group name below, such as \
                                 comp.lang.lisp.",
                                cx,
                            )
                            .px_3(),
                        )
                    }),
            )
            .child(
                v_flex()
                    .p_2()
                    .gap_1()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(Input::new(&self.subscribe).small())
                    .child(
                        Button::new("subscribe")
                            .small()
                            .label("Subscribe")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.subscribe(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The tree of every group seen so far.
    fn render_browse(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let b = &self.browse;
        let mut list = v_flex()
            .id("browse-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        match &b.list {
            None => list = list.child(ui::hint("Reading the groups stored here…", cx).px_3()),
            Some(l) if l.is_empty() => {
                list = list.child(
                    ui::hint(
                        if b.scanning {
                            "Looking for groups on your relays…"
                        } else {
                            "No groups seen yet. Scan your relays to look for some."
                        },
                        cx,
                    )
                    .px_3(),
                );
            }
            Some(l) => {
                let days = l.recent_days;
                let mut rows = Vec::new();
                self.browse_rows(&l.groups, None, 0, &mut rows);
                for (i, (node, depth, label)) in rows.into_iter().enumerate() {
                    list = list.child(self.render_browse_row(
                        ("browse", i),
                        node,
                        depth,
                        label,
                        days,
                        cx,
                    ));
                }
            }
        }

        let status = match (&b.last, b.scanning) {
            (_, true) => ui::hint("Scanning…", cx),
            (None, false) => ui::hint("Not scanned yet.", cx),
            (Some(LastScan::Failed { at, error }), false) => ui::error_text(
                format!(
                    "Scan failed at {}: {}",
                    view::utc_time(*at, Timestamp::now()),
                    ui::sentence(error)
                ),
                cx,
            ),
            (Some(LastScan::Done { at, report }), false) => {
                let at = view::utc_time(*at, Timestamp::now());
                let mut text = match report.new_events() {
                    0 => format!("Scanned at {at}: nothing new."),
                    1 => format!("Scanned at {at}: 1 new post or profile."),
                    n => format!("Scanned at {at}: {n} new posts or profiles."),
                };
                let unreached = report.relays.iter().filter(|r| !r.connected).count();
                if unreached > 0 {
                    text.push_str(&format!(" {} not reached.", ui::plural(unreached, "relay")));
                }
                ui::hint(text, cx)
            }
        };
        let footer = v_flex()
            .p_2()
            .gap_1()
            .border_t_1()
            .border_color(border)
            .child(status)
            .child(
                Button::new("scan")
                    .small()
                    .label(if b.scanning {
                        "Scanning…"
                    } else {
                        "Scan relays"
                    })
                    .loading(b.scanning)
                    .disabled(b.scanning)
                    .on_click(cx.listener(|this, _, _, cx| this.start_scan(None, cx))),
            );
        v_flex()
            .flex_1()
            .min_h_0()
            .child(list)
            .child(footer)
            .into_any_element()
    }

    /// A line in Browse. A branch says how many groups it holds and
    /// counts the posts under it (leaving out people, to fit); its chevron
    /// folds and unfolds it. Selecting a line peeks at that group and
    /// unfolds it. A top-level name is only a heading, with no threads to
    /// peek at, so selecting it does what its chevron does.
    fn render_browse_row(
        &self,
        id: impl Into<ElementId>,
        node: &GroupNode,
        depth: usize,
        label: &str,
        days: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let heading = node.group.is_top_level();
        let selected = !heading && self.group.as_ref() == Some(&node.group);
        let subscribed = self.browse.list.as_ref().is_some_and(|l| l.follows(node));
        let branch = !node.children.is_empty();
        let open = branch && self.browse.open.contains(&node.group);
        let brief = if branch {
            ui::branch_brief(&node.total, node.groups, days)
        } else {
            ui::activity_brief(&node.total, days)
        };
        let hidden = self.browse.list.as_ref().map_or(0, |l| l.unknown_in(node));
        let toggle = node.group.clone();
        let chevron = div()
            .id("chevron")
            .flex_none()
            .w(px(16.))
            .h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .text_color(theme.muted_foreground)
            .when(branch, |d| {
                d.cursor_pointer()
                    .hover(|d| d.text_color(theme.foreground).bg(theme.list_hover))
                    .child(
                        Icon::new(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .small(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_branch(toggle.clone(), cx);
                    }))
            });
        let group = node.group.clone();
        h_flex()
            .id(id)
            .pl(px(8. + depth as f32 * BROWSE_INDENT))
            .pr_3()
            .py_1()
            .gap_1()
            .items_start()
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.list_active))
            .when(!selected, |row| row.hover(|row| row.bg(theme.list_hover)))
            .child(chevron)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().flex_1().min_w_0().truncate().child(label.to_string()))
                            .when(hidden > 0, |row| {
                                row.child(hidden_count(
                                    SharedString::from(format!("browse-hidden-{}", node.group)),
                                    hidden,
                                    cx,
                                ))
                            })
                            .when(subscribed, |row| {
                                row.child(ui::tag("subscribed", theme.primary))
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(brief),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if heading {
                    return this.toggle_branch(group.clone(), cx);
                }
                if branch {
                    this.browse.open.insert(group.clone());
                }
                this.peek(group.clone(), cx);
            }))
            .into_any_element()
    }

    /// The middle column: a header for the selected group or for what else
    /// is listed, the reading mode switch, and the list.
    fn render_threads(&self, cx: &mut Context<Self>) -> AnyElement {
        let (header, empty) = match (self.showing, self.group.clone()) {
            (Showing::Latest, _) => self.render_latest_header(cx),
            (Showing::Replies, _) => self.render_replies_header(cx),
            (Showing::Likes, _) => self.render_likes_header(cx),
            (Showing::Person, _) => self.render_person_header(cx),
            (Showing::Group, Some(group)) => self.render_group_header(group, cx),
            (Showing::Group, None) => {
                return v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .child(ui::hint(
                        match self.sidebar {
                            Sidebar::Subscribed => "Subscribe to a group to see its threads.",
                            Sidebar::Browse => "Choose a group to see its threads.",
                        },
                        cx,
                    ))
                    .into_any_element();
            }
        };
        let theme = cx.theme();
        let mode = self.backend.kremvax().reading_mode();
        let switch = h_flex()
            .px_3()
            .py_1()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("People you don't know:"),
            )
            .child(
                TabBar::new("reading-mode")
                    .segmented()
                    .xsmall()
                    .selected_index(
                        ReadingMode::ALL
                            .iter()
                            .position(|m| *m == mode)
                            .unwrap_or(0),
                    )
                    .on_click(cx.listener(|this, ix: &usize, window, cx| {
                        this.set_reading_mode(ReadingMode::ALL[*ix], cx);
                        this.focus_reading(window, cx);
                    }))
                    .child(Tab::new().label("Show"))
                    .child(Tab::new().label("Collapse"))
                    .child(Tab::new().label("Hide")),
            );
        // The reading mode hides none of one person's posts.
        let switch = (self.showing != Showing::Person).then_some(switch);
        let posts = match self.showing {
            Showing::Latest | Showing::Person => Some(self.render_posts(empty, cx)),
            Showing::Likes => Some(self.render_liked_posts(empty, cx)),
            Showing::Group | Showing::Replies => None,
        };
        if let Some(posts) = posts {
            return v_flex()
                .size_full()
                .child(header)
                .children(switch)
                .child(posts)
                .into_any_element();
        }
        let theme = cx.theme();
        let replies_width = if self.unknown_column { 72. } else { 44. };
        let columns = h_flex()
            .px_3()
            .h(px(24.))
            .gap_2()
            .items_center()
            .text_xs()
            .text_color(theme.muted_foreground)
            .border_b_1()
            .border_color(theme.border)
            .child(div().w(px(10.)))
            .child(div().flex_1().child("Subject"))
            .child(div().w(px(120.)).child("From"))
            .child(div().w(px(replies_width)).text_right().child("Replies"))
            .child(div().w(px(80.)).text_right().child("Latest"));
        let body = if self.thread_rows.is_empty() {
            div().p_3().child(ui::hint(empty, cx)).into_any_element()
        } else {
            uniform_list(
                "threads",
                self.thread_rows.len(),
                cx.processor(|this, range: Range<usize>, _window, cx| {
                    range
                        .map(|ix| this.render_thread_row(ix, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.thread_scroll)
            .flex_1()
            .into_any_element()
        };
        v_flex()
            .size_full()
            .child(header)
            .children(switch)
            .child(columns)
            .child(body)
            .into_any_element()
    }

    /// The selected group's header: its name, what is in it, and
    /// Subscribe or Unsubscribe (and Scan, in Browse). Also what the thread
    /// list says when it is empty.
    fn render_group_header(
        &self,
        group: GroupName,
        cx: &mut Context<Self>,
    ) -> (AnyElement, &'static str) {
        let theme = cx.theme();
        let summary = self.groups.iter().find(|g| g.group == group);
        let subscribed = summary.is_some();
        // In Browse, a top-level name stands for what is under it, not for
        // the group of that name.
        let top_level = group.is_top_level();
        let browsed = self.browsed(&group).filter(|_| !top_level);
        let own = browsed.and_then(|node| node.own.as_ref());
        let mut counts = match (summary, browsed) {
            (Some(s), _) => format!("{}, {} new", ui::plural(s.threads, "thread"), s.unread),
            // A name that is only a branch is described by what is under it.
            (None, Some(_)) => own.map_or_else(String::new, |a| ui::activity_line(a, RECENT_DAYS)),
            (None, None) => String::new(),
        };
        // What the reading mode hides here, as the groups list counts it.
        let hidden: usize = self
            .threads
            .iter()
            .filter(|t| t.muted.is_none())
            .map(|t| t.unknown + usize::from(t.unknown_starter))
            .sum();
        if hidden > 0 {
            ui::add_sentence(
                &mut counts,
                &format!(
                    "{} from people you don't know hidden.",
                    ui::plural(hidden, "post")
                ),
            );
        }
        if let Some(node) = browsed {
            let under = node.groups - usize::from(node.own.is_some());
            if under > 0 {
                ui::add_sentence(
                    &mut counts,
                    &format!("{} under it.", ui::plural(under, "group")),
                );
            }
        }
        if own.is_some_and(|a| a.posts > 0 && !a.indexed) {
            ui::add_sentence(&mut counts, "Posts here come from other Nostr clients.");
        }
        let scanning = self.browse.scanning;
        // A scan drops posts in a top-level name unless the user subscribes
        // to it, and then sync fetches them.
        let scan = (self.sidebar == Sidebar::Browse && !top_level).then(|| {
            Button::new("scan-group")
                .xsmall()
                .ghost()
                .label("Scan")
                .tooltip(format!(
                    "Look on your relays for new posts in {group} and the groups under it"
                ))
                .loading(scanning)
                .disabled(scanning)
                .on_click(cx.listener({
                    let group = group.clone();
                    move |this, _, _, cx| this.start_scan(Some(group.clone()), cx)
                }))
        });
        let button = if subscribed {
            Button::new("unsubscribe")
                .xsmall()
                .ghost()
                .label("Unsubscribe")
                .on_click(cx.listener({
                    let group = group.clone();
                    move |this, _, _, cx| this.unsubscribe(group.clone(), cx)
                }))
        } else {
            Button::new("subscribe-peeked")
                .xsmall()
                .primary()
                .label("Subscribe")
                .on_click(cx.listener({
                    let group = group.clone();
                    move |this, _, _, cx| this.subscribe_to(group.clone(), cx)
                }))
        };
        let header = h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(group.to_string()),
                    )
                    .when(!counts.is_empty(), |col| col.child(ui::hint(counts, cx)))
                    // Sync only asks about subscribed groups (issue #1).
                    .when(!subscribed, |col| {
                        let what_to_do = if top_level {
                            "Subscribe to look again"
                        } else {
                            "Scan to look again, or subscribe"
                        };
                        col.child(div().text_sm().text_color(theme.warning).child(format!(
                            "Kremvax doesn't keep this group up to date. {what_to_do}; \
                             replies to you arrive either way."
                        )))
                    }),
            )
            .children(scan)
            .child(button);
        let only_a_branch = browsed.is_some_and(|node| node.own.is_none());
        let empty = match (subscribed, self.browse.scanning, only_a_branch) {
            // New threads don't go in a top-level name.
            (true, _, _) if top_level => "No threads here yet. Sync to fetch posts.",
            (false, _, _) if top_level => {
                "No threads stored for this group. Subscribe to fetch some."
            }
            (true, _, _) => "No threads here yet. Sync to fetch posts, or start a thread.",
            (false, true, _) => "Looking for this group's threads on your relays…",
            (false, false, true) => {
                "No threads in this group itself: the posts are in the groups under it."
            }
            (false, false, false) => {
                "No threads stored for this group. Scan your relays to look for some, or \
                 start a thread."
            }
        };
        (header.into_any_element(), empty)
    }

    /// The header above the latest posts: how many, what was left out, and
    /// the switch for the user's own. Also what the list says when empty.
    fn render_latest_header(&self, cx: &mut Context<Self>) -> (AnyElement, &'static str) {
        let theme = cx.theme();
        let mine = self.backend.kremvax().include_mine();
        let mut about = String::new();
        if let Some(l) = &self.latest.list {
            if l.posts.len() < l.total {
                about = format!("The latest {} of ", l.posts.len());
            }
            if l.total > 0 {
                about.push_str(&format!(
                    "{}, {} new.",
                    ui::plural(l.total, "post"),
                    l.unread
                ));
            }
            if l.unknown > 0 {
                ui::add_sentence(
                    &mut about,
                    &format!("{} from people you don't know hidden.", l.unknown),
                );
            }
            if l.muted > 0 {
                ui::add_sentence(
                    &mut about,
                    &format!("{} from people or threads you muted not shown.", l.muted),
                );
            }
        }
        let header = h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child("Latest posts"),
                    )
                    .when(!about.is_empty(), |col| col.child(ui::hint(about, cx))),
            )
            .child(
                div().flex_none().child(
                    Switch::new("include-mine")
                        .small()
                        .checked(mine)
                        .label("Include mine")
                        .tooltip("List your own posts too")
                        .on_click(cx.listener(|this, on: &bool, window, cx| {
                            this.set_include_mine(*on, cx);
                            this.focus_reading(window, cx);
                        })),
                ),
            );
        let empty = match (self.groups.is_empty(), mine) {
            (true, _) => {
                "You haven't subscribed to any groups yet. Once you do, their latest posts show \
                 here."
            }
            (false, true) => "No posts yet in the groups you subscribe to. Sync to fetch some.",
            (false, false) => {
                "No posts from other people yet in the groups you subscribe to. Sync to fetch \
                 some."
            }
        };
        (header.into_any_element(), empty)
    }

    /// The header above one person's posts: the way back, who it is, how many
    /// posts are stored here, and what mutes leave out. Also what the list
    /// says when empty.
    fn render_person_header(&self, cx: &mut Context<Self>) -> (AnyElement, &'static str) {
        let Some(person) = self.person() else {
            return (div().into_any_element(), "");
        };
        let theme = cx.theme();
        let author = &person.author;
        let mine = author.pubkey == self.backend.kremvax().public_key();
        let back = Button::new("leave-person")
            .ghost()
            .xsmall()
            .max_w_full()
            .icon(IconName::ArrowLeft)
            .label(match person.from {
                Showing::Latest => "Latest posts".into(),
                Showing::Replies => "Replies to you".into(),
                Showing::Likes => "Likes".into(),
                Showing::Group | Showing::Person => match &self.group {
                    Some(group) => SharedString::from(group.to_string()),
                    None => "Groups".into(),
                },
            })
            .tooltip("Back to the list you came from")
            .on_click(cx.listener(|this, _, window, cx| this.leave_person(window, cx)));
        let title = match mine {
            true => "Your posts".to_string(),
            false => format!("Posts by {}", author.name),
        };
        // Without a profile, the key is the name.
        let key = author.is_named().then(|| view::short_npub(&author.pubkey));
        let (mut about, mut hidden) = (String::new(), 0);
        if let Some(l) = &person.posts.list {
            hidden = l.muted;
            if l.posts.len() < l.total {
                about = format!("The latest {} of ", l.posts.len());
            }
            if l.total > 0 {
                about.push_str(&format!(
                    "{} stored on this computer",
                    ui::plural(l.total, "post")
                ));
                // The user's own never are, nor are those of someone muted.
                if !mine && !person.muted {
                    about.push_str(&format!(", {} new", l.unread));
                }
                about.push('.');
            }
        }
        let posts = ui::plural(hidden, "post");
        let mutes = match (person.muted, person.show_muted) {
            (true, true) => Some(format!("You muted {}. Their posts show here.", author.name)),
            (true, false) if hidden > 0 => {
                Some(format!("You muted {}: {posts} not shown.", author.name))
            }
            (false, true) => Some("Posts in threads you muted show too.".to_string()),
            (false, false) if hidden > 0 => {
                Some(format!("{posts} in threads you muted not shown."))
            }
            _ => None,
        };
        let mutes = mutes.map(|text| {
            h_flex()
                .gap_2()
                .items_center()
                .child(ui::hint(text, cx).min_w_0())
                .child(
                    Button::new("show-muted-posts")
                        .xsmall()
                        .flex_none()
                        .label(if person.show_muted { "Hide" } else { "Show" })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_muted_posts(cx);
                            this.focus_reading(window, cx);
                        })),
                )
        });
        let header = v_flex()
            .px_3()
            .py_2()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            // The button's own padding would set its arrow in from the title.
            .child(h_flex().ml(px(-4.)).child(back))
            .child(
                h_flex()
                    .gap_x_2()
                    .gap_y_1()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .max_w_full()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(title),
                    )
                    .children(trust_tags(author, "person", cx))
                    .children(key.map(|key| ui::hint(key, cx))),
            )
            .map(|col| {
                let about = (!about.is_empty()).then(|| ui::hint(about, cx).into_any_element());
                // Show and Hide stay in one place: of someone muted, the count
                // is there only after Show.
                match person.muted {
                    true => col.children(mutes).children(about),
                    false => col.children(about).children(mutes),
                }
            });
        let empty = match (mine, hidden > 0) {
            (true, true) => "All of your posts here are in threads you muted.",
            (false, true) => "All of their posts here are muted.",
            (true, false) => "Nothing you wrote is stored here.",
            (false, false) => "Nothing by this person is stored here.",
        };
        (header.into_any_element(), empty)
    }

    /// A list of posts, the latest or one person's, and the line that offers
    /// more.
    fn render_posts(&self, empty: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let Some(listing) = self.listing() else {
            return div().into_any_element();
        };
        let id = match self.showing {
            Showing::Person => "person-list",
            _ => "latest-list",
        };
        let list = match &listing.list {
            // Not read yet.
            None => div().into_any_element(),
            Some(l) if l.posts.is_empty() => {
                div().p_3().child(ui::hint(empty, cx)).into_any_element()
            }
            Some(l) => uniform_list(
                id,
                l.posts.len() + usize::from(l.posts.len() < l.total),
                cx.processor(|this, range: Range<usize>, _window, cx| {
                    range
                        .map(|ix| this.render_listed_post(ix, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&listing.scroll)
            .flex_1()
            .into_any_element(),
        };
        v_flex()
            .id("posts")
            .flex_1()
            .min_h_0()
            .track_focus(&self.posts_focus)
            .on_key_down(cx.listener(Self::posts_key))
            .child(list)
            .into_any_element()
    }

    /// A post in a list of them: who wrote it, where and when, and under that
    /// the subject and how the text starts. One person's posts don't repeat
    /// who. After the last, Show more.
    fn render_listed_post(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(list) = self.listing().and_then(|l| l.list.as_ref()) else {
            return div().into_any_element();
        };
        let person = self.person();
        // What is drawn, in which list.
        let id = |latest: &'static str, one: &'static str| match person {
            None => latest,
            Some(_) => one,
        };
        let theme = cx.theme();
        let row = h_flex()
            .id((id("latest-post", "person-post"), ix))
            .w_full()
            .h(px(LATEST_ROW))
            .px_3()
            .gap_2()
            .text_sm();
        let Some(p) = list.posts.get(ix) else {
            let listed = list.posts.len();
            let more = LATEST.min(list.total - listed);
            return row
                .items_center()
                .text_color(theme.muted_foreground)
                .child(div().w(px(10.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(format!("These are the latest {listed} of {}.", list.total)),
                )
                .child(
                    Button::new(id("more-latest", "more-person"))
                        .xsmall()
                        .label("Show more")
                        .tooltip(format!("List {more} more, of those stored here"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_more(cx);
                            this.focus_reading(window, cx);
                        })),
                )
                .into_any_element();
        };
        let post = p.id;
        let selected = self.current_post() == Some(post);
        // Read a moment ago, if the list hasn't been read again since.
        let seen = |open: &OpenThread| open.seen.borrow().marked.contains(&post);
        let new = p.unread && !p.muted && !self.open.as_ref().is_some_and(seen);
        let (who, group) = (ui::mention_tip(&p.author), p.group.to_string());
        let why = match () {
            _ if p.to_your_post => Some("Answers one of your posts"),
            _ if p.in_your_thread => Some("In a thread you started"),
            _ if p.mentions_you => Some("Mentions you"),
            _ => None,
        };
        let why = why.map(|why| {
            div()
                .id((id("latest-for-you", "person-for-you"), ix))
                .flex_none()
                .child(
                    Icon::new(IconName::Inbox)
                        .xsmall()
                        .text_color(theme.primary),
                )
                .tooltip(move |window, cx| Tooltip::new(why).build(window, cx))
        });
        let place = div()
            .id((id("latest-group", "person-group"), ix))
            .min_w_0()
            .truncate()
            .child(group.clone())
            .tooltip(move |window, cx| Tooltip::new(group.clone()).build(window, cx));
        let first_line = h_flex().gap_2().items_center();
        let first_line = match person {
            None => first_line
                .child(
                    h_flex()
                        .flex_none()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .id(("latest-who", ix))
                                .max_w(px(150.))
                                .truncate()
                                .text_color(ui::person_color(&p.author.pubkey))
                                .when(new, |name| name.font_weight(FontWeight::BOLD))
                                .child(p.author.name.clone())
                                .tooltip(move |window, cx| {
                                    Tooltip::new(who.clone()).build(window, cx)
                                }),
                        )
                        .children(trust_icons(&p.author, cx)),
                )
                .children(why)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .justify_end()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(place),
                ),
            Some(person) => first_line
                .child(place.when(new, |place| place.font_weight(FontWeight::BOLD)))
                // Of someone muted, they all are.
                .when(p.muted && !person.muted, |line| {
                    line.child(ui::tag("muted", theme.muted_foreground).flex_none())
                })
                .children(why)
                .child(div().flex_1()),
        };
        let first_line = first_line.child(
            div()
                .flex_none()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(view::post_time(p.created_at, Timestamp::now())),
        );
        // Every post of a thread says the same subject, so it leaves room for
        // what tells them apart.
        let subject = (!p.starts_with_subject()).then(|| {
            div()
                .flex_none()
                .max_w(if p.excerpt.is_empty() {
                    relative(1.)
                } else {
                    relative(0.6)
                })
                .truncate()
                .child(p.subject.split_whitespace().collect::<Vec<_>>().join(" "))
        });
        let text = match (&subject, p.excerpt.is_empty()) {
            (Some(_), false) => format!("· {}", p.excerpt),
            _ => p.excerpt.clone(),
        };
        row.items_start()
            .py_1()
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.list_active))
            .when(!selected, |row| row.hover(|row| row.bg(theme.list_hover)))
            .when(p.muted, |row| row.text_color(theme.muted_foreground))
            .child(
                div()
                    .flex_none()
                    .w(px(10.))
                    .text_color(theme.primary)
                    .child(if new { "●" } else { "" }),
            )
            .child(
                v_flex().flex_1().min_w_0().child(first_line).child(
                    h_flex().gap_1().children(subject).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(text),
                    ),
                ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_alone(post, cx);
                this.focus_reading(window, cx);
            }))
            .test_support()
            .into_any_element()
    }

    /// The header above the threads holding replies to the user: how
    /// many, and what was left out. Also what the list says when empty.
    fn render_replies_header(&self, cx: &mut Context<Self>) -> (AnyElement, &'static str) {
        let theme = cx.theme();
        let mut about = String::new();
        if let Some(r) = &self.replies {
            if !r.replies.is_empty() {
                let mentions = r.replies.iter().filter(|r| r.only_mentions()).count();
                about = format!(
                    "{} in {}, {} new.",
                    ui::replies_and_mentions(r.replies.len() - mentions, mentions),
                    ui::plural(r.threads.len(), "thread"),
                    r.unread()
                );
            }
            if r.unknown > 0 {
                ui::add_sentence(
                    &mut about,
                    &format!("{} from people you don't know hidden.", r.unknown),
                );
            }
            if r.muted > 0 {
                ui::add_sentence(
                    &mut about,
                    &format!("{} from people or threads you muted not shown.", r.muted),
                );
            }
        }
        ui::add_sentence(
            &mut about,
            "Replies to your posts, posts in threads you started, and posts that mention \
             you, in any group, subscribed or not.",
        );
        let header = h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child("Replies to you"),
                    )
                    .child(ui::hint(about, cx)),
            );
        let empty = "No replies to you yet. When someone answers one of your posts, posts \
                     in a thread you started, or mentions you, it shows here, whatever groups \
                     you subscribe to.";
        (header.into_any_element(), empty)
    }

    /// The header above the user's posts that people like: how many, and
    /// what isn't counted. Also what the list says when empty.
    fn render_likes_header(&self, cx: &mut Context<Self>) -> (AnyElement, &'static str) {
        let theme = cx.theme();
        let mut about = String::new();
        if let Some(l) = &self.likes {
            if !l.posts.is_empty() {
                let new = l
                    .posts
                    .iter()
                    .filter(|p| p.new > 0 || self.fresh_likes.contains(&p.id))
                    .count();
                about = format!(
                    "{}, {new} with new likes.",
                    ui::plural(l.posts.len(), "post")
                );
            }
            if l.unknown > 0 {
                ui::add_sentence(
                    &mut about,
                    &format!(
                        "{} from people you don't know not counted.",
                        ui::plural(l.unknown, "like")
                    ),
                );
            }
            if l.muted > 0 {
                ui::add_sentence(
                    &mut about,
                    &format!(
                        "{} from people or in threads you muted not counted.",
                        ui::plural(l.muted, "like")
                    ),
                );
            }
        }
        ui::add_sentence(
            &mut about,
            "Your posts that people like, in any group, subscribed or not.",
        );
        let header = h_flex()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child("Likes"),
                    )
                    .child(ui::hint(about, cx)),
            );
        let empty = "No likes yet. When someone likes one of your posts, it shows here, \
                     whatever groups you subscribe to.";
        (header.into_any_element(), empty)
    }

    /// The user's posts that people like, under their column titles.
    fn render_liked_posts(&self, empty: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let posts = self.likes.as_ref().map_or(0, |l| l.posts.len());
        if posts == 0 {
            return div().p_3().child(ui::hint(empty, cx)).into_any_element();
        }
        let theme = cx.theme();
        let columns = h_flex()
            .px_3()
            .h(px(24.))
            .gap_2()
            .items_center()
            .text_xs()
            .text_color(theme.muted_foreground)
            .border_b_1()
            .border_color(theme.border)
            .child(div().w(px(10.)))
            .child(div().flex_1().child("Who, and which post"))
            .child(div().w(px(LIKED_COUNT)).text_right().child("Likes"))
            .child(div().w(px(80.)).text_right().child("Latest"));
        let rows = uniform_list(
            "liked-posts",
            posts,
            cx.processor(|this, range: Range<usize>, _window, cx| {
                range
                    .map(|ix| this.render_liked_post(ix, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.likes_scroll)
        .flex_1();
        v_flex()
            .flex_1()
            .min_h_0()
            .child(columns)
            .child(rows)
            .into_any_element()
    }

    /// One of the user's posts that people like: who, and under it which
    /// post and its group.
    fn render_liked_post(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(p) = self.likes.as_ref().and_then(|l| l.posts.get(ix)) else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let new = p.new > 0 || self.fresh_likes.contains(&p.id);
        let selected = self.open.as_ref().is_some_and(|o| o.focus == Some(p.id));
        let mut who = p.who();
        if who == "someone" {
            who = "Someone".to_string();
        }
        let tip = ui::likes_tip(&p.likes);
        let id = p.id;
        h_flex()
            .id(("liked-post", ix))
            .w_full()
            .h(px(LIKED_ROW))
            .px_3()
            .gap_2()
            .items_center()
            .text_sm()
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.list_active))
            .when(!selected, |row| row.hover(|row| row.bg(theme.list_hover)))
            .child(
                div()
                    .w(px(10.))
                    .text_color(theme.primary)
                    .child(if new { "●" } else { "" }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .when(new, |d| d.font_weight(FontWeight::BOLD))
                            .child(who),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(p.title().to_string()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .max_w(px(140.))
                                    .truncate()
                                    .child(p.group.to_string()),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w(px(LIKED_COUNT))
                    .gap_1()
                    .justify_end()
                    .items_center()
                    .text_color(theme.muted_foreground)
                    .child(ui::heart(false).xsmall())
                    .child(p.likes.count.to_string()),
            )
            .child(
                div()
                    .w(px(80.))
                    .text_right()
                    .text_color(theme.muted_foreground)
                    .child(view::list_time(p.liked_at, Timestamp::now())),
            )
            .when_some(tip, |row, tip| {
                row.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_at(id, cx);
                this.focus_reading(window, cx);
            }))
            .into_any_element()
    }

    fn render_thread_row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let t = match self.thread_rows[ix] {
            ThreadRow::Thread(i) => &self.threads[i],
            ThreadRow::Unknown(n) => {
                let what = match n {
                    1 => "1 thread started by someone you don't know".to_string(),
                    n => format!("{n} threads started by people you don't know"),
                };
                return h_flex()
                    .id(("thread", ix))
                    .w_full()
                    .h(px(THREAD_ROW))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .border_t_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.list_hover))
                    .child(div().w(px(10.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(if self.show_unknown {
                                format!("{what}:")
                            } else {
                                format!("{what}, not shown.")
                            }),
                    )
                    .child(div().text_color(theme.link).child(if self.show_unknown {
                        "Hide"
                    } else {
                        "Show"
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_unknown_threads(cx)))
                    .into_any_element();
            }
            ThreadRow::Muted(n) => {
                let what = match n {
                    1 => "1 thread you muted".to_string(),
                    n => format!("{n} threads you muted"),
                };
                return h_flex()
                    .id(("thread", ix))
                    .w_full()
                    .h(px(THREAD_ROW))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .border_t_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.list_hover))
                    .child(div().w(px(10.)))
                    .child(div().flex_1().child(if self.show_muted {
                        format!("{what}, or started by someone you muted:")
                    } else {
                        format!("{what}, or started by someone you muted, not shown.")
                    }))
                    .child(div().text_color(theme.link).child(if self.show_muted {
                        "Hide"
                    } else {
                        "Show"
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_muted_threads(cx)))
                    .into_any_element();
            }
            ThreadRow::Older => {
                let fetching = self.fetching_older.is_some();
                let here = self.fetching_older == self.group;
                return h_flex()
                    .id(("thread", ix))
                    .w_full()
                    .h(px(THREAD_ROW))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .border_t_1()
                    .border_color(theme.border)
                    .child(div().w(px(10.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(if fetching && here {
                                "Asking your relays for older threads…"
                            } else {
                                "There may be older threads."
                            }),
                    )
                    .child(
                        Button::new("older-threads")
                            .xsmall()
                            .label("Get more")
                            .tooltip("Fetch the next 100 threads from each of your relays")
                            .loading(fetching && here)
                            .disabled(fetching)
                            .on_click(cx.listener(|this, _, _, cx| this.get_older_threads(cx))),
                    )
                    .into_any_element();
            }
        };
        let selected = self.open.as_ref().is_some_and(|o| o.view.id == t.id);
        let muted = t.muted.is_some();
        let unread = t.unread > 0 && !muted && !t.unknown_starter;
        let id = t.id;
        let replies_width = if self.unknown_column { 72. } else { 44. };
        let replies = h_flex()
            .w(px(replies_width))
            .gap_1()
            .justify_end()
            .child(t.replies.to_string())
            .when(t.unknown > 0, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("+{}", t.unknown)),
                )
            });
        h_flex()
            .id(("thread", ix))
            .w_full()
            .h(px(THREAD_ROW))
            .px_3()
            .gap_2()
            .items_center()
            .text_sm()
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.list_active))
            .when(!selected, |row| row.hover(|row| row.bg(theme.list_hover)))
            .when(muted || t.unknown_starter, |row| {
                row.text_color(theme.muted_foreground)
            })
            .child(div().w(px(10.)).text_color(theme.primary).child(if unread {
                "●"
            } else {
                ""
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(unread, |d| d.font_weight(FontWeight::BOLD))
                    .child(t.subject.clone()),
            )
            .when(muted, |row| {
                row.child(ui::tag("muted", theme.muted_foreground))
            })
            // Replies to the user come from any group: say which.
            .when(self.showing == Showing::Replies, |row| {
                row.child(
                    div()
                        .flex_none()
                        .max_w(px(140.))
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t.group.to_string()),
                )
            })
            .child(
                h_flex()
                    .w(px(120.))
                    .gap_1()
                    .items_center()
                    .text_color(theme.muted_foreground)
                    .child(div().min_w_0().truncate().child(t.author.name.clone()))
                    .children(trust_icons(&t.author, cx)),
            )
            .child(replies)
            .child(
                div()
                    .w(px(80.))
                    .text_right()
                    .text_color(theme.muted_foreground)
                    .child(view::list_time(t.last_post_at, Timestamp::now())),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_tree(window, cx);
                this.pane = Pane::Thread;
                // From one of its posts alone to the thread, at that post.
                let alone = this.open.as_ref().filter(|o| o.alone && o.view.id == id);
                this.go_to = alone.map(|open| GoTo {
                    post: open.chosen,
                    alone: false,
                    reveal: false,
                });
                if let Some(open) = &mut this.open {
                    open.focus = None;
                }
                this.open_thread(id, cx);
            }))
            .test_support()
            .into_any_element()
    }

    fn render_right(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.pane {
            Pane::Compose { view, .. } => view.clone().into_any_element(),
            Pane::Settings { view, .. } => view.clone().into_any_element(),
            Pane::Thread => self.render_thread(cx),
        }
    }

    fn render_thread(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let Some(open) = &self.open else {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(ui::hint(
                    match self.showing {
                        Showing::Latest | Showing::Likes | Showing::Person => {
                            "Choose a post to read it."
                        }
                        Showing::Group | Showing::Replies => "Choose a thread to read it.",
                    },
                    cx,
                ))
                .into_any_element();
        };
        if open.alone {
            return self.render_alone(open, cx);
        }
        let unread = match self.layout {
            ThreadLayout::All => open.view.unread(),
            // It counts down as the reader gets to each.
            ThreadLayout::Tree => open.rows.iter().filter(|r| open.is_new(&r.post)).count(),
        };
        let posts = ui::plural(open.view.posts.len(), "post");
        let mut counts = match unread {
            0 => posts,
            n => format!("{posts}, {n} new"),
        };
        let muted = open.view.posts.iter().filter(|p| p.muted).count();
        if muted > 0 {
            counts.push_str(&format!(", {muted} from people you muted"));
        }
        let hidden = open.view.hidden();
        if hidden > 0 {
            counts.push_str(&format!(", {hidden} from people you don't know"));
        }
        let layout = TabBar::new("thread-layout")
            .segmented()
            .xsmall()
            .selected_index(match self.layout {
                ThreadLayout::All => 0,
                ThreadLayout::Tree => 1,
            })
            .on_click(cx.listener(|this, ix: &usize, window, cx| {
                let layout = [ThreadLayout::All, ThreadLayout::Tree][*ix];
                this.set_layout(layout, window, cx)
            }))
            .child(Tab::new().label("All posts"))
            .child(Tab::new().label("Tree"));
        let header = v_flex()
            .px_4()
            .py_3()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .children(self.render_thread_title(open, cx))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(ui::hint(counts, cx).flex_1().min_w_0())
                    .child(div().flex_none().child(layout)),
            )
            .children(self.render_thread_muted(&open.view, cx))
            .children(self.render_thread_hidden(open, cx));
        let posts = match self.layout {
            ThreadLayout::All => self.render_all_posts(open, cx),
            ThreadLayout::Tree => self.render_tree(open, cx),
        };

        v_flex()
            .size_full()
            .child(header)
            .child(div().flex_1().min_h_0().child(posts))
            .into_any_element()
    }

    /// The group and the subject of the open thread, with Back.
    fn render_thread_title(&self, open: &OpenThread, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let back = self.places.last().map(|place| {
            let tip = format!("Back to \"{}\"", place.open.view.subject);
            let keys = if cfg!(target_os = "macos") {
                "⌘["
            } else {
                "Alt+Left"
            };
            Button::new("back")
                .ghost()
                .xsmall()
                .icon(IconName::ArrowLeft)
                .label("Back")
                .tooltip(format!("{tip} ({keys})"))
                .on_click(cx.listener(|this, _, window, cx| this.go_back(window, cx)))
        });
        let place = h_flex()
            .gap_2()
            .items_center()
            .children(back)
            .child(ui::hint(ui::group_path(open.view.group.as_str()), cx));
        let subject = div()
            .text_xl()
            .font_weight(FontWeight::BOLD)
            .child(open.view.subject.clone());
        [place.into_any_element(), subject.into_any_element()]
    }

    /// The chosen post alone, under its thread's group and subject, with
    /// whom it answers and the way to the whole thread.
    fn render_alone(&self, open: &OpenThread, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let post = open.row(open.chosen).map(|row| &row.post);
        let answers = post.and_then(|post| answered(open, post)).map(|to| {
            let who = ui::mention_label(&to.author);
            let who = match to.mine {
                true => "you",
                false => who.strip_prefix('@').unwrap_or(&who),
            };
            let tip = ui::mention_tip(&to.author);
            ui::hint(format!("In reply to {who}"), cx)
                .truncate()
                .id("in-reply-to")
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        });
        let stub = |post: &PostView| post.muted && !open.revealed.borrow().contains(&post.id);
        let reply = post.filter(|post| !stub(post)).map(|post| {
            let (id, author) = (post.id, post.author.name.clone());
            Button::new("reply-alone").xsmall().label("Reply").on_click(
                cx.listener(move |this, _, window, cx| this.reply(id, author.clone(), window, cx)),
            )
        });
        let posts = ui::plural(open.view.posts.len(), "post");
        let thread = Button::new("show-in-thread")
            .xsmall()
            .label(format!("Show in thread ({posts})"))
            .tooltip("Show the whole thread, at this post")
            .on_click(cx.listener(|this, _, window, cx| this.show_in_thread(window, cx)));
        let header = v_flex()
            .px_4()
            .py_3()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .children(self.render_thread_title(open, cx))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(div().flex_1().min_w(px(100.)).children(answers))
                    .child(h_flex().flex_none().gap_2().children(reply).child(thread)),
            )
            .children(self.render_thread_muted(&open.view, cx));
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .id("alone")
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.alone_focus)
                    .on_key_down(cx.listener(Self::posts_key))
                    .children(self.render_chosen(open, cx)),
            )
            .into_any_element()
    }

    /// The chosen post in full, in a place of its own to scroll in.
    fn render_chosen(&self, open: &OpenThread, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = open.row(open.chosen)?;
        let shown = open.revealed.borrow().contains(&row.post.id);
        let thread = ThreadContext {
            alone: open.alone,
            ..ThreadContext::new(&open.view, &self.clicks)
        };
        let workspace = cx.entity().downgrade();
        // Its own id, so that each post starts at its top.
        let id = SharedString::from(format!("chosen-{}", row.post.id.to_hex()));
        Some(
            div()
                .id(id)
                .size_full()
                .overflow_y_scroll()
                .child(render_post(row, &thread, shown, false, 0, &workspace, cx))
                .into_any_element(),
        )
    }

    /// Every post in the open thread, in full.
    fn render_all_posts(&self, open: &OpenThread, cx: &mut Context<Self>) -> AnyElement {
        let rows = open.rows.clone();
        let items = open.items.clone();
        let seen = open.seen.clone();
        let revealed = open.revealed.clone();
        let focus = open.focus;
        let thread = ThreadContext::new(&open.view, &self.clicks);
        let workspace = cx.entity().downgrade();
        let posts = list(open.list.clone(), move |ix, window, cx| {
            let Some(item) = items.borrow().get(ix).cloned() else {
                return div().into_any_element();
            };
            let row = match item {
                Item::Post(i) => &rows[i],
                Item::Hidden { posts, depth, open } => {
                    return render_hidden_line(&rows, &posts, depth, open, &workspace, cx);
                }
            };
            if row.post.unread {
                let mut s = seen.borrow_mut();
                if s.marked.insert(row.post.id) {
                    s.pending.push(row.post.id);
                    if !s.scheduled {
                        s.scheduled = true;
                        let (workspace, seen) = (workspace.clone(), seen.clone());
                        window.on_next_frame(move |_, cx| {
                            let _ = workspace.update(cx, |this, cx| this.flush_seen(&seen, cx));
                        });
                    }
                }
            }
            let shown = revealed.borrow().contains(&row.post.id);
            render_post(
                row,
                &thread,
                shown,
                focus == Some(row.post.id),
                row.post.depth,
                &workspace,
                cx,
            )
        });
        posts.size_full().into_any_element()
    }

    /// A line for each post in the open thread, over the chosen post.
    fn render_tree(&self, open: &OpenThread, cx: &mut Context<Self>) -> AnyElement {
        let depths: Vec<usize> = open
            .items
            .borrow()
            .iter()
            .map(|item| match item {
                Item::Post(i) => open.rows[*i].post.depth,
                Item::Hidden { depth, .. } => *depth,
            })
            .collect();
        let guides = tree::guides(&depths);
        let lines = uniform_list(
            "tree",
            depths.len(),
            cx.processor(move |this, range: Range<usize>, _window, cx| {
                range
                    .filter_map(|ix| this.render_tree_line(ix, guides.get(ix)?, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.tree_scroll)
        .size_full();

        let post = self.render_chosen(open, cx);
        let needed = px(depths.len() as f32 * tree::ROW + 10.);
        let height = needed.min(self.tree_height).max(px(TREE_MIN_HEIGHT));
        let workspace = cx.entity().downgrade();
        // Each thread has its own divider, as each needs its own height.
        let panes = v_resizable(SharedString::from(format!(
            "tree-{}",
            open.view.id.to_hex()
        )))
        .on_resize(move |state, _, cx| {
            let Some(height) = state.read(cx).sizes().first().copied() else {
                return;
            };
            let _ = workspace.update(cx, |this, _| this.tree_height = height);
        })
        .child(
            resizable_panel()
                .size(height)
                .size_range(px(TREE_MIN_HEIGHT)..Pixels::MAX)
                .child(div().size_full().py_1().child(lines)),
        )
        .child(
            resizable_panel()
                .size_range(px(POST_MIN_HEIGHT)..Pixels::MAX)
                .children(post),
        );
        div()
            .id("tree-view")
            .size_full()
            .track_focus(&self.tree_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if let Some(forward) = up_or_down(event) {
                    this.choose_next(forward, cx);
                    cx.stop_propagation();
                }
            }))
            .child(panes)
            .into_any_element()
    }

    /// A line of the tree: who wrote a post, a changed subject, how it
    /// starts and when, or how many posts the reading mode hides there.
    fn render_tree_line(
        &self,
        ix: usize,
        guides: &[Guide],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        let open = self.open.as_ref()?;
        let item = open.items.borrow().get(ix).cloned()?;
        let line = h_flex()
            .id(("tree-line", ix))
            .w_full()
            .h(px(tree::ROW))
            .px_3()
            .gap_2()
            .items_center()
            .text_sm()
            .cursor_pointer();
        let mark = div().flex_none().w(px(10.)).text_color(theme.primary);
        let row = match item {
            Item::Post(i) => &open.rows[i],
            Item::Hidden {
                posts, open: shown, ..
            } => {
                let first = open.rows[posts[0]].post.id;
                let what = match posts.len() {
                    1 => "1 post from someone you don't know".to_string(),
                    n => format!("{n} posts from people you don't know"),
                };
                return Some(
                    line.text_color(theme.muted_foreground)
                        .hover(|line| line.bg(theme.list_hover))
                        .child(mark)
                        .child(tree::draw(guides, cx))
                        .child(Icon::new(IconName::EyeOff).xsmall().flex_shrink_0())
                        .child(div().flex_1().min_w_0().truncate().italic().child(what))
                        .child(div().flex_none().text_color(theme.link).child(if shown {
                            "Hide"
                        } else {
                            "Show"
                        }))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.toggle_hidden_line(first, cx)),
                        )
                        .into_any_element(),
                );
            }
        };
        let post = &row.post;
        let id = post.id;
        let chosen = id == open.chosen;
        let new = open.is_new(post);
        let quiet = post.muted || post.hidden;
        let excerpt = match () {
            _ if post.muted => "muted".into(),
            _ if post.deleted() => "deleted by its author".into(),
            _ => row.excerpt.clone(),
        };
        Some(
            line.when(chosen, |line| line.bg(theme.list_active))
                .when(!chosen, |line| line.hover(|line| line.bg(theme.list_hover)))
                .child(mark.child(if new { "●" } else { "" }))
                .child(
                    h_flex()
                        .min_w_0()
                        .gap_1()
                        .items_center()
                        .child(tree::draw(guides, cx))
                        .child(
                            div()
                                .min_w_0()
                                .max_w(px(150.))
                                .truncate()
                                .text_color(if quiet {
                                    theme.muted_foreground
                                } else {
                                    row.color
                                })
                                .when(new, |name| name.font_weight(FontWeight::BOLD))
                                .child(post.author.name.clone()),
                        )
                        .children(trust_icons(&post.author, cx)),
                )
                .children(row.new_subject.clone().map(|subject| {
                    div()
                        .flex_shrink_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(subject)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .when(post.muted || post.deleted(), |text| text.italic())
                        .child(excerpt),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(theme.muted_foreground)
                        .child(row.date.clone()),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.focus_tree(window, cx);
                    this.choose(id, cx);
                }))
                .into_any_element(),
        )
    }

    /// What the reading mode hides in the open thread, with a button that
    /// shows it all, or goes back to the reading mode.
    fn render_thread_hidden(
        &self,
        open: &OpenThread,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let hidden = open.view.hidden();
        if hidden == 0 {
            return None;
        }
        let theme = cx.theme();
        let posts = match hidden {
            1 => "1 post from someone you don't know".to_string(),
            n => format!("{n} posts from people you don't know"),
        };
        let text = match (open.show_hidden, open.view.mode) {
            (true, _) => format!("Showing the {posts}, marked unknown."),
            (false, ReadingMode::Trusted) => format!("Your reading mode leaves out {posts}."),
            (false, _) => format!("Your reading mode collapses {posts}."),
        };
        Some(
            h_flex()
                .gap_2()
                .items_center()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(text)
                .child(
                    Button::new("show-hidden")
                        .xsmall()
                        .ghost()
                        .label(if open.show_hidden {
                            "Hide them"
                        } else {
                            "Show them"
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_show_hidden(cx))),
                )
                .into_any_element(),
        )
    }

    /// Why an open thread is left out of the thread list, with a button to
    /// undo it.
    fn render_thread_muted(&self, view: &ThreadView, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let (text, mute, label) = match view.muted? {
            Muted::Thread => (
                "You muted this thread, so it's at the end of the thread list.".to_string(),
                Mute::Thread(view.id),
                format!("\"{}\"", view.subject),
            ),
            Muted::Author => {
                let author = &view.posts.first()?.author;
                (
                    format!(
                        "You muted {}, who started this thread, so it's at the end of the \
                         thread list.",
                        author.name
                    ),
                    Mute::Author(author.pubkey),
                    author.name.clone(),
                )
            }
        };
        Some(
            h_flex()
                .gap_2()
                .items_center()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(text)
                .child(
                    Button::new("unmute-open-thread")
                        .xsmall()
                        .ghost()
                        .label("Unmute")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_mute(mute, false, label.clone(), cx)
                        })),
                )
                .into_any_element(),
        )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let sync = match (&self.sync.last, self.sync.running) {
            (_, true) => "Syncing…".to_string(),
            (None, false) => "Not synced yet.".to_string(),
            (Some(LastSync::Failed { at, error }), false) => {
                format!("Sync failed at {}: {error}", view::utc_datetime(*at))
            }
            (Some(LastSync::Elsewhere { at }), false) => {
                format!("Another Kremvax synced at {}.", view::utc_datetime(*at))
            }
            (Some(LastSync::Done { at, report }), false) => {
                let at = view::utc_datetime(*at);
                let mut text = format!("Synced at {at}: {}", ui::sync_news(report));
                let unreached: Vec<String> = report
                    .relays
                    .iter()
                    .filter(|r| !r.connected)
                    .map(|r| r.url.to_string())
                    .collect();
                if !unreached.is_empty() {
                    text.push_str(&format!(" Could not reach {}.", unreached.join(", ")));
                }
                text
            }
        };
        let waiting = match self.sync.outbox.len() {
            0 => "Nothing waiting to be sent.".to_string(),
            n => format!("{} not sent yet.", ui::plural(n, "item")),
        };
        h_flex()
            .px_3()
            .py_1()
            .gap_3()
            .items_center()
            .text_sm()
            .bg(theme.status_bar)
            .border_t_1()
            .border_color(theme.status_bar_border)
            .child(div().flex_1().min_w_0().truncate().child(sync))
            .child(
                div()
                    .when(!self.sync.outbox.is_empty(), |d| {
                        d.text_color(theme.warning)
                    })
                    .child(waiting),
            )
            .child(
                Button::new("sync-details")
                    .ghost()
                    .xsmall()
                    .label(if self.sync.details {
                        "Hide details"
                    } else {
                        "Details"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sync.details = !this.sync.details;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn render_sync_details(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let mut panel = v_flex()
            .id("sync-details")
            .max_h(px(260.))
            .overflow_y_scroll()
            .px_3()
            .pb_2()
            .text_sm()
            .border_t_1()
            .border_color(theme.border);

        panel = panel.child(ui::section("Last sync", cx));
        match &self.sync.last {
            None => panel = panel.child(ui::hint("Kremvax hasn't synced since it started.", cx)),
            Some(LastSync::Elsewhere { .. }) => {
                panel = panel.child(ui::hint(
                    "Another Kremvax, such as `kremvax sync` in a terminal, had just done it. \
                     You see what it brought.",
                    cx,
                ))
            }
            Some(LastSync::Failed { error, .. }) => {
                panel = panel.child(ui::error_text(error.clone(), cx))
            }
            Some(LastSync::Done { report, .. }) => {
                for r in &report.relays {
                    let state = ui::relay_result(r, report.groups.len());
                    panel = panel.child(
                        h_flex()
                            .gap_3()
                            .child(div().w(px(260.)).truncate().child(r.url.to_string()))
                            .child(
                                div()
                                    .when(!r.connected, |d| d.text_color(theme.danger))
                                    .child(state),
                            ),
                    );
                    for note in ui::relay_notes(r, report.groups.len()) {
                        panel = panel.child(
                            div()
                                .pl(px(272.))
                                .text_color(theme.muted_foreground)
                                .child(note),
                        );
                    }
                }
            }
        }
        panel = panel.child(
            h_flex()
                .pt_1()
                .gap_3()
                .items_center()
                .child(
                    Button::new("whole-sync")
                        .xsmall()
                        .label("Whole sync")
                        .disabled(self.sync.running)
                        .on_click(cx.listener(|this, _, _, cx| this.start_sync(Why::Whole, cx))),
                )
                .child(ui::hint(
                    format!(
                        "Asks about every group in full, which finds most of what came late. \
                         It takes longer. Kremvax does it by itself {}.",
                        pace::how_often_whole(Timestamp::now())
                    ),
                    cx,
                )),
        );

        panel = panel.child(ui::section("Not sent yet", cx));
        if self.sync.outbox.is_empty() {
            panel = panel.child(ui::hint("Everything you wrote has reached a relay.", cx));
        }
        for entry in &self.sync.outbox {
            let mut line = ui::sentence(&view::describe_event(&entry.event));
            if entry.attempts > 0 {
                line.push_str(&format!(
                    " — tried {}",
                    ui::plural(entry.attempts as usize, "time")
                ));
            }
            panel = panel.child(div().child(line));
            if let Some(why) = &entry.last_error {
                panel = panel.child(
                    div()
                        .pl_4()
                        .text_color(theme.muted_foreground)
                        .child(format!("Last problem: {why}")),
                );
            }
        }

        if !self.sync.missed.is_empty() {
            panel = panel.child(ui::section("Not on every relay yet", cx));
            for missed in &self.sync.missed {
                panel = panel.child(
                    h_flex()
                        .gap_3()
                        .child(div().w(px(260.)).truncate().child(missed.relay.to_string()))
                        .child(format!(
                            "{} still to reach it",
                            ui::plural(missed.items, "item")
                        )),
                );
                if let Some(why) = &missed.last_error {
                    panel = panel.child(
                        div()
                            .pl(px(272.))
                            .text_color(theme.muted_foreground)
                            .child(format!("Last problem: {why}")),
                    );
                }
            }
            panel = panel.child(ui::hint(
                "Another relay has these. Kremvax keeps trying for a week.",
                cx,
            ));
        }
        panel.into_any_element()
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let top = self.render_top_bar(cx);
        let notice = self.render_notice(cx);
        let groups = self.render_sidebar(cx);
        let threads = self.render_threads(cx);
        let right = self.render_right(cx);
        let details = self.sync.details.then(|| self.render_sync_details(cx));
        let status = self.render_status_bar(cx);
        v_flex()
            .size_full()
            // The back button some mice have.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.go_back(window, cx)),
            )
            .child(top)
            .children(notice)
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("columns")
                        .child(
                            resizable_panel()
                                .size(px(240.))
                                .size_range(px(GROUPS_MIN_WIDTH)..Pixels::MAX)
                                .child(groups),
                        )
                        .child(
                            resizable_panel()
                                .size(px(520.))
                                .size_range(px(THREADS_MIN_WIDTH)..Pixels::MAX)
                                .child(threads),
                        )
                        .child(
                            resizable_panel()
                                .size_range(px(THREAD_MIN_WIDTH)..Pixels::MAX)
                                .child(right),
                        ),
                ),
            )
            .children(details)
            .child(status)
    }
}

/// How many posts are unread, in a pill beside a name in the groups
/// column.
fn unread_badge(n: usize, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .text_xs()
        .px_1p5()
        .rounded_full()
        .bg(theme.primary)
        .text_color(theme.primary_foreground)
        .child(n.to_string())
}

/// The marks beside a name in a list: a check for someone the user trusts, a
/// crossed circle for someone they chose not to, and a warning for another
/// key with the name of someone they trust.
fn trust_icons(author: &Author, cx: &App) -> impl Iterator<Item = Icon> + use<> {
    let theme = cx.theme();
    [
        (author.trusted, IconName::Check, theme.success),
        (author.distrusted, IconName::Ban, theme.danger),
        (
            author.shares_trusted_name,
            IconName::TriangleAlert,
            theme.warning,
        ),
    ]
    .into_iter()
    .filter(|(shown, ..)| *shown)
    .map(|(_, icon, color)| Icon::new(icon).xsmall().flex_shrink_0().text_color(color))
}

/// Which way a key moves through a list: `true` is down.
fn up_or_down(event: &KeyDownEvent) -> Option<bool> {
    match event.keystroke.key.as_str() {
        _ if event.keystroke.modifiers.modified() => None,
        "down" => Some(true),
        "up" => Some(false),
        _ => None,
    }
}

/// The post that `post` answers. `None` for a first post, and for one that
/// says itself that what it answers isn't here.
fn answered<'a>(open: &'a OpenThread, post: &PostView) -> Option<&'a PostView> {
    let parent = post.parent.filter(|_| !post.missing_parent)?;
    open.row(parent).map(|row| &row.post)
}

/// What drawing a post needs to know about its thread, for its menu, and
/// about the mouse, for its links.
struct ThreadContext {
    id: EventId,
    subject: String,
    muted: Option<Muted>,
    clicks: SteadyClicks,
    /// The post is shown alone, with Reply over it.
    alone: bool,
}

impl ThreadContext {
    fn new(view: &ThreadView, clicks: &SteadyClicks) -> Self {
        Self {
            id: view.id,
            subject: view.subject.clone(),
            muted: view.muted,
            clicks: clicks.clone(),
            alone: false,
        }
    }
}

/// One post in the thread: guide lines for its `depth`, then who wrote it
/// and when, then its text. A muted person's post is a one-line stub
/// unless `shown`. The post the thread was opened at is `marked`.
fn render_post(
    row: &PostRow,
    thread: &ThreadContext,
    shown: bool,
    marked: bool,
    depth: usize,
    workspace: &WeakEntity<Workspace>,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme();
    let post = &row.post;
    let stub = post.muted && !shown;
    let color = if post.muted {
        theme.muted_foreground
    } else {
        row.color
    };

    // Who, when and the tags wrap where there is little room. The buttons
    // beside them don't, so they are always in one place.
    let mut meta = h_flex()
        .flex_1()
        .min_w_0()
        .gap_2()
        .items_center()
        .flex_wrap()
        .child(ui::avatar(&post.author.name, color))
        .child({
            let (workspace, author) = (workspace.clone(), post.author.clone());
            div()
                .id(SharedString::from(format!("author-{}", post.id.to_hex())))
                .font_weight(FontWeight::BOLD)
                .text_color(color)
                .cursor_pointer()
                .hover(|name| name.underline())
                .child(post.author.name.clone())
                .on_click(move |_, window, cx| {
                    let author = author.clone();
                    let _ = workspace.update(cx, |this, cx| this.show_person(author, window, cx));
                })
                .test_support()
        })
        .children(trust_tags(&post.author, &post.id.to_hex(), cx))
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(row.date.clone()),
        );
    if let Some(subject) = &post.changed_subject {
        meta = meta.child(
            div()
                .italic()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(format!("Subject: {subject}")),
        );
    }
    if post.unread {
        meta = meta.child(ui::tag("new", theme.primary));
    }
    if post.pending {
        meta = meta.child(ui::tag("not sent yet", theme.warning));
    }
    if post.missing_parent {
        meta = meta.child(ui::tag(
            "answers a post that isn't here",
            theme.muted_foreground,
        ));
    }
    if post.muted {
        meta = meta.child(ui::tag("muted", theme.muted_foreground));
    }
    if post.hidden {
        meta = meta.child(ui::tag("unknown", theme.muted_foreground));
    }
    let mut buttons = h_flex().flex_none().h(px(NAME_LINE)).gap_2().items_center();
    if post.muted {
        let (workspace, id) = (workspace.clone(), post.id);
        buttons = buttons.child(
            Button::new(SharedString::from(format!("reveal-{}", post.id.to_hex())))
                .ghost()
                .xsmall()
                .label(if shown { "Hide" } else { "Show" })
                .on_click(move |_, _, cx| {
                    let _ = workspace.update(cx, |this, cx| this.toggle_revealed(id, cx));
                }),
        );
    }
    if !stub {
        buttons = buttons.children(likes(post, workspace, cx));
    }
    if !stub && !thread.alone {
        let workspace = workspace.clone();
        let (id, author) = (post.id, post.author.name.clone());
        buttons = buttons.child(
            Button::new(SharedString::from(format!("reply-{}", post.id.to_hex())))
                .ghost()
                .xsmall()
                .label("Reply")
                .on_click(move |_, window, cx| {
                    let author = author.clone();
                    let _ = workspace.update(cx, |this, cx| this.reply(id, author, window, cx));
                }),
        );
    }
    buttons = buttons.child(post_menu(post, thread, workspace));

    let body = match &*row.markdown.borrow() {
        _ if stub => div()
            .italic()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(format!(
                "You muted {}. Show reveals the post.",
                post.author.name
            ))
            .into_any_element(),
        Some(md) => {
            let tips: Vec<(PublicKey, SharedString)> = post
                .mentions
                .iter()
                .map(|m| (m.person.pubkey, ui::mention_tip(&m.person).into()))
                .collect();
            let post_tips: Vec<(EventId, String)> = post
                .links
                .iter()
                .map(|link| (link.id, ui::post_tip(link.to.as_ref())))
                .collect();
            let people: Vec<Author> = post.mentions.iter().map(|m| m.person.clone()).collect();
            let (workspace, id) = (workspace.clone(), post.id);
            let text = TextView::markdown(
                SharedString::from(format!("body-{}", post.id.to_hex())),
                md.clone(),
            )
            .markdown_extensions(MarkdownExtensions::default().raw_html(false))
            .selectable(true)
            // A mention says over it whom it names; a link to a post, how
            // that post starts; a URL, where it goes. An older quote's link
            // says it all itself.
            .link_tooltip(move |url, window, cx| {
                if text::folded(url).is_some() {
                    return cx.new(|_| EmptyView).into();
                }
                if let Some(to) = text::linked_post(url) {
                    let tip = post_tips.iter().find(|(id, _)| *id == to);
                    let tip = tip.map(|(_, tip)| tip.clone()).unwrap_or_default();
                    return ui::wide_tooltip(tip, window, cx);
                }
                let tip = text::mentioned(url)
                    .and_then(|pk| tips.iter().find(|(k, _)| *k == pk))
                    .map_or_else(|| url.clone(), |(_, tip)| tip.clone());
                Tooltip::new(tip).build(window, cx)
            })
            .on_link_click(move |url, _, window, cx| {
                if let Some(quote) = text::folded(url) {
                    let _ = workspace.update(cx, |this, cx| this.toggle_quote(id, quote, cx));
                } else if let Some(to) = text::linked_post(url) {
                    let _ = workspace.update(cx, |this, cx| this.follow(id, to, window, cx));
                } else if let Some(pk) = text::mentioned(url) {
                    let person = people.iter().find(|p| p.pubkey == pk).cloned();
                    let person = person.unwrap_or_else(|| Author::new(pk, None));
                    let _ = workspace.update(cx, |this, cx| this.show_person(person, window, cx));
                } else {
                    cx.open_url(url);
                }
            });
            thread.clicks.over(text).into_any_element()
        }
        None => div()
            .italic()
            .text_color(theme.muted_foreground)
            .child("Deleted by its author.")
            .into_any_element(),
    };

    let content = v_flex()
        .flex_1()
        .min_w_0()
        .max_w(px(MAX_BODY_WIDTH))
        .gap_1()
        .pt_2()
        .pb_3()
        .when(marked, |post| {
            post.px_2().rounded(theme.radius).bg(theme.list_active)
        })
        .child(h_flex().gap_2().items_start().child(meta).child(buttons))
        .child(body);

    indented(depth, content, cx).into_any_element()
}

/// A post's likes: a heart that likes the post or takes that back, filled
/// while the user likes it, and how many people do, who are named in the
/// tooltip. On the user's own posts it is only a count, once someone likes
/// them, and a deleted post has none.
fn likes(post: &PostView, workspace: &WeakEntity<Workspace>, cx: &App) -> Option<AnyElement> {
    if post.deleted() {
        return None;
    }
    let theme = cx.theme();
    let likes = &post.likes;
    let tip = ui::likes_tip(likes);
    let id = SharedString::from(format!("like-{}", post.id.to_hex()));
    if post.mine {
        let tip = tip?;
        return Some(
            h_flex()
                .id(id)
                .flex_none()
                .gap_1()
                .px_1()
                .items_center()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(ui::heart(false).xsmall())
                .child(likes.count.to_string())
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .into_any_element(),
        );
    }
    let (workspace, post, on) = (workspace.clone(), post.id, !likes.mine);
    let heart = ui::heart(likes.mine).when(likes.mine, |heart| heart.text_color(theme.red));
    Some(
        Button::new(id)
            .ghost()
            .xsmall()
            .icon(heart)
            .when(likes.count > 0, |b| b.label(likes.count.to_string()))
            .accessibility_label(if on { "Like" } else { "Take back your like" })
            .tooltip(tip.unwrap_or_else(|| "Like this post".to_string()))
            .on_click(move |_, _, cx| {
                let _ = workspace.update(cx, |this, cx| this.set_like(post, on, cx));
            })
            .into_any_element(),
    )
}

/// A post's body as Markdown, with its older quotes folded but for those
/// that are `open`.
fn body_markdown(post: &PostView, body: &str, open: impl Fn(usize) -> bool) -> String {
    text::markdown_folded(body, |to| link_text(post, to), open)
}

/// How `post`'s text shows a link in it to a person or a post.
fn link_text(post: &PostView, to: Linked) -> String {
    match to {
        Linked::Person(pubkey) => mention(post, &pubkey),
        Linked::Post(id) => match post.linked(&id) {
            Some(to) => ui::post_label(to),
            None => ui::NOT_HERE.to_string(),
        },
    }
}

/// How `post`'s text shows a mention of `pubkey`.
fn mention(post: &PostView, pubkey: &PublicKey) -> String {
    match post.mentions.iter().find(|m| m.person.pubkey == *pubkey) {
        Some(m) => ui::mention_label(&m.person),
        None => format!("@{}", view::short_npub(pubkey)),
    }
}

/// How many posts the reading mode hides, small, with an explanation in a
/// tooltip.
fn hidden_count(id: impl Into<ElementId>, posts: usize, cx: &App) -> Stateful<Div> {
    let tip = format!(
        "{} from people you don't know, hidden by your reading mode",
        ui::plural(posts, "post")
    );
    h_flex()
        .id(id)
        .flex_none()
        .gap_0p5()
        .items_center()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(IconName::EyeOff).xsmall())
        .child(posts.to_string())
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// Guide lines for a post or line `depth` levels deep, then `content`.
fn indented(depth: usize, content: impl IntoElement, cx: &App) -> Div {
    let theme = cx.theme();
    let mut line = div().flex().flex_row().w_full().px_4();
    for _ in 0..depth {
        line = line.child(
            div().w(px(INDENT)).flex_shrink_0().child(
                div()
                    .ml(px(INDENT / 2.))
                    .h_full()
                    .border_l_1()
                    .border_color(theme.border),
            ),
        );
    }
    line.child(content)
}

/// One line for posts the reading mode hides, where they are in the tree:
/// how many, with a button that shows or hides them.
fn render_hidden_line(
    rows: &[PostRow],
    posts: &[usize],
    depth: usize,
    open: bool,
    workspace: &WeakEntity<Workspace>,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme();
    let first = rows[posts[0]].post.id;
    let what = match posts.len() {
        1 => "1 post from someone you don't know".to_string(),
        n => format!("{n} posts from people you don't know"),
    };
    let workspace = workspace.clone();
    let content = h_flex()
        .flex_1()
        .min_w_0()
        .max_w(px(MAX_BODY_WIDTH))
        .gap_2()
        .py_1()
        .items_center()
        .text_sm()
        .text_color(theme.muted_foreground)
        .child(Icon::new(IconName::EyeOff).xsmall().flex_shrink_0())
        .child(div().italic().min_w_0().truncate().child(what))
        .child(div().flex_1())
        .child(
            Button::new(SharedString::from(format!("hidden-{}", first.to_hex())))
                .ghost()
                .xsmall()
                .label(if open { "Hide" } else { "Show" })
                .on_click(move |_, _, cx| {
                    let _ = workspace.update(cx, |this, cx| this.toggle_hidden_line(first, cx));
                }),
        );
    indented(depth, content, cx).into_any_element()
}

/// The tags for how the user stands with a person: "trusted", "trusted via
/// bob" with the whole path in a tooltip, or "not trusted", and "not the bob
/// you trust" for another key with that name. `of` tells the tags of one name
/// on the screen from those of another.
fn trust_tags(author: &Author, of: &str, cx: &App) -> impl Iterator<Item = AnyElement> + use<> {
    let theme = cx.theme();
    let trust = match author.trust_path() {
        _ if author.distrusted => Some(ui::tag("not trusted", theme.danger).into_any_element()),
        _ if !author.trusted => None,
        None => Some(ui::tag("trusted", theme.success).into_any_element()),
        Some(path) => {
            let tip = format!("Trusted through others: you → {path} → {}", author.name);
            Some(
                ui::tag(format!("trusted via {path}"), theme.success)
                    .id(SharedString::from(format!("via-{of}")))
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .into_any_element(),
            )
        }
    };
    let copy = author.shares_trusted_name.then(|| {
        ui::tag(format!("not the {} you trust", author.name), theme.warning).into_any_element()
    });
    trust.into_iter().chain(copy)
}

/// The ⋯ menu on a post: copy a link to it and show it as raw JSON (unless
/// it's deleted), list its author's posts, trust or stop trusting them, not
/// trust them, and mute or unmute them (unless it's the user's), then mute or
/// unmute the thread.
fn post_menu(
    post: &PostView,
    thread: &ThreadContext,
    workspace: &WeakEntity<Workspace>,
) -> impl IntoElement {
    let workspace = workspace.clone();
    let (mine, muted, pubkey, name) = (
        post.mine,
        post.muted,
        post.author.pubkey,
        post.author.name.clone(),
    );
    let (trusted, through_others, distrusted) = (
        post.author.trusted_directly(),
        post.author.trust_path().is_some(),
        post.author.distrusted,
    );
    let (thread_id, thread_muted) = (thread.id, thread.muted == Some(Muted::Thread));
    let id = post.id;
    let link = (!post.deleted()).then(|| text::post_url(&id, &pubkey));
    let subject = format!("\"{}\"", thread.subject);
    let author = post.author.clone();
    Button::new(SharedString::from(format!("menu-{}", post.id.to_hex())))
        .ghost()
        .xsmall()
        .icon(IconName::Ellipsis)
        .tooltip("More")
        .dropdown_menu(move |mut menu, _, _| {
            if let Some(link) = link.clone() {
                let copy = PopupMenuItem::new("Copy link").on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                });
                let workspace = workspace.clone();
                let raw = PopupMenuItem::new("View raw JSON").on_click(move |_, window, cx| {
                    let _ = workspace.update(cx, |this, cx| this.show_raw(id, window, cx));
                });
                menu = menu.item(copy).item(raw).separator();
            }
            let label = match mine {
                true => "Your posts".to_string(),
                false => format!("Posts by {name}"),
            };
            let posts = PopupMenuItem::new(label).on_click({
                let (workspace, author) = (workspace.clone(), author.clone());
                move |_, window, cx| {
                    let author = author.clone();
                    let _ = workspace.update(cx, |this, cx| this.show_person(author, window, cx));
                }
            });
            menu = menu.item(posts);
            if !mine {
                let (workspace, name) = (workspace.clone(), name.clone());
                let label = if trusted {
                    format!("Untrust {name}")
                } else if through_others {
                    format!("Trust {name} yourself")
                } else {
                    format!("Trust {name}")
                };
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    let name = name.clone();
                    let _ =
                        workspace.update(cx, |this, cx| this.set_trust(pubkey, !trusted, name, cx));
                }));
            }
            if !mine {
                // Checked while the user doesn't trust them; choosing it
                // again undoes that.
                let (workspace, name) = (workspace.clone(), name.clone());
                menu = menu.item(
                    PopupMenuItem::new(format!("Don't trust {name}"))
                        .checked(distrusted)
                        .on_click(move |_, _, cx| {
                            let name = name.clone();
                            let _ = workspace.update(cx, |this, cx| {
                                this.set_distrust(pubkey, !distrusted, name, cx)
                            });
                        }),
                );
            }
            if !mine {
                let (workspace, name) = (workspace.clone(), name.clone());
                let label = if muted {
                    format!("Unmute {name}")
                } else {
                    format!("Mute {name}")
                };
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    let name = name.clone();
                    let _ = workspace.update(cx, |this, cx| {
                        this.set_mute(Mute::Author(pubkey), !muted, name, cx)
                    });
                }));
            }
            let (workspace, subject) = (workspace.clone(), subject.clone());
            let label = if thread_muted {
                "Unmute this thread"
            } else {
                "Mute this thread"
            };
            menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let subject = subject.clone();
                let _ = workspace.update(cx, |this, cx| {
                    this.set_mute(Mute::Thread(thread_id), !thread_muted, subject, cx)
                });
            }))
        })
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use gpui_kit::base::TextSelection;
    use gpui_kit::component::{Root, WindowExt as _};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Context, ElementId, Entity, MouseButton, MouseDownEvent,
        MouseMoveEvent, MouseUpEvent, PlatformInput, TestAppContext, Window, point, px,
    };
    use kremvax_client::kremvax_core::thread;
    use kremvax_client::nostr_sdk::prelude::{Event, FinalizeEvent, Keys, MockRelay, Timestamp};
    use kremvax_client::{
        Downloaded, EventId, Fetched, GroupName, Kremvax, Mute, Paths, PublicKey, ReadingMode,
        ThreadLayout, text,
    };
    use tempfile::TempDir;

    use super::{
        LATEST_ROW, LastSync, NAME_LINE, Notice, NoticeButton, OpenThread, Pane, ScrollStrategy,
        Showing, Sidebar, ThreadRow, Why, Workspace,
    };
    use crate::backend::{Backend, runtime};
    use crate::pace;
    use crate::raw;

    /// The third post of the thread, which quotes a quote.
    const QUOTING: &str = "Kay wrote:\n> Kay wrote:\n> > a\n> > b\n> > c\n> > d\n>\n> Two\n\nThree";

    /// The main screen of someone who hasn't read a thread by another:
    /// a post, a reply to it, a reply to that, and another to the first.
    struct Screen<'a> {
        cx: &'a mut TestAppContext,
        window: AnyWindowHandle,
        workspace: Entity<Workspace>,
        backend: Backend,
        posts: [EventId; 4],
        /// Who wrote the thread, and could write more.
        kay: Kremvax,
        _relay: MockRelay,
        _dir: TempDir,
    }

    impl<'a> Screen<'a> {
        fn open(cx: &'a mut TestAppContext) -> Self {
            // Commands run on tokio's threads, which GPUI's test clock
            // doesn't know of.
            cx.executor().allow_parking();
            let dir = tempfile::tempdir().unwrap();
            let (you, posts, kay, relay) = runtime().block_on(async {
                let relay = MockRelay::run().await.unwrap();
                let relays = [relay.url().await];
                let home = |name: &str| Paths::in_dir(dir.path().join(name));
                let group = GroupName::parse("comp.lang.lisp").unwrap();
                let kay = Kremvax::init(home("kay"), &relays).await.unwrap();
                let first = kay.post_thread(&group, "Macros", "One").await.unwrap().id;
                let reply = async |to: EventId, body: &str| {
                    kay.post_reply(&to, None, body).await.unwrap().id
                };
                let second = reply(first, "Two").await;
                let third = reply(second, QUOTING).await;
                let fourth = reply(first, "Four").await;
                kay.sync().await.unwrap();
                let you = Kremvax::init(home("you"), &relays).await.unwrap();
                you.set_auto_sync(false).unwrap();
                you.subscribe(&group).unwrap();
                you.sync().await.unwrap();
                // Replies written within a second have no order of their
                // own, so take the thread's.
                let view = you.thread(&first).await.unwrap();
                let posts: Vec<EventId> = view.posts.iter().map(|p| p.id).collect();
                for id in [first, second, third, fourth] {
                    assert!(posts.contains(&id));
                }
                (you, posts.try_into().unwrap(), kay, relay)
            });
            let backend = Backend::from(you);
            cx.update(gpui_kit::init);
            let mut workspace = None;
            let window = cx.add_window(|window, cx| {
                let view = cx.new(|cx| Workspace::new(backend.clone(), window, cx));
                workspace = Some(view.clone());
                Root::new(view, window, cx)
            });
            Self {
                cx,
                window: window.into(),
                workspace: workspace.unwrap(),
                backend,
                posts,
                kay,
                _relay: relay,
                _dir: dir,
            }
        }

        fn update(
            &mut self,
            change: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>),
        ) {
            let workspace = self.workspace.clone();
            self.cx
                .update_window(self.window, |_, window, cx| {
                    workspace.update(cx, |this, cx| change(this, window, cx));
                    window.render_frame(cx);
                })
                .unwrap();
            self.cx.run_until_parked();
        }

        fn press(&mut self, key: &str) {
            self.cx
                .update_window(self.window, |_, window, cx| window.press(key, cx))
                .unwrap();
            self.cx.run_until_parked();
        }

        /// Start a sync, and wait for it and what it asks for after it.
        fn sync(&mut self, start: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
            self.update(|this, _, cx| start(this, cx));
            self.wait_until(|s| s.reading(|this| !this.sync.running));
        }

        fn reading<R>(&mut self, read: impl FnOnce(&Workspace) -> R) -> R {
            self.workspace.read_with(self.cx, |this, _| read(this))
        }

        /// How many threads the list shows.
        fn listed(&mut self) -> usize {
            self.reading(|this| this.threads.len())
        }

        /// As if the window's last sync had begun so many seconds ago.
        fn last_synced(&mut self, secs: u64) {
            let began = Timestamp::from(Timestamp::now().as_secs() - secs);
            self.update(|this, _, _| this.sync.began = Some(began));
        }

        /// Kay starts another thread, and sends it.
        fn kay_writes(&self, subject: &str) {
            let group = GroupName::parse("comp.lang.lisp").unwrap();
            runtime().block_on(async {
                self.kay.post_thread(&group, subject, "x").await.unwrap();
                self.kay.sync().await.unwrap();
            });
        }

        /// Draw frames until `done`, while commands finish.
        #[track_caller]
        fn wait_until(&mut self, mut done: impl FnMut(&mut Self) -> bool) {
            let start = Instant::now();
            while !done(self) {
                assert!(start.elapsed() < Duration::from_secs(20), "timed out");
                std::thread::sleep(Duration::from_millis(5));
                self.update(|_, _, _| {});
            }
        }

        fn thread<R>(&mut self, read: impl FnOnce(&OpenThread) -> R) -> Option<R> {
            self.workspace
                .read_with(self.cx, |this, _| this.open.as_ref().map(read))
        }

        /// A post of the user's that links to each of `to`, in a thread of
        /// its own.
        fn linking(&self, to: &[EventId]) -> EventId {
            let kay = self.kay.public_key();
            let links: Vec<String> = to.iter().map(|id| text::post_url(id, &kay)).collect();
            let body = links.join(" ");
            let group = GroupName::parse("comp.lang.lisp").unwrap();
            let k = self.backend.kremvax();
            let post = k.post_thread(&group, "Links", &body);
            runtime().block_on(post).unwrap().id
        }

        /// Open a thread as a click in the thread list does. If it is open
        /// already, wait until it has been read again: its rows are new.
        fn read(&mut self, thread: EventId) {
            let before = self.thread(|open| open.rows.clone());
            self.update(|this, _, cx| this.open_thread(thread, cx));
            self.wait_until(|s| {
                let same = |open: &OpenThread| {
                    let old = before.as_ref();
                    old.is_some_and(|rows| Rc::ptr_eq(rows, &open.rows))
                };
                s.opened() == Some(thread) && s.thread(same) == Some(false)
            });
        }

        fn follow(&mut self, from: EventId, to: EventId) {
            self.update(|this, window, cx| this.follow(from, to, window, cx));
        }

        fn click(&mut self, button: impl Into<ElementId>) {
            self.cx
                .update_window(self.window, |_, window, cx| window.click(button, cx))
                .unwrap();
            self.cx.run_until_parked();
        }

        fn opened(&mut self) -> Option<EventId> {
            self.thread(|open| open.view.id)
        }

        /// Choose Latest posts, and wait until `count` are listed.
        fn list_latest(&mut self, count: usize) {
            self.click("latest-posts");
            self.wait_until(|s| s.latest().len() == count);
        }

        fn latest(&mut self) -> Vec<EventId> {
            self.reading(|this| {
                let posts = this.latest.posts().iter();
                posts.map(|p| p.id).collect()
            })
        }

        /// How many of the latest posts there are, and how many are new.
        fn latest_counts(&mut self) -> (usize, usize) {
            self.reading(|this| this.latest.list.as_ref().map(|l| (l.total, l.unread)))
                .unwrap()
        }

        /// Click one of the latest posts, by its place in the list.
        fn click_latest(&mut self, ix: usize) {
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.click(("latest-post", ix), cx)
                })
                .unwrap();
            self.wait_opened();
        }

        /// Click the name over a post on the right, and wait until `count` of
        /// that person's posts are listed.
        #[track_caller]
        fn list_person(&mut self, post: EventId, count: usize) {
            self.update(|_, _, _| {});
            self.click(format!("author-{}", post.to_hex()));
            self.wait_listed(count);
        }

        /// Wait until a person's posts are listed, `count` of them.
        #[track_caller]
        fn wait_listed(&mut self, count: usize) {
            self.wait_until(|s| {
                s.reading(|this| {
                    let posts = this.person().and_then(|p| p.posts.list.as_ref());
                    posts.is_some_and(|l| l.posts.len() == count)
                })
            });
        }

        /// Whose posts are listed, if one person's are.
        fn person(&mut self) -> Option<PublicKey> {
            self.reading(|this| this.person().map(|p| p.author.pubkey))
        }

        fn persons(&mut self) -> Vec<EventId> {
            self.reading(|this| {
                let posts = this.person().unwrap().posts.posts();
                posts.iter().map(|p| p.id).collect()
            })
        }

        /// How many posts of theirs there are, how many are new, and how many
        /// mutes leave out.
        fn person_counts(&mut self) -> (usize, usize, usize) {
            self.reading(|this| {
                let list = this.person().unwrap().posts.list.as_ref().unwrap();
                (list.total, list.unread, list.muted)
            })
        }

        /// Click one of them, by its place in the list.
        fn click_persons(&mut self, ix: usize) {
            self.click(("person-post", ix));
            self.wait_opened();
        }

        /// How far down the thread list is scrolled.
        fn threads_scrolled(&mut self) -> f32 {
            self.reading(|this| {
                let offset = this.thread_scroll.0.borrow().base_handle.offset();
                -offset.y / px(1.)
            })
        }

        /// Press the button at the start of the text of the first post on the
        /// right, and let go of it `by` pixels further.
        fn press_text(&mut self, by: f32) {
            self.update(|_, _, _| {});
            // The text starts under the line with its author.
            let post = self.thread(|open| open.list.bounds_for_item(0)).flatten();
            let at = post.unwrap().origin + point(px(28.), px(NAME_LINE + 22.));
            self.cx
                .update_window(self.window, |_, window, cx| {
                    let to = at + point(px(by), px(0.));
                    let button = MouseButton::Left;
                    let mut send = |event: PlatformInput| {
                        window.dispatch_event(event, cx);
                        window.render_frame(cx);
                    };
                    let moved = |position, pressed_button| {
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position,
                            pressed_button,
                            ..Default::default()
                        })
                    };
                    send(moved(at, None));
                    send(PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position: at,
                        click_count: 1,
                        ..Default::default()
                    }));
                    // A mouse tells of each step on the way.
                    for step in 1..=4 {
                        let part = point(px(by * step as f32 / 4.), px(0.));
                        send(moved(at + part, Some(button)));
                    }
                    send(PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position: to,
                        click_count: 1,
                        ..Default::default()
                    }));
                })
                .unwrap();
            self.cx.run_until_parked();
        }

        /// Wait until the post that was chosen is open: its rows are new.
        #[track_caller]
        fn wait_opened(&mut self) {
            self.wait_until(|s| s.reading(|this| this.go_to.is_none()));
        }

        /// The post shown alone, if one is.
        fn alone(&mut self) -> Option<EventId> {
            self.thread(|open| open.alone.then_some(open.chosen))
                .flatten()
        }

        /// Whether the window has drawn something with this id.
        fn drawn(&mut self, id: &'static str) -> bool {
            self.update(|_, _, _| {});
            self.cx
                .update_window(self.window, |_, window, _| window.try_find(id).is_some())
                .unwrap()
        }

        /// As many posts by someone else, an hour apart, in a group the user
        /// then follows too, the newest first.
        fn many_posts(&mut self, count: u64) -> Vec<EventId> {
            let group = GroupName::parse("comp.lang.scheme").unwrap();
            let keys = Keys::generate();
            let now = Timestamp::now().as_secs();
            let posts: Vec<_> = (1..=count)
                .map(|n| {
                    let at = Timestamp::from(now - n * 60 * 60);
                    let post = thread(&group, &format!("Post {n}"), "x").custom_created_at(at);
                    post.finalize(&keys).unwrap()
                })
                .collect();
            runtime().block_on(async {
                for post in &posts {
                    self._relay.add_event(post.clone()).await.unwrap();
                }
                let you = self.backend.kremvax();
                you.subscribe(&group).unwrap();
                you.sync().await.unwrap();
            });
            posts.iter().map(|p| p.id).collect()
        }

        /// How far down the latest posts are scrolled, in rows.
        fn latest_scrolled(&mut self) -> f32 {
            self.reading(|this| {
                let offset = this.latest.scroll.0.borrow().base_handle.offset();
                -offset.y / px(LATEST_ROW)
            })
        }

        /// How many places Back can go to.
        fn places(&mut self) -> usize {
            self.workspace
                .read_with(self.cx, |this, _| this.places.len())
        }

        fn notice(&mut self) -> Option<(String, Option<&'static str>)> {
            self.workspace.read_with(self.cx, |this, _| {
                let Notice { text, button, .. } = this.notice.as_ref()?;
                let button = button.as_ref().map(|b| match b {
                    NoticeButton::Undo(_) => "undo",
                    NoticeButton::Download(_) => "download",
                    NoticeButton::TryAgain(_) => "try again",
                    NoticeButton::Open(_) => "open",
                });
                Some((text.clone(), button))
            })
        }

        /// What the text of a post in the open thread says, as Markdown.
        fn markdown(&mut self, id: EventId) -> String {
            let body = |open: &OpenThread| open.row(id).unwrap().markdown.borrow().clone();
            self.thread(body).flatten().unwrap().to_string()
        }

        fn chosen(&mut self) -> Option<EventId> {
            self.thread(|open| open.chosen)
        }

        /// The posts the store has as unread, by their places.
        fn unread(&self) -> Vec<usize> {
            let view = runtime()
                .block_on(self.backend.kremvax().thread(&self.posts[0]))
                .unwrap();
            let unread = view.posts.iter().enumerate().filter(|(_, p)| p.unread);
            unread.map(|(i, _)| i).collect()
        }
    }

    /// A post that came too late for the checks. Sync doesn't bring it, and
    /// Whole sync, under Details, does.
    #[gpui_kit::test]
    fn whole_sync_finds_what_came_late(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let math = GroupName::parse("sci.math").unwrap();
        screen.backend.kremvax().subscribe(&math).unwrap();
        screen.sync(|this, cx| this.start_sync(Why::Asked, cx));
        let hour_ago = Timestamp::from(Timestamp::now().as_secs() - 60 * 60);
        let late = thread(&math, "Late", "x").custom_created_at(hour_ago);
        let late = late.finalize(&Keys::generate()).unwrap();
        runtime()
            .block_on(screen._relay.add_event(late.clone()))
            .unwrap();
        let here = |s: &Screen| {
            let found = s.backend.kremvax().thread(&late.id);
            runtime().block_on(found).is_ok()
        };

        screen.click("sync");
        screen.wait_until(|s| s.reading(|this| !this.sync.running));
        assert!(!here(&screen));
        screen.update(|this, _, _| this.sync.details = true);
        screen.click("whole-sync");
        screen.wait_until(|s| s.reading(|this| !this.sync.running));
        assert!(here(&screen));
        let (whole, late) = screen.reading(|this| match &this.sync.last {
            Some(LastSync::Done { report, .. }) => {
                (report.relays[0].whole, report.relays[0].only_whole)
            }
            _ => panic!("no report"),
        });
        assert_eq!((whole, late), (2, 1));
    }

    /// In the background it waits an hour, and back in front it syncs at once.
    /// The window hears of both from the desktop.
    #[gpui_kit::test]
    fn coming_back_to_the_window_syncs(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        screen.update(|this, _, cx| this.open_thread(posts[0], cx));
        screen.wait_until(|s| s.listed() == 1);
        screen.backend.kremvax().set_auto_sync(true).unwrap();
        // Whether a sync has begun since `last_synced`. It may be over already.
        let synced = |s: &mut Screen| {
            s.cx.run_until_parked();
            let now = Timestamp::now();
            let began = s.reading(|this| pace::just_now(this.sync.began, now));
            s.wait_until(|s| s.reading(|this| !this.sync.running));
            began
        };
        let tick = |s: &mut Screen| {
            s.cx.executor().advance_clock(pace::TICK);
            synced(s)
        };
        let to_front = |s: &mut Screen, window: AnyWindowHandle| {
            s.cx.update_window(window, |_, window, _| window.activate_window())
                .unwrap();
            synced(s)
        };
        let window = screen.window;
        to_front(&mut screen, window);

        // Another window in front of it.
        let other = screen.cx.add_window(|_, _| gpui_kit::Empty);
        to_front(&mut screen, other.into());
        assert!(screen.reading(|this| !this.sync.in_front));
        screen.kay_writes("New");
        screen.last_synced(10 * 60);
        assert!(!tick(&mut screen), "not in the background");
        assert!(to_front(&mut screen, window), "at once");
        screen.wait_until(|s| s.listed() == 2);

        // While it stays in front, every few minutes.
        screen.last_synced(4 * 60);
        assert!(!tick(&mut screen));
        screen.last_synced(5 * 60);
        assert!(tick(&mut screen));
        // In the background, every hour.
        to_front(&mut screen, other.into());
        screen.last_synced(60 * 60);
        assert!(tick(&mut screen));

        // And never, if the user wants none of it.
        screen.backend.kremvax().set_auto_sync(false).unwrap();
        screen.last_synced(3 * 60 * 60);
        assert!(!tick(&mut screen));
        assert!(!to_front(&mut screen, window));
    }

    /// When `kremvax sync` in a terminal has just done it, the window shows
    /// what that brought and asks no relay, unless something waits to be sent.
    #[gpui_kit::test]
    fn a_sync_in_a_terminal_will_do(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        screen.update(|this, _, cx| this.open_thread(posts[0], cx));
        screen.wait_until(|s| s.listed() == 1);
        screen.kay_writes("New");
        let paths = screen.backend.kremvax().paths().clone();
        runtime().block_on(async {
            let terminal = Kremvax::open(paths).await.unwrap();
            terminal.catch_up().await.unwrap();
        });
        // Nothing to hear from the relay, as that would bring this one too.
        screen.kay_writes("Newer");
        screen.sync(|this, cx| this.start_sync(Why::Time, cx));
        let elsewhere =
            |this: &Workspace| matches!(this.sync.last, Some(LastSync::Elsewhere { .. }));
        assert!(screen.reading(elsewhere));
        screen.wait_until(|s| s.listed() == 2);

        let group = GroupName::parse("comp.lang.lisp").unwrap();
        let mine = screen.backend.kremvax().post_thread(&group, "Mine", "x");
        runtime().block_on(mine).unwrap();
        screen.sync(|this, cx| this.start_sync(Why::Time, cx));
        assert!(!screen.reading(elsewhere));
        screen.wait_until(|s| s.listed() == 4);
        assert!(screen.reading(|this| this.sync.outbox.is_empty()));
    }

    /// What the user does while a sync runs is followed by another, as
    /// thorough as the most that was asked for. Time passing isn't.
    #[gpui_kit::test]
    fn a_change_during_a_sync_is_sent_after_it(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        screen.update(|this, _, cx| {
            this.start_sync(Why::Asked, cx);
            this.start_sync(Why::Time, cx);
            assert_eq!(this.sync.again, None);
            this.start_sync(Why::Whole, cx);
            this.start_sync(Why::Change, cx);
            assert_eq!(this.sync.again, Some(Why::Whole));
        });
        screen.wait_until(|s| s.reading(|this| !this.sync.running));
        let whole = screen.reading(|this| match &this.sync.last {
            Some(LastSync::Done { report, .. }) => report.relays[0].whole,
            _ => panic!("no report"),
        });
        assert_eq!(whole, 1, "the second one was whole");
    }

    #[gpui_kit::test]
    fn the_tree_marks_read_only_the_posts_it_shows(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        screen.update(|this, window, cx| {
            this.set_layout(ThreadLayout::Tree, window, cx);
            this.open_thread(posts[0], cx);
        });
        screen.wait_until(|s| s.chosen() == Some(posts[0]));
        screen.wait_until(|s| s.unread() == [1, 2, 3]);

        screen.press("down");
        screen.press("down");
        assert_eq!(screen.chosen(), Some(posts[2]));
        screen.press("up");
        assert_eq!(screen.chosen(), Some(posts[1]));
        screen.wait_until(|s| s.unread() == [3]);

        // Neither end wraps round.
        screen.press("up");
        screen.press("up");
        assert_eq!(screen.chosen(), Some(posts[0]));
        assert_eq!(screen.unread(), [3]);

        // Opened anew, it starts at what is new.
        screen.update(|this, _, cx| {
            this.open = None;
            this.open_thread(posts[0], cx);
        });
        screen.wait_until(|s| s.chosen() == Some(posts[3]));
        screen.press("down");
        assert_eq!(screen.chosen(), Some(posts[3]));
        screen.wait_until(|s| s.unread().is_empty());
    }

    #[gpui_kit::test]
    fn switching_keeps_the_post_and_is_remembered(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        screen.update(|this, window, cx| {
            this.set_layout(ThreadLayout::Tree, window, cx);
            this.open_thread(posts[0], cx);
        });
        screen.wait_until(|s| s.chosen() == Some(posts[0]));
        assert_eq!(screen.backend.kremvax().thread_layout(), ThreadLayout::Tree);
        screen.press("down");
        screen.press("down");
        screen.update(|this, window, cx| this.set_layout(ThreadLayout::All, window, cx));
        assert_eq!(screen.thread(|open| open.focus), Some(Some(posts[2])));
        assert_eq!(screen.backend.kremvax().thread_layout(), ThreadLayout::All);
        // The keys are the tree's only.
        screen.press("up");
        assert_eq!(screen.chosen(), Some(posts[2]));

        // Everything fits, so the post is still in view.
        screen.update(|this, window, cx| this.set_layout(ThreadLayout::Tree, window, cx));
        assert_eq!(screen.chosen(), Some(posts[2]));
    }

    #[gpui_kit::test]
    fn an_opened_quote_stays_open_when_the_thread_is_read_again(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        screen.update(|this, _, cx| this.open_thread(posts[0], cx));
        screen.wait_until(|s| s.chosen().is_some());
        let quoting = screen
            .thread(|open| {
                let row = open
                    .rows
                    .iter()
                    .find(|r| r.post.body.as_deref() == Some(QUOTING));
                row.unwrap().post.id
            })
            .unwrap();
        // The older quote's lines, and what its link says.
        let shown = |s: &mut Screen| {
            s.thread(|open| {
                let body = open
                    .row(quoting)
                    .unwrap()
                    .markdown
                    .borrow()
                    .clone()
                    .unwrap();
                (body.contains("> > a"), body.contains("[Hide older quotes]"))
            })
            .unwrap()
        };
        assert_eq!(shown(&mut screen), (false, false));
        screen.update(|this, _, cx| this.toggle_quote(quoting, 0, cx));
        assert_eq!(shown(&mut screen), (true, true));

        // As after a sync: the rows are new ones.
        let before = screen.thread(|open| open.rows.clone()).unwrap();
        screen.update(|this, _, cx| this.open_thread(posts[0], cx));
        screen.wait_until(|s| {
            s.thread(|open| !Rc::ptr_eq(&open.rows, &before))
                .unwrap_or(false)
        });
        assert_eq!(shown(&mut screen), (true, true));
        screen.update(|this, _, cx| this.toggle_quote(quoting, 0, cx));
        assert_eq!(shown(&mut screen), (false, false));
    }

    #[gpui_kit::test]
    fn a_latest_post_is_shown_alone_and_only_it_is_read(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        screen.list_latest(4);
        let latest = screen.latest();
        assert_eq!(screen.latest_counts(), (4, 4));
        assert_eq!(screen.unread().len(), 4, "listing marks nothing read");
        // The places of some of the listed posts in their thread, in order.
        let places = |listed: &[usize]| {
            let place = |ix: &usize| posts.iter().position(|id| *id == latest[*ix]);
            let mut places: Vec<usize> = listed.iter().filter_map(place).collect();
            places.sort();
            places
        };

        screen.click_latest(1);
        assert_eq!(screen.alone(), Some(latest[1]));
        screen.wait_until(|s| s.latest_counts() == (4, 3));
        assert_eq!(screen.unread(), places(&[0, 2, 3]));
        assert_eq!(screen.latest(), latest, "what is read stays listed");
        assert!(screen.drawn("show-in-thread"));

        // Up and down go through the list, each post as it is shown.
        screen.press("down");
        screen.wait_until(|s| s.alone() == Some(latest[2]));
        screen.wait_until(|s| s.unread() == places(&[0, 3]));
        screen.press("up");
        screen.press("up");
        screen.press("up");
        screen.wait_until(|s| s.alone() == Some(latest[0]));
        screen.wait_until(|s| s.unread() == places(&[3]));
        // Going through them leaves nowhere to go back to.
        assert_eq!(screen.places(), 0);

        // One is being opened when a sync ends, which reads the open thread
        // again.
        screen.update(|this, _, cx| {
            this.open_alone(latest[2], cx);
            this.read_again(cx);
        });
        screen.wait_opened();
        assert_eq!(screen.alone(), Some(latest[2]));

        // Nor does a key throw away a draft.
        screen.update(|this, window, cx| {
            this.new_thread(window, cx);
            this.posts_focus.focus(window, cx);
        });
        screen.press("down");
        assert!(screen.reading(|this| matches!(this.pane, Pane::Compose { .. })));
        assert_eq!(screen.alone(), Some(latest[2]));
    }

    #[gpui_kit::test]
    fn show_in_thread_and_back_to_the_post_alone(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        for layout in [ThreadLayout::Tree, ThreadLayout::All] {
            screen.update(|this, window, cx| this.set_layout(layout, window, cx));
            screen.list_latest(4);
            // One with a post before it in the thread and one after it, and
            // the same in the list.
            let latest = screen.latest();
            let ix = (1..3).find(|ix| latest[*ix] != posts[0] && latest[*ix] != posts[3]);
            let ix = ix.unwrap_or(1);
            screen.click_latest(ix);
            assert_eq!(screen.alone(), Some(latest[ix]));
            let places = screen.places();

            screen.click("show-in-thread");
            screen.wait_opened();
            assert_eq!(screen.alone(), None);
            assert_eq!(screen.opened(), Some(posts[0]));
            assert_eq!(screen.chosen(), Some(latest[ix]));
            assert_eq!(screen.places(), places + 1);
            assert!(!screen.drawn("show-in-thread"));
            assert_eq!(screen.reading(|this| this.current_post()), Some(latest[ix]));
            if layout == ThreadLayout::Tree {
                // The keys are the tree's, and the list marks where it is.
                let at = posts.iter().position(|id| *id == latest[ix]).unwrap();
                let next = posts[if at == 3 { 2 } else { at + 1 }];
                screen.press(if at == 3 { "up" } else { "down" });
                assert_eq!(screen.chosen(), Some(next));
                assert_eq!(screen.alone(), None);
                assert_eq!(screen.reading(|this| this.current_post()), Some(next));
            }

            screen.click("back");
            assert_eq!(screen.alone(), Some(latest[ix]), "at once");
            assert_eq!(screen.places(), places);
            // The thread is read again meanwhile, which changes nothing.
            let before = screen.thread(|open| open.rows.clone()).unwrap();
            screen.update(|this, _, cx| this.read_again(cx));
            screen.wait_until(|s| {
                let same = |open: &OpenThread| Rc::ptr_eq(&open.rows, &before);
                s.thread(same) == Some(false)
            });
            assert_eq!(screen.alone(), Some(latest[ix]));
            // And the keys are the list's again.
            screen.press("down");
            screen.wait_until(|s| s.alone() == Some(latest[ix + 1]));
            screen.update(|this, _, _| this.open = None);
        }

        // Its thread, chosen in the thread list, is shown whole.
        screen.list_latest(4);
        screen.click_latest(2);
        let alone = screen.alone().unwrap();
        let lisp = GroupName::parse("comp.lang.lisp").unwrap();
        screen.update(|this, _, cx| this.select_group(lisp, cx));
        screen.wait_until(|s| s.listed() == 1);
        assert_eq!(screen.alone(), Some(alone));
        screen
            .cx
            .update_window(screen.window, |_, window, cx| {
                window.click(("thread", 0usize), cx)
            })
            .unwrap();
        screen.wait_opened();
        assert_eq!((screen.alone(), screen.chosen()), (None, Some(alone)));
    }

    #[gpui_kit::test]
    fn include_mine_is_remembered(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let mine = screen.linking(&[screen.posts[0]]);
        screen.list_latest(4);
        assert!(!screen.latest().contains(&mine));
        let latest = screen.latest();
        screen.click_latest(3);

        screen.click("include-mine");
        screen.wait_until(|s| s.latest().len() == 5);
        assert!(screen.latest().contains(&mine));
        assert_eq!(screen.alone(), Some(latest[3]));
        let paths = screen.backend.kremvax().paths().clone();
        let again = runtime().block_on(Kremvax::open(paths)).unwrap();
        assert!(again.include_mine());

        // Another list and back.
        screen.click("replies-to-you");
        screen.list_latest(5);
        screen.click("include-mine");
        screen.wait_until(|s| s.latest() == latest);
        assert!(!screen.backend.kremvax().include_mine());
        // The keys are the list's after that.
        screen.press("up");
        screen.wait_until(|s| s.alone() == Some(latest[2]));
    }

    /// After a sync, the post stays chosen, and what the reader sees of the
    /// list stays where it is.
    #[gpui_kit::test]
    fn the_latest_posts_stay_in_place_through_a_sync(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let many = screen.many_posts(120);
        screen.list_latest(50);
        // Kay's four are the newest.
        assert_eq!(screen.latest()[4..], many[..46]);
        assert_eq!(screen.latest_counts(), (124, 124), "listed or not");

        screen.update(|this, _, _| this.latest.scroll.scroll_to_item(30, ScrollStrategy::Top));
        screen.update(|_, _, _| {});
        assert_eq!(screen.latest_scrolled(), 30.);
        screen.click_latest(32);
        assert_eq!(screen.alone(), Some(many[28]));
        for subject in ["New", "Newer"] {
            screen.kay_writes(subject);
        }
        screen.sync(|this, cx| this.start_sync(Why::Asked, cx));
        // None of the fifty made room for the two.
        screen.wait_until(|s| s.latest().len() == 52);
        assert_eq!(screen.latest()[6..], many[..46]);
        assert_eq!(screen.latest_scrolled(), 32.);
        assert_eq!(screen.alone(), Some(many[28]));
        screen.wait_until(|s| s.latest_counts() == (126, 125));
        screen.press("down");
        screen.wait_until(|s| s.alone() == Some(many[29]));
        assert_eq!(screen.latest_scrolled(), 32., "it was in view");

        // Fifty more, and then all there are.
        for (listed, last) in [(102, 51), (126, 101)] {
            screen.update(|this, _, _| {
                this.latest
                    .scroll
                    .scroll_to_item(last + 1, ScrollStrategy::Bottom)
            });
            screen.update(|_, _, _| {});
            let scrolled = screen.latest_scrolled();
            screen.click("more-latest");
            screen.wait_until(|s| s.latest().len() == listed);
            assert_eq!(screen.latest_scrolled(), scrolled);
        }
        assert_eq!(screen.latest()[6..], many[..]);
        assert!(!screen.drawn("more-latest"));

        // With all that is in view gone, as when strangers are hidden, it
        // starts at the newest again.
        screen.update(|this, _, _| {
            let all = this.latest.list.clone().unwrap();
            let mut fewer = all.clone();
            fewer.posts.truncate(60);
            this.latest.scroll_to(px(70. * LATEST_ROW));
            this.latest.set(fewer);
            assert_eq!(this.latest.scroll.0.borrow().base_handle.offset().y, px(0.));
            this.latest.set(all);
        });

        // At the top, what comes in is seen.
        screen.update(|this, _, _| this.latest.scroll.scroll_to_item(0, ScrollStrategy::Top));
        screen.update(|_, _, _| {});
        screen.kay_writes("Newest");
        screen.sync(|this, cx| this.start_sync(Why::Asked, cx));
        screen.wait_until(|s| s.latest().len() == 127);
        assert_eq!(screen.latest_scrolled(), 0.);

        // From another list, it starts anew.
        screen.click("likes-of-you");
        screen.list_latest(50);
        assert_eq!(screen.latest_scrolled(), 0.);
    }

    /// Of every group stored here, followed or not, and whatever the reading
    /// mode, each to be read as the latest posts are.
    #[gpui_kit::test]
    fn a_name_lists_that_persons_posts_from_every_group(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let (posts, kay) = (screen.posts, screen.kay.public_key());
        let math = GroupName::parse("sci.math").unwrap();
        let primes = runtime().block_on(async {
            let post = screen.kay.post_thread(&math, "Primes", "x").await;
            screen.kay.sync().await.unwrap();
            let you = screen.backend.kremvax();
            you.scan(Some(&math)).await.unwrap();
            you.set_reading_mode(ReadingMode::Trusted).unwrap();
            you.post_reply(&posts[0], None, "Not Kay's").await.unwrap();
            post.unwrap().id
        });
        // Where a post is read once it has been shown.
        screen.update(|this, window, cx| this.set_layout(ThreadLayout::Tree, window, cx));
        screen.read(posts[0]);
        screen.list_person(posts[0], 5);
        assert_eq!(screen.person(), Some(kay));
        let listed = screen.persons();
        for post in posts.into_iter().chain([primes]) {
            assert!(listed.contains(&post));
        }
        // The first was read as its thread opened.
        screen.wait_until(|s| s.person_counts() == (5, 4, 0));
        assert!(!screen.drawn("include-mine"));
        assert_eq!(screen.opened(), Some(posts[0]), "still open");

        // A click shows that post alone, and only it is read.
        let at = listed.iter().position(|id| *id == primes).unwrap();
        screen.click_persons(at);
        assert_eq!(screen.alone(), Some(primes));
        screen.wait_until(|s| s.person_counts() == (5, 3, 0));
        assert_eq!(screen.persons(), listed, "what is read stays listed");

        // The keys go through the list, and Back is the right side's own.
        let next = if at == 4 { 3 } else { at + 1 };
        screen.press(if at == 4 { "up" } else { "down" });
        screen.wait_until(|s| s.alone() == Some(listed[next]));
        screen.click("show-in-thread");
        screen.wait_opened();
        assert_eq!((screen.alone(), screen.opened()), (None, Some(posts[0])));
        screen.press("alt-left");
        assert_eq!(screen.alone(), Some(listed[next]));
        assert_eq!(screen.person(), Some(kay));

        // The name of the person whose posts they are changes nothing.
        screen.list_person(listed[next], 5);
        assert_eq!(screen.alone(), Some(listed[next]));
    }

    /// An `@name` in a post and the post's menu lead there too. Someone with
    /// no posts here has an empty list.
    #[gpui_kit::test]
    fn a_mention_and_the_menu_list_a_persons_posts(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        let (kay, nobody) = (screen.kay.public_key(), Keys::generate().public_key());
        let you = screen.backend.kremvax().public_key();
        let group = GroupName::parse("comp.lang.lisp").unwrap();
        let naming = |s: &Screen, who: &PublicKey| {
            let post = s.backend.kremvax();
            let post = runtime().block_on(post.post_thread(&group, "Who", &text::mention_url(who)));
            post.unwrap().id
        };
        let (to_kay, to_nobody) = (naming(&screen, &kay), naming(&screen, &nobody));
        for (post, who, count) in [(to_kay, kay, 4), (to_nobody, nobody, 0)] {
            screen.read(post);
            screen.press_text(0.);
            screen.wait_listed(count);
            assert_eq!(screen.person(), Some(who));
            assert_eq!(screen.opened(), Some(post));
        }

        for (post, who, count) in [(posts[0], kay, 4), (to_kay, you, 2)] {
            screen.read(post);
            screen.update(|_, _, _| {});
            screen.click(format!("menu-{}", post.to_hex()));
            // After Copy link, View raw JSON and a line.
            screen
                .cx
                .update_window(screen.window, |_, window, cx| {
                    window.render_frame(cx);
                    window.within("popup-menu").click(3usize, cx)
                })
                .unwrap();
            screen.wait_listed(count);
            assert_eq!(screen.person(), Some(who));
            // The keys are the list's after that.
            let first = screen.persons()[0];
            screen.press("down");
            screen.wait_until(|s| s.alone() == Some(first));
        }
    }

    /// The arrow leads to the list the reader came from, also by way of a
    /// second person, and finds it as it was left, with what came in since.
    #[gpui_kit::test]
    fn the_arrow_finds_the_latest_posts_as_they_were_left(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let many = screen.many_posts(120);
        screen.list_latest(50);
        screen.update(|this, _, cx| this.show_more(cx));
        screen.wait_until(|s| s.latest().len() == 100);
        screen.update(|this, _, _| this.latest.scroll.scroll_to_item(70, ScrollStrategy::Top));
        screen.update(|_, _, _| {});
        screen.click_latest(72);
        assert_eq!(screen.alone(), Some(many[68]));

        // Theirs are more than it lists at first, and a list of their own.
        screen.list_person(many[68], 50);
        assert_eq!(screen.persons(), many[..50]);
        assert_eq!(screen.person_counts().0, 120);
        screen.update(|this, _, _| {
            let scroll = &this.person().unwrap().posts.scroll;
            scroll.scroll_to_item(50, ScrollStrategy::Bottom);
        });
        screen.update(|_, _, _| {});
        screen.click("more-person");
        screen.wait_listed(100);
        assert_eq!(screen.persons(), many[..100]);

        // On to another person, and then something comes in.
        let kays = screen.posts[0];
        screen.update(|this, _, cx| this.open_alone(kays, cx));
        screen.wait_until(|s| s.alone() == Some(kays));
        screen.list_person(kays, 4);
        screen.kay_writes("New");
        screen.sync(|this, cx| this.start_sync(Why::Asked, cx));
        screen.wait_listed(5);
        assert_eq!(screen.latest_scrolled(), 70.);

        screen.click("leave-person");
        assert_eq!(screen.person(), None);
        assert!(screen.reading(|this| this.showing == Showing::Latest));
        assert!(screen.latest().len() >= 100, "at once");
        screen.wait_until(|s| s.latest().len() == 101);
        assert_eq!(screen.latest_scrolled(), 71., "at the same posts");
        assert_eq!(screen.latest()[5..], many[..96]);
        assert_eq!(screen.alone(), Some(kays), "the right side stays");
        // The keys are this list's.
        screen.click_latest(73);
        screen.press("down");
        screen.wait_until(|s| s.alone() == Some(many[69]));
    }

    #[gpui_kit::test]
    fn the_arrow_finds_the_threads_as_they_were_left(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        // Where a post is read once it has been shown.
        screen.update(|this, window, cx| this.set_layout(ThreadLayout::Tree, window, cx));
        let many = screen.many_posts(60);
        let scheme = GroupName::parse("comp.lang.scheme").unwrap();
        runtime().block_on(async {
            let you = screen.backend.kremvax();
            you.mute(Mute::Thread(many[59])).await.unwrap();
        });
        screen.update(|this, _, cx| {
            this.refresh_groups(cx);
            this.select_group(scheme.clone(), cx);
        });
        screen.wait_until(|s| s.reading(|this| this.groups.len()) == 2 && s.listed() == 60);
        screen.update(|this, _, cx| {
            this.toggle_muted_threads(cx);
            // The first that isn't in view yet.
            this.thread_scroll.scroll_to_item(30, ScrollStrategy::Top);
        });
        screen.update(|_, _, _| {});
        let rows = screen.reading(|this| this.thread_rows.len());
        let scrolled = screen.threads_scrolled();
        assert!(rows == 61 && scrolled > 0.);

        // Another person's after the first, and back at once.
        screen.read(many[21]);
        screen.list_person(many[21], 50);
        screen.read(posts[0]);
        screen.list_person(posts[0], 4);
        let left = |s: &mut Screen| {
            let rows = s.reading(|this| {
                assert!(this.showing == Showing::Group);
                (this.group.clone(), this.show_muted, this.thread_rows.len())
            });
            (rows, s.threads_scrolled())
        };
        let as_left = ((Some(scheme.clone()), true, rows), scrolled);
        screen.click("leave-person");
        assert_eq!(left(&mut screen), as_left);
        // And so after it has been read again, with all that is read now.
        screen.wait_until(|s| s.reading(|this| this.threads.iter().any(|t| t.unread == 0)));
        assert_eq!(left(&mut screen), as_left);

        // The lists above the groups are found again too.
        for (entry, what) in [
            ("replies-to-you", Showing::Replies),
            ("likes-of-you", Showing::Likes),
        ] {
            screen.click(entry);
            screen.list_person(posts[0], 4);
            assert!(screen.reading(|this| this.under() == what));
            screen.click("leave-person");
            assert!(screen.reading(|this| this.showing == what));
        }

        // Choosing a group in the left column leaves a person's posts too, and
        // starts at its top.
        screen.list_person(posts[0], 4);
        screen.update(|this, _, cx| this.select_group(scheme.clone(), cx));
        screen.wait_until(|s| s.listed() == 60);
        screen.update(|_, _, _| {});
        assert_eq!(left(&mut screen), ((Some(scheme), false, 60), 0.));
    }

    /// A group looked into from Browse is found there again. One the user no
    /// longer follows gives way to the first they do, as without a person's
    /// posts over it.
    #[gpui_kit::test]
    fn the_arrow_from_a_group_not_followed(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        let lisp = GroupName::parse("comp.lang.lisp").unwrap();
        let math = GroupName::parse("sci.math").unwrap();
        let primes = runtime().block_on(async {
            let post = screen.kay.post_thread(&math, "Primes", "x").await;
            screen.kay.sync().await.unwrap();
            let you = screen.backend.kremvax();
            you.scan(Some(&math)).await.unwrap();
            post.unwrap().id
        });
        // Where a post is read once it has been shown.
        screen.update(|this, window, cx| this.set_layout(ThreadLayout::Tree, window, cx));
        screen.update(|this, _, cx| {
            this.show_browse(cx);
            this.peek(math.clone(), cx);
        });
        screen.wait_until(|s| s.reading(|this| !this.browse.scanning));
        screen.wait_until(|s| s.listed() == 1);
        screen.read(primes);
        screen.list_person(primes, 5);
        screen.update(|this, _, cx| this.show_subscribed(cx));
        // Reading a post reads the groups again, too.
        let at = screen.persons().iter().position(|id| *id == posts[0]);
        screen.click_persons(at.unwrap());
        screen.wait_until(|s| s.person_counts() == (5, 3, 0));
        let group = |s: &mut Screen| s.reading(|this| this.group.clone());
        assert_eq!(group(&mut screen), Some(math.clone()));
        screen.click("leave-person");
        assert_eq!(group(&mut screen), Some(math));
        assert!(screen.reading(|this| this.sidebar == Sidebar::Browse));
        screen.wait_until(|s| s.listed() == 1);

        let many = screen.many_posts(3);
        screen.update(|this, _, cx| {
            this.show_subscribed(cx);
            this.refresh_groups(cx);
        });
        screen.wait_until(|s| s.reading(|this| this.groups.len()) == 2);
        assert_eq!(group(&mut screen), Some(lisp.clone()));
        screen.list_person(posts[0], 5);
        screen.backend.kremvax().unsubscribe(&lisp).unwrap();
        screen.update(|this, _, cx| this.refresh_groups(cx));
        screen.wait_until(|s| s.reading(|this| this.groups.len()) == 1);
        assert_eq!(screen.person(), Some(screen.kay.public_key()));
        screen.click("leave-person");
        let scheme = GroupName::parse("comp.lang.scheme").unwrap();
        assert_eq!(group(&mut screen), Some(scheme.clone()));
        screen.wait_until(|s| s.listed() == many.len());

        // The other lists are beside Browse and the subscribed groups alike.
        screen.click("latest-posts");
        screen.update(|this, _, cx| this.show_browse(cx));
        screen.list_person(posts[0], 5);
        screen.update(|this, _, cx| this.show_subscribed(cx));
        screen.click("leave-person");
        assert!(screen.reading(|this| this.showing == Showing::Latest));
        assert!(screen.reading(|this| this.sidebar == Sidebar::Subscribed));
        screen.update(|this, _, cx| this.select_group(scheme.clone(), cx));

        // With none left, there are none to go back to.
        screen.list_person(posts[0], 5);
        screen.backend.kremvax().unsubscribe(&scheme).unwrap();
        screen.update(|this, _, cx| this.refresh_groups(cx));
        screen.wait_until(|s| s.reading(|this| this.groups.is_empty()));
        screen.click("leave-person");
        assert_eq!((screen.person(), group(&mut screen)), (None, None));
    }

    #[gpui_kit::test]
    fn a_muted_persons_posts_are_listed_behind_show(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let (posts, kay) = (screen.posts, screen.kay.public_key());
        let mute = |s: &Screen, mute: Mute, on: bool| {
            let k = s.backend.kremvax();
            let done = runtime().block_on(async {
                match on {
                    true => k.mute(mute).await,
                    false => k.unmute(mute).await,
                }
            });
            assert!(done.unwrap());
        };
        screen.read(posts[0]);
        screen.list_person(posts[0], 4);
        assert!(!screen.drawn("show-muted-posts"));
        mute(&screen, Mute::Author(kay), true);
        screen.update(|this, _, cx| this.mutes_changed(cx));
        screen.wait_listed(0);
        assert_eq!(screen.person_counts(), (0, 0, 4));
        assert!(screen.reading(|this| this.person().unwrap().muted));

        screen.click("show-muted-posts");
        screen.wait_listed(4);
        let listed = screen.persons();
        // Each is shown with its text, by click or key.
        let shown = |s: &mut Screen| {
            let alone = s.alone().unwrap();
            s.drawn("reply-alone")
                && s.thread(|open| open.revealed.borrow().contains(&alone)) == Some(true)
        };
        screen.click_persons(1);
        assert_eq!(screen.alone(), Some(listed[1]));
        assert!(shown(&mut screen));
        screen.press("down");
        screen.wait_until(|s| s.alone() == Some(listed[2]));
        assert!(shown(&mut screen));
        screen.click("show-muted-posts");
        screen.wait_listed(0);

        // The name over a muted person's post leads there as well.
        screen.click("leave-person");
        screen.update(|this, _, cx| this.open_at(posts[0], cx));
        screen.wait_opened();
        screen.list_person(posts[0], 0);
        assert!(screen.drawn("show-muted-posts"));

        // Of someone who isn't muted, those in muted threads.
        mute(&screen, Mute::Author(kay), false);
        mute(&screen, Mute::Thread(posts[0]), true);
        screen.kay_writes("New");
        screen.sync(|this, cx| this.start_sync(Why::Asked, cx));
        screen.wait_listed(1);
        assert_eq!(screen.person_counts(), (1, 1, 4));
        screen.click("show-muted-posts");
        screen.wait_listed(5);
        screen.click("show-muted-posts");
        screen.wait_listed(1);
    }

    /// The user's name at the top lists their own. A press there that moves a
    /// little isn't taken as moving the window, which the test platform
    /// couldn't do, and a draft stays, with the keyboard.
    #[gpui_kit::test]
    fn the_users_name_lists_their_own_posts(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let first = screen.linking(&[screen.posts[0]]);
        // In a group they don't follow.
        let math = GroupName::parse("sci.math").unwrap();
        let k = screen.backend.kremvax().clone();
        let second = k.post_thread(&math, "Primes", "x");
        let second = runtime().block_on(second).unwrap().id;
        screen.wait_until(|s| s.reading(|this| this.me.is_some()));
        screen.update(|this, window, cx| this.new_thread(window, cx));
        screen
            .cx
            .update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.input("sci.math", cx);
                let at = window.find("my-posts").bounds().center();
                window.drag(at, at + point(px(4.), px(1.)), cx);
            })
            .unwrap();
        screen.wait_listed(2);
        assert_eq!(screen.person(), Some(k.public_key()));
        let listed = screen.persons();
        assert!(listed.contains(&first) && listed.contains(&second));
        assert_eq!(screen.person_counts(), (2, 0, 0));
        assert!(screen.reading(|this| matches!(this.pane, Pane::Compose { .. })));
        screen.update(|this, window, _| assert!(!this.posts_focus.is_focused(window)));
        screen.click("leave-person");
        assert!(screen.reading(|this| matches!(this.pane, Pane::Compose { .. })));
        screen.update(|this, window, _| assert!(!this.posts_focus.is_focused(window)));

        // Without a draft, the keys are the list's.
        screen.update(|this, _, _| this.pane = Pane::Thread);
        screen.click("my-posts");
        screen.wait_listed(2);
        screen.press("down");
        screen.wait_until(|s| s.alone() == Some(listed[0]));
    }

    #[gpui_kit::test]
    fn after_a_reply_the_post_it_answers_stays_shown(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        screen.list_latest(4);
        let latest = screen.latest();
        screen.click_latest(1);
        screen.click("reply-alone");
        screen.wait_until(|s| s.reading(|this| matches!(this.pane, Pane::Compose { .. })));
        screen
            .cx
            .update_window(screen.window, |_, window, cx| window.input("Indeed.", cx))
            .unwrap();
        screen.press("secondary-enter");
        screen.wait_until(|s| s.reading(|this| matches!(this.pane, Pane::Thread)));
        screen.wait_until(|s| s.thread(|open| open.rows.len()) == Some(5));
        assert_eq!(screen.alone(), Some(latest[1]));
        assert_eq!(screen.places(), 0);
        assert_eq!(screen.unread().len(), 3, "no other was shown");
        // And the keys go on from there.
        screen.press("down");
        screen.wait_until(|s| s.alone() == Some(latest[2]));
    }

    #[gpui_kit::test]
    fn a_link_opens_its_post_and_back_returns(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        let links = screen.linking(&[posts[2], posts[0]]);
        screen.read(links);
        assert!(screen.markdown(links).contains("[↗ Macros · "));
        assert_eq!(screen.places(), 0);

        screen.follow(links, posts[2]);
        screen.wait_until(|s| s.opened() == Some(posts[0]));
        assert_eq!(screen.thread(|open| open.focus), Some(Some(posts[2])));
        assert_eq!(screen.chosen(), Some(posts[2]));
        assert_eq!(screen.places(), 1);
        assert_eq!(screen.notice(), None);

        // From there to another thread and back, twice, by key and button.
        screen.read(links);
        assert_eq!(screen.places(), 2);
        screen.press("alt-left");
        assert_eq!(screen.opened(), Some(posts[0]), "at once");
        assert_eq!(screen.thread(|open| open.focus), Some(Some(posts[2])));
        // The thread is read again meanwhile, which goes nowhere.
        screen.update(|this, _, cx| this.open_thread(posts[0], cx));
        screen.update(|_, _, _| {});
        screen.click("back");
        assert_eq!(screen.opened(), Some(links));
        assert_eq!(screen.places(), 0);
        screen.press("alt-left");
        assert_eq!(screen.opened(), Some(links), "nothing to go back to");
    }

    #[gpui_kit::test]
    fn back_finds_the_thread_as_it_was_left(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        // A link in the thread to a post in the same one.
        let reply = {
            let k = screen.backend.kremvax();
            let link = text::post_url(&posts[1], &screen.kay.public_key());
            let body = format!("As in {link}");
            runtime()
                .block_on(k.post_reply(&posts[3], None, &body))
                .unwrap()
                .id
        };
        screen.update(|this, window, cx| this.set_layout(ThreadLayout::Tree, window, cx));
        screen.read(posts[0]);
        let quoting = screen
            .thread(|open| {
                let quotes = |body: &str| body == QUOTING;
                let mut rows = open.rows.iter();
                let row = rows.find(|r| r.post.body.as_deref().is_some_and(quotes));
                row.unwrap().post.id
            })
            .unwrap();
        screen.update(|this, _, cx| {
            this.toggle_quote(quoting, 0, cx);
            this.choose(reply, cx);
        });
        screen.follow(reply, posts[1]);
        screen.wait_until(|s| s.chosen() == Some(posts[1]));
        assert_eq!(screen.places(), 1);

        screen.press("alt-left");
        assert_eq!(screen.chosen(), Some(reply));
        assert!(screen.markdown(quoting).contains("[Hide older quotes]"));

        // Left in the tree, found among all the posts: at the same one.
        screen.follow(reply, posts[1]);
        screen.wait_until(|s| s.chosen() == Some(posts[1]));
        screen.update(|this, window, cx| this.set_layout(ThreadLayout::All, window, cx));
        screen.press("alt-left");
        assert_eq!(screen.thread(|open| open.focus), Some(Some(reply)));

        // A draft in front of the thread is not to be lost to it.
        screen.follow(reply, posts[1]);
        screen.wait_until(|s| s.places() == 1);
        screen.update(|this, window, cx| this.new_thread(window, cx));
        screen.press("alt-left");
        assert_eq!(screen.places(), 1);
    }

    #[gpui_kit::test]
    fn a_link_to_a_post_the_reading_mode_hides_shows_it(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        let links = screen.linking(&[posts[2]]);
        for mode in [ReadingMode::Collapse, ReadingMode::Trusted] {
            screen.backend.kremvax().set_reading_mode(mode).unwrap();
            screen.read(posts[0]);
            let line = |s: &mut Screen| s.thread(|open| open.line_of(posts[2])).flatten();
            assert_eq!(line(&mut screen), None, "{mode:?}");
            screen.read(links);
            screen.follow(links, posts[2]);
            screen.wait_until(|s| s.opened() == Some(posts[0]));
            assert!(line(&mut screen).is_some(), "{mode:?}");
        }
    }

    #[gpui_kit::test]
    fn a_post_not_here_is_downloaded_only_when_asked_for(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let (first, reply) = runtime().block_on(async {
            let group = GroupName::parse("comp.lang.scheme").unwrap();
            let kay = &screen.kay;
            let first = kay.post_thread(&group, "Continuations", "One").await;
            let first = first.unwrap().id;
            let reply = kay.post_reply(&first, None, "Two").await.unwrap().id;
            kay.sync().await.unwrap();
            (first, reply)
        });
        let links = screen.linking(&[reply]);
        screen.read(links);
        assert!(screen.markdown(links).contains("[⇣ a post you don"));

        screen.follow(links, reply);
        let (_, button) = screen.notice().unwrap();
        assert_eq!(button, Some("download"));
        screen.wait_until(|_| true);
        assert_eq!(screen.opened(), Some(links));
        let stored = |s: &Screen| {
            let k = s.backend.kremvax();
            runtime().block_on(k.linked_post(&reply)).unwrap().is_some()
        };
        assert!(!stored(&screen), "not asked for yet");

        screen.click("download");
        // It may be done already.
        assert!(screen.notice().is_none_or(|(_, button)| button.is_none()));
        screen.wait_until(|s| s.opened() == Some(first));
        assert_eq!(screen.chosen(), Some(reply));
        assert_eq!(screen.notice(), None);

        // The link says what it leads to now.
        screen.press("alt-left");
        assert_eq!(screen.opened(), Some(links));
        screen.wait_until(|s| s.markdown(links).contains("[↗ Continuations · "));
    }

    /// The thread list ends with a line that offers older threads, for as
    /// long as there may be some.
    #[gpui_kit::test]
    fn the_thread_list_offers_older_threads(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let group = GroupName::parse("comp.lang.scheme").unwrap();
        runtime().block_on(async {
            let keys = Keys::generate();
            let now = Timestamp::now().as_secs();
            for day in 1..=130 {
                let post = thread(&group, &format!("Day {day}"), "x")
                    .custom_created_at(Timestamp::from(now - day * 24 * 60 * 60));
                let post = post.finalize(&keys).unwrap();
                screen._relay.add_event(post).await.unwrap();
            }
            let you = screen.backend.kremvax();
            you.subscribe(&group).unwrap();
            you.sync().await.unwrap();
        });
        // How many threads it lists, and whether it offers more.
        let listed = |s: &mut Screen| {
            s.workspace.read_with(s.cx, |this, _| {
                let offers = matches!(this.thread_rows.last(), Some(ThreadRow::Older));
                (this.threads.len(), offers)
            })
        };
        let scheme = group.clone();
        screen.update(|this, _, cx| this.refresh_groups(cx));
        screen.wait_until(|s| s.workspace.read_with(s.cx, |this, _| this.groups.len()) == 2);
        screen.update(|this, _, cx| this.select_group(scheme, cx));
        screen.wait_until(|s| listed(s) == (100, true));

        // Another group has no more, and isn't offered any.
        let lisp = GroupName::parse("comp.lang.lisp").unwrap();
        screen.update(|this, _, cx| this.select_group(lisp, cx));
        screen.wait_until(|s| listed(s) == (1, false));

        screen.update(|this, _, cx| this.select_group(group, cx));
        screen.wait_until(|s| listed(s) == (100, true));
        screen.update(|this, _, _| {
            this.thread_scroll
                .scroll_to_item(this.thread_rows.len() - 1, ScrollStrategy::Bottom)
        });
        screen.update(|_, _, _| {});
        screen.click("older-threads");
        screen.wait_until(|s| listed(s) == (130, false));
        assert_eq!(screen.notice(), None);
    }

    #[gpui_kit::test]
    fn a_download_does_not_pull_the_reader_away(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        let nowhere = EventId::from_byte_array([9; 32]);
        let links = screen.linking(&[posts[2], nowhere]);
        screen.read(links);
        let got = |fetched| Downloaded {
            fetched,
            relays: Vec::new(),
        };
        let here = got(Fetched::Post { thread: posts[0] });
        screen.update(|this, _, cx| this.downloaded(posts[2], Some(posts[0]), &here, cx));
        assert_eq!(screen.opened(), Some(links));
        assert_eq!(screen.notice().unwrap().1, Some("open"));
        // Opening it would lose a draft, so that isn't offered over one.
        screen.update(|this, window, cx| this.new_thread(window, cx));
        let offered = |s: &mut Screen| {
            s.cx.update_window(s.window, |_, window, _| window.try_find("open").is_some())
                .unwrap()
        };
        screen.update(|_, _, _| {});
        assert!(!offered(&mut screen));
        screen.update(|this, _, cx| {
            this.pane = super::Pane::Thread;
            cx.notify();
        });
        assert!(offered(&mut screen));
        screen.click("open");
        screen.wait_until(|s| s.opened() == Some(posts[0]));
        assert_eq!(screen.notice(), None);

        // A post no relay has can be asked for again.
        screen.read(links);
        screen.follow(links, nowhere);
        screen.click("download");
        screen.wait_until(|s| s.notice().is_some_and(|n| n.1 == Some("try again")));
        let (text, _) = screen.notice().unwrap();
        assert_eq!(text, "None of your relays has this post.");
        assert_eq!(screen.opened(), Some(links));
    }

    /// The mouse is seldom held perfectly still. A link in a post opens all
    /// the same, and a drag from it still selects text.
    #[gpui_kit::test]
    fn a_click_on_a_link_may_move_a_little(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        let links = screen.linking(&[posts[2]]);
        for by in [0., 1., 3., 6.] {
            screen.read(links);
            screen.press_text(by);
            screen.wait_until(|s| s.opened() == Some(posts[0]));
        }
        screen.read(links);
        screen.press_text(60.);
        for _ in 0..20 {
            screen.wait_until(|_| true);
        }
        assert_eq!(screen.opened(), Some(links), "that was a selection");
        let selected = |s: &mut Screen| {
            s.cx.update_window(s.window, |_, window, cx| {
                TextSelection::selected_text(window, cx)
            })
            .unwrap()
        };
        assert!(!selected(&mut screen).is_empty());
    }

    #[gpui_kit::test]
    fn a_post_is_shown_as_json_to_copy(cx: &mut TestAppContext) {
        let mut screen = Screen::open(cx);
        let posts = screen.posts;
        let links = screen.linking(&[posts[2]]);
        screen.read(links);
        screen.follow(links, posts[2]);
        screen.wait_until(|s| s.opened() == Some(posts[0]));

        let shown = |s: &mut Screen| {
            s.cx.update_window(s.window, |_, window, cx| window.has_active_dialog(cx))
                .unwrap()
        };
        screen.update(|this, window, cx| this.show_raw(posts[2], window, cx));
        screen.wait_until(shown);
        screen.click(raw::COPY);
        let copied = screen.cx.read_from_clipboard().unwrap().text().unwrap();
        let event = Event::from_json(&copied).unwrap();
        event.verify().unwrap();
        assert_eq!(event.id, posts[2]);
        assert!(
            copied.contains("\n    [\"subject\", \"Macros\"]"),
            "{copied}"
        );

        // Back waits until the dialog is gone.
        screen.press("alt-left");
        assert_eq!(screen.opened(), Some(posts[0]));
        assert!(shown(&mut screen));
        screen.press("escape");
        assert!(!shown(&mut screen));
        assert_eq!(screen.opened(), Some(posts[0]));
    }
}
