//! Settings: your name, your relays, background sync, the people you
//! trust (directly and through others) and how far that goes, the people
//! you don't trust, and the people and threads you muted.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::{
    Author, DistrustedEntry, Mute, MutedEntry, ProfileUpdate, PublicKey, ReadingMode, RelayUrl,
    TrustedEntry, config, is_known_public, view,
};

use crate::backend::Backend;
use crate::ui;

/// Most people trusted through others listed by name.
const MAX_OTHERS: usize = 50;

pub enum SettingsEvent {
    Closed,
    /// The user's name changed.
    ProfileChanged,
    /// A relay was taken out, and with it what was still to reach it.
    RelayRemoved,
    /// Something was unmuted.
    MutesChanged,
    /// Someone was trusted or untrusted, or the trust depth went up: the
    /// trust list may need sending, and new trust lists fetching.
    TrustChanged,
    /// Who is trusted changed without the trust list changing: the marks
    /// need drawing again.
    MarksChanged,
    /// The reading mode changed: what is hidden needs working out again.
    ReadingModeChanged,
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
    /// Whom the user trusts through others, nearest first; `None` until
    /// read.
    through_others: Option<Vec<Author>>,
    /// Whom the user chose not to trust; `None` until read.
    distrusted: Option<Vec<DistrustedEntry>>,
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
            through_others: None,
            distrusted: None,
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
            |k| async move {
                Ok::<_, kremvax_client::Error>((
                    k.trusted().await?,
                    k.trusted_through_others().await?,
                    k.distrusted().await?,
                ))
            },
            |this, result, cx| {
                match result {
                    Ok((trusted, others, distrusted)) => {
                        this.trusted = Some(trusted);
                        this.through_others = Some(others);
                        this.distrusted = Some(distrusted);
                    }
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
                            TrustNote::Info(format!("You already trust {}.", ui::who(&author)))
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

    /// Choose not to trust someone trusted through others (`on`), or undo
    /// that. Kept on this computer.
    fn set_distrust(&mut self, pubkey: PublicKey, on: bool, cx: &mut Context<Self>) {
        let task = self.backend.run(
            cx,
            move |k| async move {
                if on {
                    k.distrust(pubkey).await
                } else {
                    k.undistrust(pubkey).await
                }
            },
            |this, result, cx| {
                match result {
                    Ok(_) => {
                        this.trust_message = None;
                        cx.emit(SettingsEvent::MarksChanged);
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

    /// Change how far trust spreads. Going deeper needs more trust lists,
    /// so it syncs if syncing on its own; going shallower only redraws.
    fn set_trust_depth(&mut self, depth: u8, cx: &mut Context<Self>) {
        let k = self.backend.kremvax();
        let deeper = depth > k.trust_depth();
        match k.set_trust_depth(depth) {
            Ok(()) => cx.emit(if deeper {
                SettingsEvent::TrustChanged
            } else {
                SettingsEvent::MarksChanged
            }),
            Err(e) => self.trust_message = Some(TrustNote::Error(ui::sentence(&e.to_string()))),
        }
        self.load_trusted(cx);
        cx.notify();
    }

    fn set_reading_mode(&mut self, mode: ReadingMode, cx: &mut Context<Self>) {
        match self.backend.kremvax().set_reading_mode(mode) {
            Ok(()) => cx.emit(SettingsEvent::ReadingModeChanged),
            Err(e) => self.trust_message = Some(TrustNote::Error(ui::sentence(&e.to_string()))),
        }
        cx.notify();
    }

    fn remove_relay(&mut self, url: &RelayUrl, cx: &mut Context<Self>) {
        match self.backend.kremvax().remove_relay(url) {
            Ok(_) => cx.emit(SettingsEvent::RelayRemoved),
            Err(e) => self.message = Some(Err(ui::sentence(&e.to_string()))),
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
                let mut text = format!("You trust {}.", ui::who(&entry.author));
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

impl Render for Settings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.backend.kremvax().clone();
        let relays = k.relays();
        let relay_rows = relays.iter().enumerate().map(|(i, url)| {
            let remove = url.clone();
            h_flex()
                .gap_2()
                .items_center()
                .child(div().flex_1().child(url.to_string()))
                .when(is_known_public(url), |row| {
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
        let depth = k.trust_depth();
        let reading = k.reading_mode();
        let others = self.through_others.as_deref().unwrap_or_default();
        let other_rows = others
            .iter()
            .take(MAX_OTHERS)
            .enumerate()
            .map(|(i, author)| {
                let pubkey = author.pubkey;
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(author.name.clone()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("via {}", author.trust_path().unwrap_or_default())),
                    )
                    .child(
                        Button::new(("distrust", i))
                            .ghost()
                            .xsmall()
                            .label("Don't trust")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_distrust(pubkey, true, cx)
                            })),
                    )
            });
        let more_others = others.len().saturating_sub(MAX_OTHERS);
        let distrusted_rows = self
            .distrusted
            .iter()
            .flatten()
            .enumerate()
            .map(|(i, entry)| {
                let pubkey = entry.author.pubkey;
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
                        Button::new(("undistrust", i))
                            .ghost()
                            .xsmall()
                            .label("Remove")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_distrust(pubkey, false, cx)
                            })),
                    )
            });
        let nobody_distrusted = self.distrusted.as_ref().is_some_and(|d| d.is_empty());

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
                    .label("Sync on my own every 5 minutes, every hour in the background, and right after I post")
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
                 public: Kremvax sends it to your relays, so that trust can spread.",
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
            .child(ui::section("How far trust spreads", cx))
            .child(ui::hint(
                "Through the trust lists of the people you trust, Kremvax also marks the \
                 people they trust, as far as you choose. Their posts say whom the trust \
                 came through, such as trusted via bob.",
                cx,
            ))
            .child(
                RadioGroup::vertical("trust-depth")
                    .children([
                        "1: only the people you trust",
                        "2: and the people they trust",
                        "3: and the people those trust",
                    ])
                    .selected_index(Some(usize::from(depth) - 1))
                    .on_change(cx.listener(|this, ix: &usize, _, cx| {
                        this.set_trust_depth(*ix as u8 + 1, cx)
                    })),
            )
            .child(ui::section("People you don't know", cx))
            .child(ui::hint(
                "How the posts of people you don't know are shown. People you trust, as \
                 far as trust spreads, and the people they or you reply to in a thread, are \
                 always shown. The switch above the thread list changes this too.",
                cx,
            ))
            .child(
                RadioGroup::vertical("reading-mode")
                    .children(ReadingMode::ALL.map(|m| match m {
                        ReadingMode::Everyone => "Show everyone",
                        ReadingMode::Collapse => {
                            "Collapse them: each run of their posts is one line you can open"
                        }
                        ReadingMode::Trusted => {
                            "Hide them: only people you trust, and the people they reply to"
                        }
                    }))
                    .selected_index(ReadingMode::ALL.iter().position(|m| *m == reading))
                    .on_change(cx.listener(|this, ix: &usize, _, cx| {
                        this.set_reading_mode(ReadingMode::ALL[*ix], cx)
                    })),
            )
            .when(reading.hides(), |this| {
                this.child(ui::hint(
                    "Threads they start move behind a line at the end of the thread list, \
                     and what is hidden is counted.",
                    cx,
                ))
            })
            .when(depth > 1, |this| {
                this.child(ui::section("Trusted through others", cx))
                    .children(other_rows)
                    .when(more_others > 0, |this| {
                        this.child(ui::hint(format!("And {}.", ui::people(more_others)), cx))
                    })
                    .when(others.is_empty() && !nobody_trusted, |this| {
                        this.child(ui::hint(
                            "Nobody yet. The trust lists of the people you trust are \
                             fetched at each sync.",
                            cx,
                        ))
                    })
            })
            .child(ui::section("Not trusted", cx))
            .child(ui::hint(
                "People you chose not to trust aren't trusted through anyone, and their \
                 trust lists don't count for you. This stays on this computer: nothing \
                 is published.",
                cx,
            ))
            .children(distrusted_rows)
            .when(nobody_distrusted, |this| {
                this.child(ui::hint(
                    if depth > 1 {
                        "Nobody. To stop trusting someone trusted through others, use the ⋯ \
                         menu on one of their posts, or Don't trust above."
                    } else {
                        "Nobody. To mark someone as not trusted, use the ⋯ menu on one of \
                         their posts."
                    },
                    cx,
                ))
            })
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
