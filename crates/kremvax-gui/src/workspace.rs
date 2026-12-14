//! The main screen: groups, the selected group's threads, and the open
//! thread (or the compose and settings panes) in three columns, with the
//! sync status underneath.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::{
    Author, EventId, GroupName, GroupSummary, OutboxEntry, PostView, SyncReport, ThreadSummary,
    ThreadView, Timestamp, text, view,
};

use crate::backend::Backend;
use crate::compose::{Compose, ComposeEvent};
use crate::settings::{Settings, SettingsEvent};
use crate::ui;

/// How often background sync runs.
const AUTO_SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
/// Indentation per level of the thread tree.
const INDENT: f32 = 20.0;
/// Widest a post's text gets, for comfortable reading.
const MAX_BODY_WIDTH: f32 = 760.0;
/// Height of a row in the thread list.
const THREAD_ROW: f32 = 30.0;

pub struct Workspace {
    backend: Backend,
    me: Option<Author>,
    groups: Vec<GroupSummary>,
    group: Option<GroupName>,
    threads: Vec<ThreadSummary>,
    thread_scroll: UniformListScrollHandle,
    open: Option<OpenThread>,
    pane: Pane,
    subscribe: Entity<InputState>,
    sync: SyncState,
    notice: Option<Notice>,
    _subscriptions: Vec<Subscription>,
    tasks: Tasks,
}

/// A message under the top bar.
struct Notice {
    text: String,
    error: bool,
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

/// Work in flight whose result only matters if it is the latest: starting
/// another drops the older one's result. Other commands are detached.
#[derive(Default)]
struct Tasks {
    groups: Option<Task<()>>,
    threads: Option<Task<()>>,
    thread: Option<Task<()>>,
    sync: Option<Task<()>>,
    _timer: Option<Task<()>>,
}

#[derive(Default)]
struct SyncState {
    running: bool,
    /// Another sync was asked for while one ran, such as after posting.
    again: bool,
    last: Option<LastSync>,
    outbox: Vec<OutboxEntry>,
    details: bool,
}

enum LastSync {
    Done { at: Timestamp, report: SyncReport },
    Failed { at: Timestamp, error: String },
}

/// The thread being read.
struct OpenThread {
    view: ThreadView,
    rows: Rc<Vec<PostRow>>,
    list: ListState,
    seen: Rc<RefCell<Seen>>,
}

/// A post with what drawing it needs, worked out once.
struct PostRow {
    post: PostView,
    /// The body as Markdown for the text view, or `None` if deleted.
    markdown: Option<SharedString>,
    color: Hsla,
    date: SharedString,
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
        let subscriptions =
            vec![
                cx.subscribe_in(&subscribe, window, |this, _, e: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.subscribe(window, cx);
                    }
                }),
            ];
        let mut this = Self {
            backend,
            me: None,
            groups: Vec::new(),
            group: None,
            threads: Vec::new(),
            thread_scroll: UniformListScrollHandle::new(),
            open: None,
            pane: Pane::Thread,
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
                cx.background_executor().timer(AUTO_SYNC_EVERY).await;
                let alive = this.update(cx, |this, cx| {
                    if this.backend.kremvax().auto_sync() {
                        this.start_sync(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        if this.backend.kremvax().auto_sync() {
            this.start_sync(cx);
        }
        this
    }

    // --- Commands ----------------------------------------------------------

    fn report(&mut self, error: impl ToString, cx: &mut Context<Self>) {
        self.notice = Some(Notice {
            text: ui::sentence(&error.to_string()),
            error: true,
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

    fn refresh_groups(&mut self, cx: &mut Context<Self>) {
        self.tasks.groups = Some(self.backend.run(
            cx,
            |k| async move { k.groups().await },
            |this, result, cx| match result {
                Ok(groups) => {
                    this.groups = groups;
                    let selected = this
                        .group
                        .as_ref()
                        .is_some_and(|g| this.groups.iter().any(|s| &s.group == g));
                    if !selected {
                        let first = this.groups.first().map(|g| g.group.clone());
                        this.group = None;
                        this.threads.clear();
                        if let Some(g) = first {
                            this.select_group(g, cx);
                        }
                    }
                    cx.notify();
                }
                Err(e) => this.report(e, cx),
            },
        ));
    }

    fn select_group(&mut self, group: GroupName, cx: &mut Context<Self>) {
        if self.group.as_ref() != Some(&group) {
            self.group = Some(group);
            self.threads.clear();
            self.thread_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.refresh_threads(cx);
        cx.notify();
    }

    fn refresh_threads(&mut self, cx: &mut Context<Self>) {
        let Some(group) = self.group.clone() else {
            return;
        };
        self.tasks.threads = Some(self.backend.run(
            cx,
            move |k| async move { (k.threads(&group).await, group) },
            |this, (result, group), cx| {
                if this.group.as_ref() != Some(&group) {
                    return;
                }
                match result {
                    Ok(threads) => {
                        this.threads = threads;
                        cx.notify();
                    }
                    Err(e) => this.report(e, cx),
                }
            },
        ));
    }

    /// Show the thread `id` belongs to. When it is the thread already
    /// open, keep the reading position.
    fn open_thread(&mut self, id: EventId, cx: &mut Context<Self>) {
        self.tasks.thread = Some(self.backend.run(
            cx,
            move |k| async move {
                let view = k.thread(&id).await?;
                // Parsing bodies is done here, off the main thread.
                let bodies: Vec<Option<String>> = view
                    .posts
                    .iter()
                    .map(|p| p.body.as_deref().map(text::markdown))
                    .collect();
                Ok::<_, kremvax_client::Error>((view, bodies))
            },
            |this, result, cx| match result {
                Ok((view, bodies)) => this.show_thread(view, bodies, cx),
                Err(e) => this.report(e, cx),
            },
        ));
    }

    fn show_thread(
        &mut self,
        view: ThreadView,
        bodies: Vec<Option<String>>,
        cx: &mut Context<Self>,
    ) {
        let now = Timestamp::now();
        let rows: Vec<PostRow> = view
            .posts
            .iter()
            .cloned()
            .zip(bodies)
            .map(|(post, md)| PostRow {
                color: ui::person_color(&post.author.pubkey),
                date: view::list_time(post.created_at, now).into(),
                markdown: md.map(SharedString::from),
                post,
            })
            .collect();
        let list = ListState::new(rows.len(), ListAlignment::Top, px(100.));
        // Rows not yet laid out would count as zero height without this.
        list.reset_with_uniform_height(rows.len(), px(110.));
        let seen = match &self.open {
            Some(old) if old.view.id == view.id => {
                list.scroll_to(old.list.logical_scroll_top());
                old.seen.clone()
            }
            _ => Rc::default(),
        };
        self.open = Some(OpenThread {
            view,
            rows: Rc::new(rows),
            list,
            seen,
        });
        cx.notify();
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
                Ok(()) => {
                    this.refresh_groups(cx);
                    this.refresh_threads(cx);
                }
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
                    if this.backend.kremvax().auto_sync() {
                        this.start_sync(cx);
                    } else {
                        this.notice = Some(Notice {
                            text: "Subscribed. Sync to fetch the group's posts.".into(),
                            error: false,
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
                Ok(_) => this.refresh_groups(cx),
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    fn refresh_outbox(&mut self, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            |k| async move { k.outbox() },
            |this, result, cx| match result {
                Ok(outbox) => {
                    this.sync.outbox = outbox;
                    cx.notify();
                }
                Err(e) => this.report(e, cx),
            },
        );
        task.detach();
    }

    fn start_sync(&mut self, cx: &mut Context<Self>) {
        if self.sync.running {
            self.sync.again = true;
            return;
        }
        self.sync.running = true;
        cx.notify();
        self.tasks.sync = Some(self.backend.run(
            cx,
            |k| async move { (k.sync().await, k.outbox()) },
            |this, (result, outbox), cx| {
                let at = Timestamp::now();
                this.sync.running = false;
                this.sync.last = Some(match result {
                    Ok(report) => LastSync::Done { at, report },
                    Err(e) => LastSync::Failed {
                        at,
                        error: e.to_string(),
                    },
                });
                match outbox {
                    Ok(outbox) => this.sync.outbox = outbox,
                    Err(e) => this.report(e, cx),
                }
                this.refresh_me(cx);
                this.refresh_groups(cx);
                this.refresh_threads(cx);
                if let Some(open) = &this.open {
                    let id = open.view.id;
                    this.open_thread(id, cx);
                }
                if std::mem::take(&mut this.sync.again) {
                    this.start_sync(cx);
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
        let subscription = cx.subscribe_in(&compose, window, |this, _, event, _, cx| {
            match event {
                ComposeEvent::Posted(event) => {
                    this.pane = Pane::Thread;
                    this.open_thread(event.id, cx);
                    this.refresh_groups(cx);
                    this.refresh_threads(cx);
                    this.refresh_outbox(cx);
                    if this.backend.kremvax().auto_sync() {
                        this.start_sync(cx);
                    }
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
        let theme = cx.theme();
        let name = self.me.as_ref().map(|m| m.name.clone()).unwrap_or_default();
        let bar = h_flex()
            .flex_1()
            .pr_2()
            .gap_2()
            .items_center()
            .child(div().font_weight(FontWeight::BOLD).child("Kremvax"))
            .child(div().text_color(theme.muted_foreground).child(name))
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
                    .on_click(cx.listener(|this, _, _, cx| this.start_sync(cx))),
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
                .bg(if notice.error {
                    theme.danger.opacity(0.15)
                } else {
                    theme.info.opacity(0.15)
                })
                .child(div().flex_1().text_sm().child(notice.text.clone()))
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

    fn render_groups(&self, cx: &mut Context<Self>) -> AnyElement {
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
                .when(g.unread > 0, |row| {
                    row.child(
                        div()
                            .text_xs()
                            .px_1p5()
                            .rounded_full()
                            .bg(theme.primary)
                            .text_color(theme.primary_foreground)
                            .child(g.unread.to_string()),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| this.select_group(group.clone(), cx)))
        });
        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(ui::section("Groups", cx).px_3())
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
                                "You haven't subscribed to any groups yet. Type a group name \
                             below, such as comp.lang.lisp.",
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

    fn render_threads(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let Some(group) = self.group.clone() else {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(ui::hint("Subscribe to a group to see its threads.", cx))
                .into_any_element();
        };
        let summary = self.groups.iter().find(|g| g.group == group);
        let counts = summary
            .map(|s| format!("{}, {} new", ui::plural(s.threads, "thread"), s.unread))
            .unwrap_or_default();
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
                    .child(ui::hint(counts, cx)),
            )
            .child(
                Button::new("unsubscribe")
                    .xsmall()
                    .ghost()
                    .label("Unsubscribe")
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.unsubscribe(group.clone(), cx)),
                    ),
            );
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
            .child(div().w(px(44.)).text_right().child("Replies"))
            .child(div().w(px(80.)).text_right().child("Latest"));
        let body = if self.threads.is_empty() {
            div()
                .p_3()
                .child(ui::hint(
                    "No threads here yet. Sync to fetch posts, or start a thread.",
                    cx,
                ))
                .into_any_element()
        } else {
            uniform_list(
                "threads",
                self.threads.len(),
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
            .child(columns)
            .child(body)
            .into_any_element()
    }

    fn render_thread_row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let t = &self.threads[ix];
        let selected = self.open.as_ref().is_some_and(|o| o.view.id == t.id);
        let unread = t.unread > 0;
        let id = t.id;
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
            .child(
                div()
                    .w(px(120.))
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(t.author.name.clone()),
            )
            .child(div().w(px(44.)).text_right().child(t.replies.to_string()))
            .child(
                div()
                    .w(px(80.))
                    .text_right()
                    .text_color(theme.muted_foreground)
                    .child(view::list_time(t.last_post_at, Timestamp::now())),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.pane = Pane::Thread;
                this.open_thread(id, cx);
            }))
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
                .child(ui::hint("Choose a thread to read it.", cx))
                .into_any_element();
        };
        let unread = open.view.unread();
        let header = v_flex()
            .px_4()
            .py_3()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .child(ui::hint(ui::group_path(open.view.group.as_str()), cx))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child(open.view.subject.clone()),
            )
            .child(ui::hint(
                match unread {
                    0 => ui::plural(open.view.posts.len(), "post"),
                    n => format!("{}, {n} new", ui::plural(open.view.posts.len(), "post")),
                },
                cx,
            ));

        let rows = open.rows.clone();
        let seen = open.seen.clone();
        let workspace = cx.entity().downgrade();
        let posts = list(open.list.clone(), move |ix, window, cx| {
            let row = &rows[ix];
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
            render_post(row, &workspace, cx)
        });

        v_flex()
            .size_full()
            .child(header)
            .child(div().flex_1().min_h_0().child(posts.size_full()))
            .into_any_element()
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let sync = match (&self.sync.last, self.sync.running) {
            (_, true) => "Syncing…".to_string(),
            (None, false) => "Not synced yet.".to_string(),
            (Some(LastSync::Failed { at, error }), false) => {
                format!("Sync failed at {}: {error}", view::utc_datetime(*at))
            }
            (Some(LastSync::Done { at, report }), false) => {
                let at = view::utc_datetime(*at);
                let mut text = match report.new_events() {
                    0 => format!("Synced at {at}: nothing new."),
                    1 => format!("Synced at {at}: 1 new post or update."),
                    n => format!("Synced at {at}: {n} new posts or updates."),
                };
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
            n => format!("{} not sent yet.", ui::plural(n, "post")),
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
            Some(LastSync::Failed { error, .. }) => {
                panel = panel.child(ui::error_text(error.clone(), cx))
            }
            Some(LastSync::Done { report, .. }) => {
                for r in &report.relays {
                    let state = if r.connected {
                        format!(
                            "{} accepted, {} received, {} new",
                            ui::plural(r.accepted, "post"),
                            r.received,
                            r.new
                        )
                    } else {
                        "not reached".to_string()
                    };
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
                    for problem in &r.problems {
                        panel = panel.child(
                            div()
                                .pl(px(272.))
                                .text_color(theme.muted_foreground)
                                .child(problem.clone()),
                        );
                    }
                }
            }
        }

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
        panel.into_any_element()
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let top = self.render_top_bar(cx);
        let notice = self.render_notice(cx);
        let groups = self.render_groups(cx);
        let threads = self.render_threads(cx);
        let right = self.render_right(cx);
        let details = self.sync.details.then(|| self.render_sync_details(cx));
        let status = self.render_status_bar(cx);
        v_flex()
            .size_full()
            .child(top)
            .children(notice)
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("columns")
                        .child(resizable_panel().size(px(240.)).child(groups))
                        .child(resizable_panel().size(px(520.)).child(threads))
                        .child(resizable_panel().child(right)),
                ),
            )
            .children(details)
            .child(status)
    }
}

/// One post in the thread: guide lines for its depth, then who wrote it
/// and when, then its text.
fn render_post(row: &PostRow, workspace: &WeakEntity<Workspace>, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let post = &row.post;

    let mut meta = h_flex()
        .gap_2()
        .items_center()
        .flex_wrap()
        .child(ui::avatar(&post.author.name, row.color))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(row.color)
                .child(post.author.name.clone()),
        )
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
    let workspace = workspace.clone();
    let (id, author) = (post.id, post.author.name.clone());
    meta = meta.child(div().flex_1()).child(
        Button::new(SharedString::from(format!("reply-{}", post.id.to_hex())))
            .ghost()
            .xsmall()
            .label("Reply")
            .on_click(move |_, window, cx| {
                let author = author.clone();
                let _ = workspace.update(cx, |this, cx| this.reply(id, author, window, cx));
            }),
    );

    let body = match &row.markdown {
        Some(md) => TextView::markdown(
            SharedString::from(format!("body-{}", post.id.to_hex())),
            md.clone(),
        )
        .markdown_extensions(MarkdownExtensions::default().raw_html(false))
        .selectable(true)
        .into_any_element(),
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
        .child(meta)
        .child(body);

    let mut line = div().flex().flex_row().w_full().px_4();
    for _ in 0..post.depth {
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
    line.child(content).into_any_element()
}
