//! Settings: your name, your relays, and background sync.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::{ProfileUpdate, RelayUrl, config, default_relays, view};

use crate::backend::Backend;
use crate::ui;

pub enum SettingsEvent {
    Closed,
    /// The user's name changed.
    ProfileChanged,
}

pub struct Settings {
    backend: Backend,
    name: Entity<InputState>,
    new_relay: Entity<InputState>,
    message: Option<Result<String, String>>,
    saving: bool,
    _subscriptions: Vec<Subscription>,
    _task: Option<Task<()>>,
}

impl EventEmitter<SettingsEvent> for Settings {}

impl Settings {
    pub fn new(backend: Backend, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = name.to_string();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let new_relay = cx.new(|cx| InputState::new(window, cx).placeholder("wss://relay.example"));
        let subscriptions = vec![
            cx.subscribe_in(&new_relay, window, |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.add_relay(window, cx);
                }
            }),
            cx.subscribe_in(&name, window, |this, _, e: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.save_name(cx);
                }
            }),
        ];
        Self {
            backend,
            name,
            new_relay,
            message: None,
            saving: false,
            _subscriptions: subscriptions,
            _task: None,
        }
    }

    fn save_name(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().to_string();
        self.saving = true;
        cx.notify();
        self._task = Some(self.backend.run(
            cx,
            move |k| async move {
                k.set_profile(&ProfileUpdate {
                    name: Some(name),
                    ..ProfileUpdate::default()
                })
                .await
            },
            |this, result, cx| {
                this.saving = false;
                this.message = Some(match result {
                    Ok(_) => {
                        cx.emit(SettingsEvent::ProfileChanged);
                        Ok("Saved. Your name will be sent to your relays at the next sync.".into())
                    }
                    Err(e) => Err(ui::sentence(&e.to_string())),
                });
                cx.notify();
            },
        ));
    }

    fn add_relay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.new_relay.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        let result =
            config::parse_relay_url(&text).and_then(|url| self.backend.kremvax().add_relay(&url));
        self.message = match result {
            Ok(_) => {
                self.new_relay
                    .update(cx, |input, cx| input.set_value("", window, cx));
                None
            }
            Err(e) => Some(Err(ui::sentence(&e.to_string()))),
        };
        cx.notify();
    }

    fn remove_relay(&mut self, url: &RelayUrl, cx: &mut Context<Self>) {
        if let Err(e) = self.backend.kremvax().remove_relay(url) {
            self.message = Some(Err(ui::sentence(&e.to_string())));
        }
        cx.notify();
    }

    fn set_auto_sync(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Err(e) = self.backend.kremvax().set_auto_sync(on) {
            self.message = Some(Err(ui::sentence(&e.to_string())));
        }
        cx.notify();
    }
}

impl Render for Settings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.backend.kremvax().clone();
        let defaults = default_relays();
        let relays = k.relays();
        let relay_rows = relays.iter().enumerate().map(|(i, url)| {
            let remove = url.clone();
            h_flex()
                .gap_2()
                .items_center()
                .child(div().flex_1().child(url.to_string()))
                .when(defaults.contains(url), |row| {
                    row.child(ui::tag("public", cx.theme().warning))
                })
                .child(
                    Button::new(("remove-relay", i))
                        .ghost()
                        .xsmall()
                        .label("Remove")
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.remove_relay(&remove, cx)),
                        ),
                )
        });
        let paths = k.paths();
        let npub = k.npub();

        v_flex()
            .id("settings")
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .gap_2()
            .child(
                h_flex()
                    .child(
                        div()
                            .flex_1()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Settings"),
                    )
                    .child(
                        Button::new("close")
                            .label("Close")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Closed))),
                    ),
            )
            .child(ui::section("Your name", cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.name)))
                    .child(
                        Button::new("save-name")
                            .label("Save name")
                            .loading(self.saving)
                            .disabled(self.saving)
                            .on_click(cx.listener(|this, _, _, cx| this.save_name(cx))),
                    ),
            )
            .child(ui::section("Relays", cx))
            .child(ui::hint(
                "Your posts go to every relay here, and new posts are fetched from them. \
                 Anyone can read what you post to a public relay.",
                cx,
            ))
            .children(relay_rows)
            .when(relays.is_empty(), |this| {
                this.child(ui::error_text(
                    "No relays: Kremvax can't send or fetch posts until you add one.",
                    cx,
                ))
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.new_relay)))
                    .child(
                        Button::new("add-relay").label("Add relay").on_click(
                            cx.listener(|this, _, window, cx| this.add_relay(window, cx)),
                        ),
                    ),
            )
            .child(ui::section("Sync", cx))
            .child(
                Checkbox::new("auto-sync")
                    .checked(k.auto_sync())
                    .label("Sync on my own every 5 minutes, and right after I post")
                    .on_click(
                        cx.listener(|this, checked: &bool, _, cx| this.set_auto_sync(*checked, cx)),
                    ),
            )
            .children(self.message.clone().map(|m| match m {
                Ok(text) => ui::hint(text, cx),
                Err(text) => ui::error_text(text, cx),
            }))
            .child(ui::section("Your identity", cx))
            .child(ui::field(
                "Public key",
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .child(ui::selectable("npub", &npub)),
                    )
                    .child(Clipboard::new("copy-npub").label("Copy").value(npub)),
            ))
            .child(ui::field(
                "Secret key",
                div().text_sm().child(ui::selectable(
                    "secret-key-path",
                    &paths.secret_key_file().display().to_string(),
                )),
            ))
            .child(ui::field(
                "Config",
                div().text_sm().child(ui::selectable(
                    "config-path",
                    &paths.config_file.display().to_string(),
                )),
            ))
            .child(ui::hint(
                format!(
                    "Keep a backup of the secret key: whoever has it can post as you. \
                     Your public key, shortened, is how people without your name see you: {}.",
                    view::short_npub(&k.public_key())
                ),
                cx,
            ))
    }
}
