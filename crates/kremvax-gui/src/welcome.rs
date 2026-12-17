//! First run: create an identity or use a key from another Nostr client,
//! choose relays, set a name.

use std::future::Future;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::nostr_sdk::prelude::ToBech32;
use kremvax_client::{
    Kremvax, Paths, ProfileUpdate, PublicKey, RelayUrl, config, default_relays, identity,
    lookup_profile,
};

use crate::backend::{self, Backend};
use crate::ui;

/// How long looking up a key's profile waits for the relays.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);

/// Emitted once the identity has been created.
pub struct Created(pub Backend);

/// Whether the user makes a new key or brings one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Create,
    Import,
}

/// What the key pasted or loaded so far is.
enum KeyCheck {
    Empty,
    /// Not a secret key: why, as a sentence. Never the text itself.
    Invalid(String),
    Valid {
        pubkey: PublicKey,
        npub: String,
        lookup: Lookup,
    },
}

/// What the relays say about a key's profile.
enum Lookup {
    Looking,
    /// A profile, with its display name or name if it has one.
    Found(Option<String>),
    NotFound,
    /// No relay could be asked: why, as a sentence.
    Failed(String),
}

pub struct Welcome {
    paths: Paths,
    mode: Mode,
    name: Entity<InputState>,
    key: Entity<InputState>,
    key_check: KeyCheck,
    /// Counts lookups, so an answer to an older one is dropped.
    lookups: u64,
    new_relay: Entity<InputState>,
    relays: Vec<RelayUrl>,
    error: Option<String>,
    creating: bool,
    _subscriptions: Vec<Subscription>,
    _task: Option<Task<()>>,
    _lookup: Option<Task<()>>,
    _choose: Option<Task<()>>,
}

impl EventEmitter<Created> for Welcome {}

impl Welcome {
    pub fn new(paths: Paths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("For example: alice"));
        let key = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("nsec1…")
        });
        let new_relay = cx.new(|cx| InputState::new(window, cx).placeholder("wss://relay.example"));
        let subscriptions = vec![
            cx.subscribe_in(
                &new_relay,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.add_relay(window, cx);
                    }
                },
            ),
            cx.subscribe_in(&key, window, |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.check_key(cx);
                }
            }),
        ];
        name.update(cx, |input, cx| input.focus(window, cx));
        Self {
            paths,
            mode: Mode::Create,
            name,
            key,
            key_check: KeyCheck::Empty,
            lookups: 0,
            new_relay,
            relays: default_relays(),
            error: None,
            creating: false,
            _subscriptions: subscriptions,
            _task: None,
            _lookup: None,
            _choose: None,
        }
    }

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.error = None;
        match mode {
            Mode::Create => self.name.update(cx, |input, cx| input.focus(window, cx)),
            Mode::Import => self.key.update(cx, |input, cx| input.focus(window, cx)),
        }
        cx.notify();
    }

    /// Check the key as it now stands, and look up its profile if it is
    /// a key not looked up yet.
    fn check_key(&mut self, cx: &mut Context<Self>) {
        let text = self.key.read(cx).value();
        if text.trim().is_empty() {
            self.forget_lookup();
            self.key_check = KeyCheck::Empty;
        } else {
            match identity::parse_secret_key(&text) {
                Err(e) => {
                    self.forget_lookup();
                    self.key_check = KeyCheck::Invalid(ui::sentence(&e.to_string()));
                }
                Ok(keys) => {
                    let pubkey = keys.public_key();
                    let known = matches!(
                        &self.key_check,
                        KeyCheck::Valid { pubkey: p, .. } if *p == pubkey
                    );
                    if !known {
                        self.key_check = KeyCheck::Valid {
                            pubkey,
                            npub: pubkey.to_bech32().unwrap_or_else(|_| pubkey.to_hex()),
                            lookup: Lookup::Looking,
                        };
                        self.look_up(cx);
                    }
                }
            }
        }
        cx.notify();
    }

    /// Drop the answer of any lookup still running.
    fn forget_lookup(&mut self) {
        self.lookups += 1;
        self._lookup = None;
    }

    /// Ask the relays in the list for the key's profile.
    fn look_up(&mut self, cx: &mut Context<Self>) {
        let KeyCheck::Valid { pubkey, .. } = &self.key_check else {
            return;
        };
        let pubkey = *pubkey;
        self.forget_lookup();
        let lookups = self.lookups;
        if self.relays.is_empty() {
            self.set_lookup(Lookup::Failed(
                "Add a relay, and Kremvax will look up this key's profile there.".into(),
            ));
            return;
        }
        self.set_lookup(Lookup::Looking);
        let relays = self.relays.clone();
        self._lookup = Some(backend::run(
            cx,
            async move { lookup_profile(&relays, pubkey, LOOKUP_TIMEOUT).await },
            move |this, result, cx| {
                if this.lookups != lookups {
                    return;
                }
                let named = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
                this.set_lookup(match result {
                    Ok(Some(p)) => Lookup::Found(named(p.display_name).or(named(p.name))),
                    Ok(None) => Lookup::NotFound,
                    Err(e) => Lookup::Failed(ui::sentence(&e.to_string())),
                });
                cx.notify();
            },
        ));
    }

    fn set_lookup(&mut self, new: Lookup) {
        if let KeyCheck::Valid { lookup, .. } = &mut self.key_check {
            *lookup = new;
        }
    }

    /// Let the user pick a file holding the key, and put its first line
    /// that isn't blank in the key field.
    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use this key".into()),
        });
        self._choose = Some(cx.spawn_in(window, async move |this, cx| {
            let result = chosen.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        let Some(path) = paths.first() else { return };
                        match read_key_file(path) {
                            Ok(text) => {
                                this.key
                                    .update(cx, |input, cx| input.set_value(text, window, cx));
                                this.check_key(cx);
                            }
                            Err(why) => {
                                this.forget_lookup();
                                this.key_check = KeyCheck::Invalid(why);
                            }
                        }
                    }
                    // Cancelled.
                    Ok(Ok(None)) | Err(_) => {}
                    Ok(Err(e)) => {
                        this.error = Some(format!(
                            "Kremvax couldn't open a file chooser ({e}). Paste the key instead."
                        ));
                    }
                }
                cx.notify();
            });
        }));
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
                    self.relays_changed(cx);
                }
                self.error = None;
                self.new_relay
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            Err(e) => self.error = Some(ui::sentence(&e.to_string())),
        }
        cx.notify();
    }

    /// Look the key up again, on the new list of relays.
    fn relays_changed(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Import {
            self.look_up(cx);
        }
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
        match self.mode {
            Mode::Create => {
                let name = self.name.read(cx).value().trim().to_string();
                self.start(
                    async move {
                        let k = Kremvax::init(paths, &relays).await?;
                        if !name.is_empty() {
                            k.set_profile(&ProfileUpdate {
                                name: Some(name),
                                ..ProfileUpdate::default()
                            })
                            .await?;
                        }
                        Ok(Backend::from(k))
                    },
                    cx,
                );
            }
            Mode::Import => {
                if !matches!(self.key_check, KeyCheck::Valid { .. }) {
                    self.error =
                        Some("Paste your secret key first, or choose a file that holds it.".into());
                    cx.notify();
                    return;
                }
                let secret = self.key.read(cx).value().to_string();
                self.start(
                    async move {
                        let k = Kremvax::import(paths, &secret, &relays).await?;
                        Ok(Backend::from(k))
                    },
                    cx,
                );
            }
        }
    }

    /// Run `job`, which sets up the identity, and move on when it is done.
    fn start(
        &mut self,
        job: impl Future<Output = kremvax_client::Result<Backend>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.creating = true;
        self.error = None;
        cx.notify();
        self._task = Some(backend::run(cx, job, |this, result, cx| {
            this.creating = false;
            match result {
                Ok(backend) => cx.emit(Created(backend)),
                Err(e) => this.error = Some(ui::sentence(&e.to_string())),
            }
            cx.notify();
        }));
    }

    fn render_name(&self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap_2()
            .child(ui::hint(
                format!(
                    "The key is made on this computer and kept in {}.",
                    self.paths.data_dir.display()
                ),
                cx,
            ))
            .child(ui::section("Your name", cx))
            .child(Input::new(&self.name))
            .child(ui::hint(
                "Shown next to your posts. You can change it later, or leave it empty.",
                cx,
            ))
    }

    fn render_key(&self, cx: &mut Context<Self>) -> Div {
        let status = match &self.key_check {
            KeyCheck::Empty => None,
            KeyCheck::Invalid(why) => Some(ui::error_text(why.clone(), cx)),
            KeyCheck::Valid {
                pubkey,
                npub,
                lookup,
            } => {
                let profile = match lookup {
                    Lookup::Looking => ui::hint("Looking up its profile on the relays below…", cx),
                    Lookup::Found(Some(name)) => h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().child("Its profile on the relays below:"))
                        .child(ui::avatar(name, ui::person_color(pubkey)))
                        .child(div().font_weight(FontWeight::BOLD).child(name.clone())),
                    Lookup::Found(None) => {
                        div().child("It has a profile on the relays below, with no name in it.")
                    }
                    Lookup::NotFound => ui::hint(
                        "No profile for it on the relays below. If it has one elsewhere, add \
                         one of those relays, so Kremvax starts from it.",
                        cx,
                    ),
                    Lookup::Failed(why) => {
                        ui::warning_text(format!("Kremvax couldn't look up its profile. {why}"), cx)
                    }
                };
                Some(
                    v_flex()
                        .gap_1()
                        .child(ui::field("Public key", ui::selectable("npub", npub)))
                        .child(profile)
                        .child(ui::hint(
                            "Check that this is your public key. Kremvax leaves your \
                             follows, mute list and relay list alone, and won't change \
                             your profile before it has fetched it from your relays.",
                            cx,
                        )),
                )
            }
        };
        v_flex()
            .gap_2()
            .child(ui::section("Your secret key", cx))
            .child(div().child(
                "Paste the secret key (nsec1… or 64 hex digits) from the Nostr client \
                 you use now, or choose a file that holds it.",
            ))
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.key).mask_toggle()))
                    .child(
                        Button::new("choose-key-file")
                            .label("Choose file…")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.choose_file(window, cx)),
                            ),
                    ),
            )
            .children(status)
            .child(ui::hint(
                format!(
                    "Kremvax keeps a copy in {}, readable only by you. The copy isn't \
                     encrypted, so while Kremvax is in alpha you may prefer a new identity \
                     for it.",
                    self.paths.data_dir.display()
                ),
                cx,
            ))
    }
}

/// The first line of the file at `path` that isn't blank, or why it
/// can't be read.
fn read_key_file(path: &Path) -> Result<String, String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(64 * 1024).read_to_string(&mut text))
        .map_err(|e| format!("Kremvax couldn't read {}: {e}.", path.display()))?;
    match text.lines().map(str::trim).find(|l| !l.is_empty()) {
        Some(line) => Ok(line.to_string()),
        None => Err(format!("{} is empty.", path.display())),
    }
}

impl Render for Welcome {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let identity = match self.mode {
            Mode::Create => self.render_name(cx),
            Mode::Import => self.render_key(cx),
        };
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
                            this.relays_changed(cx);
                            cx.notify();
                        })),
                )
        });
        let (button_label, can_go) = match self.mode {
            Mode::Create => ("Create identity", true),
            Mode::Import => (
                "Use this key",
                matches!(self.key_check, KeyCheck::Valid { .. }),
            ),
        };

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
                 To take part you need an identity: a key that signs your posts.",
            ))
            .child(ui::section("Your identity", cx))
            .child(
                RadioGroup::vertical("identity")
                    .children([
                        "Create a new identity",
                        "Use a key I already have, from another Nostr client",
                    ])
                    .selected_index(Some(match self.mode {
                        Mode::Create => 0,
                        Mode::Import => 1,
                    }))
                    .on_change(cx.listener(|this, ix: &usize, window, cx| {
                        let mode = if *ix == 0 { Mode::Create } else { Mode::Import };
                        this.set_mode(mode, window, cx)
                    })),
            )
            .child(identity)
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
                        .label(button_label)
                        .loading(self.creating)
                        .disabled(self.creating || !can_go)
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

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's prelude has a `test` macro of its own.
    use super::read_key_file;

    #[test]
    fn a_key_file_gives_its_first_line_that_isnt_blank() {
        let dir = std::env::temp_dir().join(format!("kremvax-welcome-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("key.txt");
        std::fs::write(&file, "\n  \n  nsec1abc  \nsecond line\n").unwrap();
        assert_eq!(read_key_file(&file).unwrap(), "nsec1abc");
        std::fs::write(&file, "\n \n").unwrap();
        assert!(read_key_file(&file).unwrap_err().ends_with("is empty."));
        assert!(read_key_file(&dir.join("missing")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
