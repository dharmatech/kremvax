//! The window's root: the first-run screen until an identity exists, then
//! the main screen.

use gpui_kit::component::{ActiveTheme, TitleBar, v_flex};
use gpui_kit::*;
use kremvax_client::Paths;

use crate::backend::Backend;
use crate::welcome::{Created, Welcome};
use crate::workspace::Workspace;

pub struct KremvaxApp {
    screen: Screen,
    _created: Option<Subscription>,
}

enum Screen {
    Welcome(Entity<Welcome>),
    Main(Entity<Workspace>),
    /// The identity exists but could not be opened.
    Failed(String),
}

impl KremvaxApp {
    pub fn new(paths: Paths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if paths.has_identity() {
            let screen = match Backend::open(paths) {
                Ok(backend) => Screen::Main(cx.new(|cx| Workspace::new(backend, window, cx))),
                Err(e) => Screen::Failed(e.to_string()),
            };
            return Self {
                screen,
                _created: None,
            };
        }
        let welcome = cx.new(|cx| Welcome::new(paths, window, cx));
        let created = cx.subscribe_in(&welcome, window, |this, _, event: &Created, window, cx| {
            let backend = event.0.clone();
            this.screen = Screen::Main(cx.new(|cx| Workspace::new(backend, window, cx)));
            this._created = None;
            cx.notify();
        });
        Self {
            screen: Screen::Welcome(welcome),
            _created: Some(created),
        }
    }
}

impl Render for KremvaxApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let root = div()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground);
        match &self.screen {
            Screen::Welcome(w) => root.child(w.clone()),
            Screen::Main(m) => root.child(m.clone()),
            Screen::Failed(e) => root.child(
                v_flex()
                    .size_full()
                    .child(TitleBar::new().child("Kremvax"))
                    .child(
                        v_flex()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Kremvax could not open your identity"),
                            )
                            .child(div().text_color(theme.danger).child(e.clone())),
                    ),
            ),
        }
    }
}
