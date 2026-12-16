//! Settings: your name, your relays, background sync, the people you
//! trust, and the people and threads you muted.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::{
    Mute, MutedEntry, ProfileUpdate, PublicKey, RelayUrl, TrustedEntry, config, default_relays,
    view,
};

use crate::backend::Backend;
use crate::ui;

pub enum SettingsEvent {
    Closed,
    /// The user's name changed.
    ProfileChanged,
    /// Something was unmuted.
    MutesChanged,
    /// Someone was trusted or untrusted.
    TrustChanged,
}

pub struct Settings {
    backend: Backend,
    name: Entity<InputState>,
    new_relay: Entity<InputState>,
    message: Option<Result<String, String>>,
    saving: bool,
    /// What the user muted; `None` until read.
    muted: Option<Vec<MutedEntry>>,
    /// Whom the user trusts; `None` until read.
    trusted: Option<Vec<TrustedEntry>>,
    /// A key or name to trust.
    new_trust: Entity<InputState>,
    /// What became of the last thing done in the Trusted section.
    trust_message: Option<TrustNote>,
    _subscriptions: Vec<Subscription>,
    _task: Option<Task<()>>,
    _muted_task: Option<Task<()>>,
    _trusted_task: Option<Task<()>>,
}

impl EventEmitter<SettingsEvent> for Settings {}

/// The line under the field for trusting someone.
#[derive(Clone)]
enum TrustNote {
    /// This person was just trusted, and these other trusted people go by
    /// the same name. They are named from the list as it is now, so the
    /// name appears once a sync brings their profile.
    Trusted(PublicKey, Vec<kremvax_client::Author>),
    /// Something else to say, such as that they were already trusted.
    Info(String),
    Error(String),
}

impl Settings {
    pub fn new(backend: Backend, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = name.to_string();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let new_relay = cx.new(|cx| InputState::new(window, cx).placeholder("wss://relay.example"));
        let new_trust = cx.new(|cx| InputState::new(window, cx).placeholder("npub1…"));
        let subscriptions = vec![
            cx.subscribe_in(&new_trust, window, |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.trust_pasted(window, cx);
                }
            }),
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
        let mut this = Self {
            backend,
            name,
            new_relay,
            message: None,
            saving: false,
            muted: None,
            trusted: None,
            new_trust,
            trust_message: None,
            _subscriptions: subscriptions,
            _task: None,
            _muted_task: None,
            _trusted_task: None,
        };
        this.load_muted(cx);
        this.load_trusted(cx);
        this
    }

    /// Read the lists again, as after a sync, which may have brought the
    /// names of people trusted by key.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load_trusted(cx);
        self.load_muted(cx);
    }

    fn load_trusted(&mut self, cx: &mut Context<Self>) {
        self._trusted_task = Some(self.backend.run(
            cx,
            |k| async move { k.trusted().await },
            |this, result, cx| {
                match result {
                    Ok(trusted) => this.trusted = Some(trusted),
                    Err(e) => {
                        this.trust_message = Some(TrustNote::Error(ui::sentence(&e.to_string())))
                    }
                }
                cx.notify();
            },
        ));
    }

    /// Trust whoever the key (or name) in the field names.
    fn trust_pasted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.new_trust.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        let task = self.backend.run_in(
            window,
            cx,
            move |k| async move {
                let pubkey = k.resolve_author(&text).await?;
                let changed = k.trust(pubkey).await?;
                let namesakes = k.namesakes(&pubkey).await?;
                Ok::<_, kremvax_client::Error>((k.author(&pubkey).await?, changed, namesakes))
            },
            |this, result, window, cx| {
                this.trust_message = Some(match result {
                    Ok((author, changed, namesakes)) => {
                        this.new_trust
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        if changed {
                            cx.emit(SettingsEvent::TrustChanged);
                            TrustNote::Trusted(author.pubkey, namesakes)
                        } else {
                            TrustNote::Info(format!("You already trust {}.", who(&author)))
                        }
                    }
                    Err(e) => TrustNote::Error(ui::sentence(&e.to_string())),
                });
                this.load_trusted(cx);
            },
        );
        task.detach();
    }

    fn untrust(&mut self, pubkey: PublicKey, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            move |k| async move { k.untrust(pubkey).await },
            |this, result, cx| {
                match result {
                    Ok(_) => {
                        this.trust_message = None;
                        cx.emit(SettingsEvent::TrustChanged);
                    }
                    Err(e) => {
                        this.trust_message = Some(TrustNote::Error(ui::sentence(&e.to_string())))
                    }
                }
                this.load_trusted(cx);
            },
        );
        task.detach();
    }

    fn load_muted(&mut self, cx: &mut Context<Self>) {
        self._muted_task = Some(self.backend.run(
            cx,
            |k| async move { k.muted().await },
            |this, result, cx| {
                match result {
                    Ok(muted) => this.muted = Some(muted),
                    Err(e) => this.message = Some(Err(ui::sentence(&e.to_string()))),
                }
                cx.notify();
            },
        ));
    }

    fn unmute(&mut self, mute: Mute, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            move |k| async move { k.unmute(mute).await },
            |this, result, cx| {
                match result {
                    Ok(_) => cx.emit(SettingsEvent::MutesChanged),
                    Err(e) => this.message = Some(Err(ui::sentence(&e.to_string()))),
                }
                this.load_muted(cx);
            },
        );
        task.detach();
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

impl Settings {
    fn render_trust_note(&self, cx: &App) -> Option<Div> {
        Some(match self.trust_message.as_ref()? {
            TrustNote::Trusted(pubkey, namesakes) => {
                let entry = self
                    .trusted
                    .iter()
                    .flatten()
                    .find(|e| e.author.pubkey == *pubkey)?;
                let mut text = format!("You trust {}.", who(&entry.author));
                if !entry.author.is_named() {
                    text.push_str(" Their name shows once a sync brings their profile.");
                }
                match ui::namesake_warning(&entry.author.name, namesakes) {
                    Some(warning) => {
                        let key = view::short_npub(pubkey);
                        ui::warning_text(
                            format!(
                                "{text} {warning} If {key} isn't the key they gave you, \
                                 untrust it above."
                            ),
                            cx,
                        )
                    }
                    None => ui::hint(text, cx),
                }
            }
            TrustNote::Info(text) => ui::hint(text.clone(), cx),
            TrustNote::Error(text) => ui::error_text(text.clone(), cx),
        })
    }
}

/// A person as a message names them: their name and short npub, or just
/// the short npub when no profile has named them.
fn who(author: &kremvax_client::Author) -> String {
    if author.is_named() {
        format!("{} ({})", author.name, view::short_npub(&author.pubkey))
    } else {
        author.name.clone()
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
        let muted_rows = self.muted.iter().flatten().enumerate().map(|(i, entry)| {
            let mute = entry.mute();
            let (what, detail) = match entry {
                MutedEntry::Author { author, .. } => {
                    (author.name.clone(), view::short_npub(&author.pubkey))
                }
                MutedEntry::Thread { group, subject, .. } => match (group, subject) {
                    (Some(g), Some(s)) => (format!("\"{s}\""), format!("thread in {g}")),
                    _ => ("A thread".to_string(), "not in the local store".to_string()),
                },
            };
            h_flex()
                .gap_2()
                .items_center()
                .child(div().flex_1().min_w_0().truncate().child(what))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(detail),
                )
                .child(
                    Button::new(("unmute", i))
                        .ghost()
                        .xsmall()
                        .label("Unmute")
                        .on_click(cx.listener(move |this, _, _, cx| this.unmute(mute, cx))),
                )
        });
        let nothing_muted = self.muted.as_ref().is_some_and(|m| m.is_empty());
        let trusted_rows = self.trusted.iter().flatten().enumerate().map(|(i, entry)| {
            let pubkey = entry.author.pubkey;
            // Without a profile the name is already the short npub.
            let detail = if entry.author.is_named() {
                view::short_npub(&pubkey)
            } else {
                "no profile yet".to_string()
            };
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(entry.author.name.clone()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(detail),
                )
                .child(
                    Button::new(("untrust", i))
                        .ghost()
                        .xsmall()
                        .label("Untrust")
                        .on_click(cx.listener(move |this, _, _, cx| this.untrust(pubkey, cx))),
                )
        });
        let nobody_trusted = self.trusted.as_ref().is_some_and(|t| t.is_empty());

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
            .child(ui::section("Trusted", cx))
            .child(ui::hint(
                "People you trust are marked trusted beside their name. The mark goes by \
                 their key, so someone who copies their name and profile doesn't get it; \
                 their posts say they aren't the person you trust. Your trust list is \
                 public: Kremvax sends it to your relays, so that trust can spread in a \
                 later version.",
                cx,
            ))
            .children(trusted_rows)
            .when(nobody_trusted, |this| {
                this.child(ui::hint(
                    "You don't trust anyone yet. Use the ⋯ menu on one of their posts, or \
                     paste the npub they gave you below.",
                    cx,
                ))
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.new_trust)))
                    .child(Button::new("trust").label("Trust").on_click(
                        cx.listener(|this, _, window, cx| this.trust_pasted(window, cx)),
                    )),
            )
            .children(self.render_trust_note(cx))
            .child(ui::section("Muted", cx))
            .child(ui::hint(
                "Muting hides people and threads on this computer only. Nothing is \
                 published, and nothing is deleted.",
                cx,
            ))
            .children(muted_rows)
            .when(nothing_muted, |this| {
                this.child(ui::hint(
                    "You haven't muted anyone. To mute someone, use the ⋯ menu on one \
                     of their posts.",
                    cx,
                ))
            })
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
