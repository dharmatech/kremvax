//! Writing a new thread or a reply.
//!
//! The library checks the draft: a missing or badly formed group, an empty
//! or too long subject, an empty body. Its message is shown under the form.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{
    Enter, Escape, IndentInline, InlineToken, InlineTokenContext, Input, InputContent, InputEvent,
    InputState, InputToken, MoveDown, MoveUp, Textarea, TextareaState,
};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Disableable, ThemeStyled as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::{
    Author, Draft, EventId, GroupName, LinkedPost, Posted, PublicKey, ReplyDefaults, compose, text,
    view,
};

use crate::backend::Backend;
use crate::completion::Completion;
use crate::ui;

/// What is being written.
#[derive(Clone)]
pub enum ComposeKind {
    Thread,
    Reply { parent: EventId, author: String },
}

pub enum ComposeEvent {
    /// The post was saved and queued to be sent.
    Posted(Box<Posted>),
    Cancelled,
}

pub struct Compose {
    backend: Backend,
    kind: ComposeKind,
    group: Entity<InputState>,
    subject: Entity<InputState>,
    body: Entity<TextareaState>,
    error: Option<String>,
    posting: bool,
    /// Whom the `@word` being typed could mean, listed under it.
    completion: Completion,
    matches_scroll: UniformListScrollHandle,
    /// Whom the links in the body name, for their chips, as they are
    /// looked up.
    named: HashMap<PublicKey, Author>,
    /// Keys looked up already, or being looked up.
    asked: HashSet<PublicKey>,
    /// The posts the links in the body lead to, for their chips; `None` for
    /// one that isn't stored here.
    linked: HashMap<EventId, Option<LinkedPost>>,
    /// Posts looked up already, or being looked up.
    asked_posts: HashSet<EventId>,
    _subscriptions: Vec<Subscription>,
    _task: Option<Task<()>>,
}

/// How many matches show at once; the rest scroll.
const MATCHES_SHOWN: usize = 6;
const MATCH_HEIGHT: Pixels = px(32.);
const MATCHES_WIDTH: Pixels = px(440.);
/// Between the `@word` and its list.
const MATCHES_GAP: Pixels = px(4.);

impl EventEmitter<ComposeEvent> for Compose {}

impl Compose {
    /// A new thread, in `group` if given. When a new thread can't go there,
    /// the form says so at once, not when the post is written.
    pub fn thread(
        backend: Backend,
        group: Option<&GroupName>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(backend, ComposeKind::Thread, window, cx);
        let refused = group.and_then(|g| compose::check_group(g).err());
        if let Some(g) = group {
            let g = g.to_string();
            this.group
                .update(cx, |input, cx| input.set_value(g, window, cx));
        }
        let focus = match (group, &refused) {
            (Some(_), None) => &this.subject,
            _ => &this.group,
        };
        focus.update(cx, |input, cx| input.focus(window, cx));
        this.error = refused.map(|e| ui::sentence(&e.to_string()));
        this
    }

    /// A reply to `parent`, starting with the library's defaults: the
    /// parent's subject, and the parent quoted.
    pub fn reply(
        backend: Backend,
        parent: EventId,
        author: String,
        start: ReplyDefaults,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = Self::new(backend, ComposeKind::Reply { parent, author }, window, cx);
        this.subject
            .update(cx, |input, cx| input.set_value(start.subject, window, cx));
        let end = start.body.len();
        this.body.update(cx, |input, cx| {
            input.set_value(start.body, window, cx);
            input.focus(window, cx);
            // Write under the quote.
            input.set_selected_range(end..end, cx);
        });
        this
    }

    fn new(
        backend: Backend,
        kind: ComposeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let group =
            cx.new(|cx| InputState::new(window, cx).placeholder("For example: comp.lang.lisp"));
        let subject = cx.new(|cx| InputState::new(window, cx).placeholder("What it is about"));
        let body = cx.new(|cx| TextareaState::new(window, cx));
        let subscriptions = vec![
            cx.subscribe_in(
                &body,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter {
                        secondary: true, ..
                    } => this.post(cx),
                    InputEvent::Blur => this.close_matches(cx),
                    _ => {}
                },
            ),
            cx.observe_in(&body, window, Self::body_changed),
        ];
        backend
            .run_in(
                window,
                cx,
                |k| async move { k.mentionable().await },
                |this: &mut Self, result, window, cx| match result {
                    Ok(people) => {
                        this.completion.set_people(people);
                        this.body_changed(this.body.clone(), window, cx);
                    }
                    Err(e) => eprintln!("kremvax-gui: {e}"),
                },
            )
            .detach();
        Self {
            completion: Completion::default(),
            matches_scroll: UniformListScrollHandle::new(),
            named: HashMap::new(),
            asked: HashSet::new(),
            linked: HashMap::new(),
            asked_posts: HashSet::new(),
            backend,
            kind,
            group,
            subject,
            body,
            error: None,
            posting: false,
            _subscriptions: subscriptions,
            _task: None,
        }
    }

    /// After an edit, or a move of the caret: show the mentions and the
    /// links to posts in the body as chips, and list whom the `@word` being typed could mean.
    fn body_changed(
        &mut self,
        body: Entity<TextareaState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (value, selection) = {
            let body = body.read(cx);
            (body.value(), body.selected_range())
        };
        self.draw_chips(&value, &selection, window, cx);

        let was_listed = self.completion.selected().is_some();
        let edited = self.completion.text_changed(&value, &selection);
        let selected = self.completion.selected();
        if edited && let Some(selected) = selected {
            self.matches_scroll
                .scroll_to_item(selected, ScrollStrategy::Nearest);
            // The edit may have moved the word, which shows once the text
            // is laid out again.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        if was_listed || selected.is_some() {
            cx.notify();
        }
    }

    /// Draw each mention and each link to a post in the body as a chip, once
    /// it is known whom it names or where it leads. `value` is the body and
    /// `selection` what is selected in it.
    fn draw_chips(
        &mut self,
        value: &SharedString,
        selection: &Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut chips: Vec<(Range<usize>, InlineToken)> = Vec::new();
        for (range, pubkey) in text::mentions(value) {
            match self.named.get(&pubkey) {
                Some(author) => chips.push((range.clone(), chip(author, &value[range]))),
                None => self.look_up(pubkey, window, cx),
            }
        }
        for (range, id) in text::post_links(value) {
            match self.linked.get(&id) {
                Some(post) => {
                    chips.push((range.clone(), post_chip(&id, post.as_ref(), &value[range])))
                }
                None => self.look_up_post(id, window, cx),
            }
        }
        let mut content = InputContent::new(value.clone());
        for (range, chip) in chips {
            // A chip can't be drawn around the caret.
            let cut = |at: usize| range.start < at && at < range.end;
            if cut(selection.start) || cut(selection.end) {
                continue;
            }
            // Refused for a link that ends inside a character, such as one
            // with a combining accent typed after it: leave it as text.
            if let Ok(with) = content.clone().with_token(range.clone(), chip) {
                content = with;
            }
        }
        // Refused while an input method is composing; the text changes again
        // when it is done.
        let _ = self
            .body
            .update(cx, |body, cx| body.set_tokens(content, cx));
    }

    /// Find out whom a mention in the body names, for its chip.
    fn look_up(&mut self, pubkey: PublicKey, window: &mut Window, cx: &mut Context<Self>) {
        if !self.asked.insert(pubkey) {
            return;
        }
        self.backend
            .run_in(
                window,
                cx,
                move |k| async move { k.author(&pubkey).await },
                move |this: &mut Self, result, window, cx| match result {
                    Ok(author) => {
                        this.named.insert(pubkey, author);
                        this.body_changed(this.body.clone(), window, cx);
                    }
                    Err(e) => eprintln!("kremvax-gui: {e}"),
                },
            )
            .detach();
    }

    /// Find out what a link in the body leads to, for its chip.
    fn look_up_post(&mut self, id: EventId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.asked_posts.insert(id) {
            return;
        }
        self.backend
            .run_in(
                window,
                cx,
                move |k| async move { k.linked_post(&id).await },
                move |this: &mut Self, result, window, cx| match result {
                    Ok(post) => {
                        this.linked.insert(id, post);
                        this.body_changed(this.body.clone(), window, cx);
                    }
                    Err(e) => eprintln!("kremvax-gui: {e}"),
                },
            )
            .detach();
    }

    /// Put the `n`th match in the body, in place of the `@word`. Returns
    /// whether there was a list.
    fn pick(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((word, author)) = self.completion.pick(n) else {
            return false;
        };
        let chip = chip(&author, &text::mention_url(&author.pubkey));
        self.named.insert(author.pubkey, author);
        self.body.update(cx, |body, cx| {
            let after = body.value()[word.end..].chars().next();
            // One step to undo.
            body.begin_undo_group();
            // Refused while an input method is composing.
            if body
                .replace_range_with_token(word, chip, window, cx)
                .is_ok()
            {
                match after {
                    Some(' ') => {
                        let past = body.selected_range().end + 1;
                        body.set_selected_range(past..past, cx);
                    }
                    // A letter typed against the link would break it.
                    None | Some('\n') => body.insert(" ", window, cx),
                    Some(c) if c.is_alphanumeric() => body.insert(" ", window, cx),
                    Some(_) => {}
                }
            }
            body.end_undo_group();
        });
        cx.notify();
        true
    }

    /// Pick the selected match. Returns whether there was a list.
    fn pick_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.completion.selected() {
            Some(selected) => self.pick(selected, window, cx),
            None => false,
        }
    }

    /// Select the match `by` rows down. Returns whether there was a list.
    fn move_selection(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let Some(selected) = self.completion.step(by) else {
            return false;
        };
        self.matches_scroll
            .scroll_to_item(selected, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    fn close_matches(&mut self, cx: &mut Context<Self>) {
        if self.completion.close() {
            cx.notify();
        }
    }

    /// The list of matches, under the `@word`, or over it when there is no
    /// room under it.
    fn render_matches(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.completion.word()?.start;
        // `None` until the text is laid out, and when the word is scrolled
        // out of sight.
        let word = self.body.read(cx).range_to_bounds(&(at..at))?;
        let count = self.completion.len();
        let padding = px(4.);
        let height = MATCH_HEIGHT * count.min(MATCHES_SHOWN) as f32 + padding * 2.;
        let under = word.bottom() + MATCHES_GAP;
        let over = word.top() - MATCHES_GAP - height;
        let fits = under + height <= window.viewport_size().height - px(8.);
        let top = if fits || over < px(0.) { under } else { over };

        let rows = uniform_list(
            "matches",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| {
                range
                    .filter_map(|n| this.render_match(n, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.matches_scroll)
        .size_full();
        let list =
            div()
                .id("mention-matches")
                .occlude()
                .w(MATCHES_WIDTH)
                .h(height)
                .p(padding)
                .popover_style(cx)
                .child(div().relative().size_full().child(rows).when(
                    count > MATCHES_SHOWN,
                    |list| {
                        list.child(
                            Scrollbar::vertical(&self.matches_scroll).mode(ScrollbarMode::Always),
                        )
                    },
                ))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_matches(cx)));
        Some(
            deferred(
                anchored()
                    .position(point(word.left(), top))
                    .snap_to_window_with_margin(px(8.))
                    .child(list),
            )
            .into_any_element(),
        )
    }

    /// One match: their name, how trust reaches them, and the short npub,
    /// which tells two people with one name apart.
    fn render_match(&self, n: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let author = self.completion.person(n)?;
        let selected = self.completion.selected() == Some(n);
        Some(
            h_flex()
                .id(("match", n))
                .w_full()
                .h(MATCH_HEIGHT)
                .pl_2()
                // Clear of the scrollbar.
                .pr_4()
                .gap_2()
                .items_center()
                // Set here: a list's rows don't take their parent's.
                .text_sm()
                .rounded(cx.theme().radius)
                .when(selected, |row| row.bg(cx.theme().list_active))
                .child(ui::avatar(&author.name, ui::person_color(&author.pubkey)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(format!("{} ✓", author.name)),
                )
                .child(
                    div().flex_1().min_w_0().children(
                        author
                            .trust_path()
                            .map(|path| ui::hint(format!("via {path}"), cx).truncate()),
                    ),
                )
                .child(ui::hint(view::short_npub(&author.pubkey), cx).flex_none())
                // One row is marked, whether the mouse or the keys chose it.
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.completion.select(n) {
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        // Keep the focus in the text.
                        window.prevent_default();
                        cx.stop_propagation();
                        this.pick(n, window, cx);
                    }),
                )
                .into_any_element(),
        )
    }

    fn post(&mut self, cx: &mut Context<Self>) {
        if self.posting {
            return;
        }
        let draft = Draft {
            group: match self.kind {
                ComposeKind::Thread => Some(self.group.read(cx).value().to_string()),
                ComposeKind::Reply { .. } => None,
            },
            subject: Some(self.subject.read(cx).value().to_string()),
            body: self.body.read(cx).value().to_string(),
        };
        let parent = match &self.kind {
            ComposeKind::Thread => None,
            ComposeKind::Reply { parent, .. } => Some(*parent),
        };
        self.posting = true;
        self.error = None;
        self.completion.close();
        cx.notify();
        self._task = Some(self.backend.run(
            cx,
            move |k| async move { k.post_draft(&draft, parent.as_ref()).await },
            |this, result, cx| {
                this.posting = false;
                match result {
                    Ok(posted) => cx.emit(ComposeEvent::Posted(Box::new(posted))),
                    Err(e) => this.error = Some(ui::sentence(&e.to_string())),
                }
                cx.notify();
            },
        ));
    }
}

impl Render for Compose {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, subject_hint) = match &self.kind {
            ComposeKind::Thread => ("New thread".to_string(), None),
            ComposeKind::Reply { author, .. } => (
                format!("Reply to {author}"),
                Some("Change the subject only if the discussion has moved to a new topic."),
            ),
        };
        let compose = cx.weak_entity();
        v_flex()
            .id("compose")
            .size_full()
            .overflow_y_scroll()
            // While matches are listed, these keys are the list's, before
            // the text area sees them. Ctrl+Enter still posts.
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.move_selection(1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.move_selection(-1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, enter: &Enter, window, cx| {
                if !enter.secondary && this.pick_selected(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                if this.pick_selected(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.completion.dismiss() {
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .p_4()
            .gap_2()
            .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
            .when(matches!(self.kind, ComposeKind::Thread), |this| {
                this.child(ui::field("Group", Input::new(&self.group)))
            })
            .child(ui::field("Subject", Input::new(&self.subject)))
            .children(subject_hint.map(|h| ui::hint(h, cx).pl(px(102.))))
            .child(
                Textarea::new(&self.body)
                    .h(px(380.))
                    .token(move |token, _, _| chip_with_tip(token, &compose)),
            )
            .children(self.render_matches(window, cx))
            .child(ui::hint(
                "Plain text. Leave a blank line between paragraphs. Start a line with > to quote, \
                 or with - or 1. for a list. *emphasis*, **strong** and `code` work, and ``` on \
                 its own line starts and ends a block of code. @name mentions someone you trust; \
                 paste an npub to mention anyone else. To link to a post, choose Copy link in its \
                 ⋯ menu and paste it here.",
                cx,
            ))
            .children(self.error.clone().map(|e| ui::error_text(e, cx)))
            .child(
                h_flex()
                    .pt_2()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("post")
                            .primary()
                            .label("Post")
                            .loading(self.posting)
                            .disabled(self.posting)
                            .on_click(cx.listener(|this, _, _, cx| this.post(cx))),
                    )
                    .child(
                        Button::new("cancel")
                            .label("Cancel")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ComposeEvent::Cancelled))),
                    )
                    .child(ui::hint("Ctrl+Enter posts too.", cx)),
            )
            .child(ui::hint(
                "Your post shows here at once, and is sent to your relays at the next sync.",
                cx,
            ))
    }
}

/// A mention of `author` in the text, over `link`, the `nostr:` link it
/// stands for.
fn chip(author: &Author, link: &str) -> InlineToken {
    InlineToken::new(author.npub(), link.to_string()).with_label(ui::mention_label(author))
}

/// A link to a post in the text, over `link`, the `nostr:` link it stands
/// for. `None` stands for a post that isn't stored here.
fn post_chip(id: &EventId, post: Option<&LinkedPost>, link: &str) -> InlineToken {
    let label = post.map_or_else(|| ui::NOT_HERE.to_string(), ui::post_label);
    InlineToken::new(id.to_hex(), link.to_string()).with_label(label)
}

/// A chip as it is drawn: with the tooltip a mention or a link to a post
/// has in a post.
fn chip_with_tip(
    token: &InlineTokenContext,
    compose: &WeakEntity<Compose>,
) -> impl IntoElement + use<> {
    let compose = compose.clone();
    let link = token.token().text().clone();
    div()
        .id("mention")
        .max_w_full()
        .child(InputToken::new(token))
        .tooltip(move |window, cx| {
            if let Some(id) = text::linked_post(&link) {
                let compose = compose.upgrade();
                let post = compose.and_then(|c| c.read(cx).linked.get(&id).cloned().flatten());
                let tip = match post {
                    Some(post) => ui::post_tip(Some(&post)),
                    None => "Anyone who has the post can open this link.".to_string(),
                };
                return ui::wide_tooltip(tip, window, cx);
            }
            let tip = text::mentioned(&link)
                .and_then(|pubkey| {
                    let compose = compose.upgrade()?;
                    compose.read(cx).named.get(&pubkey).map(ui::mention_tip)
                })
                .unwrap_or_else(|| link.to_string());
            Tooltip::new(tip).build(window, cx)
        })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui_kit::component::Root;
    use gpui_kit::component::input::TextareaState;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
    use kremvax_client::nostr_sdk::prelude::{MockRelay, PublicKey, ToBech32 as _};
    use kremvax_client::{EventId, GroupName, Kremvax, Paths, ProfileUpdate, ReplyDefaults, text};
    use tempfile::TempDir;

    use super::Compose;
    use crate::backend::{Backend, runtime};

    /// A reply being written by someone who trusts Alan Kay and two people
    /// called nooga, and who knows of Bill Joy but doesn't trust them.
    struct Form<'a> {
        cx: &'a mut TestAppContext,
        window: AnyWindowHandle,
        form: Entity<Compose>,
        noogas: [PublicKey; 2],
        joy: PublicKey,
        _dir: TempDir,
    }

    impl<'a> Form<'a> {
        /// The form, with a body that `quote` makes from Bill Joy's link.
        fn open(cx: &'a mut TestAppContext, quote: impl FnOnce(&str) -> String) -> Self {
            // Commands run on tokio's threads, which GPUI's test clock
            // doesn't know of.
            cx.executor().allow_parking();
            let dir = tempfile::tempdir().unwrap();
            let (you, noogas, joy) = runtime().block_on(async {
                let relay = MockRelay::run().await.unwrap();
                let relays = [relay.url().await];
                let person = async |home: &str, name: &str| {
                    let paths = Paths::in_dir(dir.path().join(home));
                    let k = Kremvax::init(paths, &relays).await.unwrap();
                    let profile = ProfileUpdate {
                        name: Some(name.to_string()),
                        ..ProfileUpdate::default()
                    };
                    k.set_profile(&profile).await.unwrap();
                    k.sync().await.unwrap();
                    k
                };
                let you = person("you", "you").await;
                let kay = person("kay", "Alan Kay").await.public_key();
                let noogas = [
                    person("nooga", "nooga").await.public_key(),
                    person("nooga2", "nooga").await.public_key(),
                ];
                let joy = person("joy", "Bill Joy").await.public_key();
                for pubkey in [kay, noogas[0], noogas[1], joy] {
                    you.trust(pubkey).await.unwrap();
                }
                you.sync().await.unwrap();
                you.untrust(joy).await.unwrap();
                (you, noogas, joy)
            });
            let start = ReplyDefaults {
                subject: "Terminals".into(),
                body: quote(&link(&joy)),
            };
            let backend = Backend::from(you);
            cx.update(gpui_kit::init);
            let mut form = None;
            let window = cx.add_window(|window, cx| {
                let parent = EventId::from_byte_array([0; 32]);
                let view = cx.new(|cx| {
                    Compose::reply(backend, parent, "Alan Kay".into(), start, window, cx)
                });
                form = Some(view.clone());
                Root::new(view, window, cx)
            });
            let (window, form) = (window.into(), form.unwrap());
            let mut this = Self {
                cx,
                window,
                form,
                noogas,
                joy,
                _dir: dir,
            };
            this.wait_until(|form| form.completion.knows_people());
            this
        }

        /// Draw frames until `done`, while commands finish.
        fn wait_until(&mut self, done: impl Fn(&Compose) -> bool) {
            let start = Instant::now();
            loop {
                self.cx.run_until_parked();
                self.draw();
                if self.form.read_with(self.cx, |form, _| done(form)) {
                    return;
                }
                assert!(start.elapsed() < Duration::from_secs(20), "timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn draw(&mut self) {
            self.cx
                .update_window(self.window, |_, window, cx| window.render_frame(cx))
                .unwrap();
        }

        fn typed(&mut self, text: &str) {
            self.cx
                .update_window(self.window, |_, window, cx| window.input(text, cx))
                .unwrap();
            self.cx.run_until_parked();
        }

        fn press(&mut self, key: &str) {
            self.cx
                .update_window(self.window, |_, window, cx| window.press(key, cx))
                .unwrap();
            self.cx.run_until_parked();
        }

        fn body<R>(&mut self, read: impl FnOnce(&TextareaState) -> R) -> R {
            self.form
                .read_with(self.cx, |form, cx| read(form.body.read(cx)))
        }

        fn text(&mut self) -> String {
            self.body(|body| body.value().to_string())
        }

        /// What the chips in the body say, in order.
        fn chips(&mut self) -> Vec<String> {
            self.body(|body| {
                body.tokens()
                    .iter()
                    .map(|span| span.token().label().to_string())
                    .collect()
            })
        }

        /// How many people are listed.
        fn listed(&mut self) -> usize {
            self.form
                .read_with(self.cx, |form, _| form.completion.len())
        }
    }

    fn link(pubkey: &PublicKey) -> String {
        format!("nostr:{}", pubkey.to_bech32().unwrap())
    }

    /// Someone reading `asknostr`, a hashtag of other clients, presses New
    /// thread: the form says why not at once, over a group to change.
    #[gpui_kit::test]
    fn a_new_thread_from_a_top_level_name_says_it_needs_a_group(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let dir = tempfile::tempdir().unwrap();
        let you = runtime()
            .block_on(Kremvax::init(Paths::in_dir(dir.path()), &[]))
            .unwrap();
        let backend = Backend::from(you);
        cx.update(gpui_kit::init);
        for (name, refused) in [("asknostr", true), ("nostr.relays", false)] {
            let group = GroupName::parse(name).unwrap();
            let backend = backend.clone();
            let mut form = None;
            cx.add_window(|window, cx| {
                let view = cx.new(|cx| Compose::thread(backend, Some(&group), window, cx));
                form = Some(view.clone());
                Root::new(view, window, cx)
            });
            form.unwrap().read_with(cx, |form, cx| {
                assert_eq!(form.group.read(cx).value(), name);
                assert_eq!(form.error.is_some(), refused, "{:?}", form.error);
                assert!(form.error.iter().all(|e| e.contains("such as comp.")));
            });
        }
    }

    #[gpui_kit::test]
    fn picking_a_name_puts_a_chip_over_that_persons_link(cx: &mut TestAppContext) {
        let mut form = Form::open(cx, |_| String::new());
        form.typed("Hi @");
        assert_eq!(form.listed(), 0, "not before a letter");
        form.typed("noo");
        assert_eq!(form.listed(), 2);
        let second = form
            .form
            .read_with(form.cx, |f, _| f.completion.person(1).unwrap().pubkey);
        assert!(form.noogas.contains(&second));
        form.press("down");
        form.press("enter");
        assert_eq!(form.text(), format!("Hi {} ", link(&second)));
        assert_eq!(form.chips(), ["@nooga ✓"]);
        assert_eq!(form.listed(), 0);

        // The pick is one step to undo, space and all, and one to redo.
        form.press("secondary-z");
        assert_eq!(form.text(), "Hi @noo");
        assert!(form.chips().is_empty());
        form.press("escape");
        assert_eq!(form.listed(), 0);

        // With no list, Enter is a new line again.
        form.press("enter");
        assert_eq!(form.text(), "Hi @noo\n");
        form.typed("@kay");
        form.press("tab");
        assert_eq!(form.chips(), ["@Alan Kay ✓"]);
        // The chip goes as one piece: first the space, then the chip.
        form.press("backspace");
        form.press("backspace");
        assert_eq!(form.text(), "Hi @noo\n");
    }

    #[gpui_kit::test]
    fn every_link_in_the_body_is_a_chip_and_a_broken_one_is_text(cx: &mut TestAppContext) {
        let mut form = Form::open(cx, |joy| format!("> Ask {joy}.\n\n"));
        form.wait_until(|form| !form.named.is_empty());
        // Someone you don't trust, so without the ✓.
        assert_eq!(form.chips(), ["@Bill Joy"]);

        let joy = link(&form.joy);
        form.typed(&joy);
        assert_eq!(form.chips(), ["@Bill Joy", "@Bill Joy"]);
        // A letter against a link breaks it.
        form.typed("x");
        assert_eq!(form.chips(), ["@Bill Joy"]);
        assert_eq!(form.text(), format!("> Ask {joy}.\n\n{joy}x"));
        form.press("backspace");
        assert_eq!(form.chips(), ["@Bill Joy", "@Bill Joy"]);
    }

    #[gpui_kit::test]
    fn a_link_to_a_post_is_a_chip(cx: &mut TestAppContext) {
        let mut form = Form::open(cx, |_| String::new());
        let k = form.form.read_with(form.cx, |form, _| form.backend.clone());
        let k = k.kremvax();
        let group = GroupName::parse("comp.lang.lisp").unwrap();
        let post = runtime()
            .block_on(k.post_thread(&group, "Macros", "One"))
            .unwrap()
            .id;
        let here = text::post_url(&post, &k.public_key());
        let nowhere = text::post_url(&EventId::from_byte_array([9; 32]), &form.joy);
        let joy = link(&form.joy);
        form.typed(&format!("See {here}, {nowhere} and {joy}."));
        form.wait_until(|form| form.linked.len() == 2 && !form.named.is_empty());
        let chips = form.chips();
        assert_eq!(chips.len(), 3, "{chips:?}");
        assert!(chips[0].starts_with("↗ Macros · "), "{chips:?}");
        assert_eq!(chips[1], "⇣ a post you don't have yet");
        assert_eq!(chips[2], "@Bill Joy");
        assert_eq!(form.text(), format!("See {here}, {nowhere} and {joy}."));
    }

    #[gpui_kit::test]
    fn ctrl_enter_posts_with_the_list_open_and_picks_nobody(cx: &mut TestAppContext) {
        let mut form = Form::open(cx, |_| String::new());
        form.typed("Hi @kay");
        assert_eq!(form.listed(), 1);
        form.press("secondary-enter");
        assert_eq!(form.text(), "Hi @kay");
        assert_eq!(form.listed(), 0);
        // It tried to post: the post it answers doesn't exist here.
        form.wait_until(|form| form.error.is_some());
    }
}
