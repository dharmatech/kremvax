//! First run: create an identity, choose relays, set a name.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::{Kremvax, Paths, ProfileUpdate, RelayUrl, config, default_relays};

use crate::backend::{self, Backend};
use crate::ui;

/// Emitted once the identity has been created.
pub struct Created(pub Backend);

pub struct Welcome {
    paths: Paths,
    name: Entity<InputState>,
    new_relay: Entity<InputState>,
    relays: Vec<RelayUrl>,
    error: Option<String>,
    creating: bool,
    _subscriptions: Vec<Subscription>,
    _task: Option<Task<()>>,
}

impl EventEmitter<Created> for Welcome {}

impl Welcome {
    pub fn new(paths: Paths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("For example: alice"));
        let new_relay = cx.new(|cx| InputState::new(window, cx).placeholder("wss://relay.example"));
        let subscriptions = vec![cx.subscribe_in(
            &new_relay,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_relay(window, cx);
                }
            },
        )];
        name.update(cx, |input, cx| input.focus(window, cx));
        Self {
            paths,
            name,
            new_relay,
            relays: default_relays(),
            error: None,
            creating: false,
            _subscriptions: subscriptions,
            _task: None,
        }
    }

    fn add_relay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.new_relay.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        match config::parse_relay_url(&text) {
            Ok(url) => {
                if !self.relays.contains(&url) {
                    self.relays.push(url);
                }
                self.error = None;
                self.new_relay
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            Err(e) => self.error = Some(ui::sentence(&e.to_string())),
        }
        cx.notify();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        if self.creating {
            return;
        }
        if self.relays.is_empty() {
            self.error = Some(
                "Add at least one relay. Without one, Kremvax can't send or fetch posts.".into(),
            );
            cx.notify();
            return;
        }
        let paths = self.paths.clone();
        let relays = self.relays.clone();
        let name = self.name.read(cx).value().trim().to_string();
        self.creating = true;
        self.error = None;
        cx.notify();
        self._task = Some(backend::run(
            cx,
            async move {
                let k = Kremvax::init(paths, &relays).await?;
                if !name.is_empty() {
                    k.set_profile(&ProfileUpdate {
                        name: Some(name),
                        ..ProfileUpdate::default()
                    })
                    .await?;
                }
                Ok::<_, kremvax_client::Error>(Backend::from(k))
            },
            |this, result, cx| {
                this.creating = false;
                match result {
                    Ok(backend) => cx.emit(Created(backend)),
                    Err(e) => this.error = Some(ui::sentence(&e.to_string())),
                }
                cx.notify();
            },
        ));
    }
}

impl Render for Welcome {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let defaults = default_relays();
        let public = self.relays.iter().any(|r| defaults.contains(r));
        let relay_rows = self.relays.iter().enumerate().map(|(i, url)| {
            let url = url.clone();
            h_flex()
                .gap_2()
                .items_center()
                .child(div().flex_1().child(url.to_string()))
                .when(defaults.contains(&url), |row| {
                    row.child(ui::tag("public", cx.theme().warning))
                })
                .child(
                    Button::new(("remove-relay", i))
                        .ghost()
                        .xsmall()
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.relays.retain(|r| r != &url);
                            cx.notify();
                        })),
                )
        });

        let card = v_flex()
            .w(px(620.))
            .gap_2()
            .p_6()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Welcome to Kremvax"),
            )
            .child(div().child(
                "Kremvax is for threaded discussion in named groups, like Usenet. \
                 To take part you need an identity: a key that signs your posts. \
                 It is created on this computer and stays here.",
            ))
            .child(ui::hint(
                format!("Your key will be kept in {}", self.paths.data_dir.display()),
                cx,
            ))
            .child(ui::section("Your name", cx))
            .child(Input::new(&self.name))
            .child(ui::hint(
                "Shown next to your posts. You can change it later, or leave it empty.",
                cx,
            ))
            .child(ui::section("Relays", cx))
            .child(div().child(
                "Relays are the servers that carry posts between people. \
                 Kremvax sends your posts to every relay in this list, and fetches new posts from them.",
            ))
            .when(public, |card| {
                card.child(
                    div()
                        .p_2()
                        .rounded_md()
                        .bg(cx.theme().warning.opacity(0.15))
                        .child(
                            "The relays marked public are open to everyone: anyone can read \
                             what you post there, and a post cannot be fully taken back once \
                             it is sent. To keep things private, use a relay you run yourself.",
                        ),
                )
            })
            .children(relay_rows)
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.new_relay)))
                    .child(
                        Button::new("add-relay")
                            .label("Add relay")
                            .on_click(cx.listener(|this, _, window, cx| this.add_relay(window, cx))),
                    ),
            )
            .children(self.error.clone().map(|e| ui::error_text(e, cx)))
            .child(
                h_flex().pt_3().justify_end().child(
                    Button::new("create")
                        .primary()
                        .label("Create identity")
                        .loading(self.creating)
                        .disabled(self.creating)
                        .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
                ),
            );

        v_flex()
            .size_full()
            .child(TitleBar::new().child(div().font_weight(FontWeight::BOLD).child("Kremvax")))
            .child(
                div()
                    .id("welcome")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(v_flex().items_center().py_10().child(card)),
            )
    }
}
