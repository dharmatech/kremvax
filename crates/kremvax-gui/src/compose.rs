//! Writing a new thread or a reply.
//!
//! The library checks the draft: a missing or badly formed group, an empty
//! or too long subject, an empty body. Its message is shown under the form.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::{Draft, EventId, GroupName, Posted, ReplyDefaults};

use crate::backend::Backend;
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
    _subscriptions: Vec<Subscription>,
    _task: Option<Task<()>>,
}

impl EventEmitter<ComposeEvent> for Compose {}

impl Compose {
    /// A new thread, in `group` if given.
    pub fn thread(
        backend: Backend,
        group: Option<&GroupName>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = Self::new(backend, ComposeKind::Thread, window, cx);
        let focus = match group {
            Some(g) => {
                let g = g.to_string();
                this.group
                    .update(cx, |input, cx| input.set_value(g, window, cx));
                &this.subject
            }
            None => &this.group,
        };
        focus.update(cx, |input, cx| input.focus(window, cx));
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
        let subscriptions =
            vec![
                cx.subscribe_in(&body, window, |this, _, event: &InputEvent, _, cx| {
                    if let InputEvent::PressEnter {
                        secondary: true, ..
                    } = event
                    {
                        this.post(cx);
                    }
                }),
            ];
        Self {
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, subject_hint) = match &self.kind {
            ComposeKind::Thread => ("New thread".to_string(), None),
            ComposeKind::Reply { author, .. } => (
                format!("Reply to {author}"),
                Some("Change the subject only if the discussion has moved to a new topic."),
            ),
        };
        v_flex()
            .id("compose")
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .gap_2()
            .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
            .when(matches!(self.kind, ComposeKind::Thread), |this| {
                this.child(ui::field("Group", Input::new(&self.group)))
            })
            .child(ui::field("Subject", Input::new(&self.subject)))
            .children(subject_hint.map(|h| ui::hint(h, cx).pl(px(102.))))
            .child(Textarea::new(&self.body).h(px(380.)))
            .child(ui::hint(
                "Plain text. Leave a blank line between paragraphs. Start a line with > to quote. \
                 *emphasis*, **strong** and `code` work, and ``` on its own line starts and ends \
                 a block of code. @name mentions someone you trust; paste an npub to mention \
                 anyone else.",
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
