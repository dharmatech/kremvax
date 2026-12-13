//! Spike: does the tokio-to-GPUI bridge keep the window responsive?
//!
//! The window redraws every frame and counts frames. "Slow job" runs a
//! 3-second tokio sleep; "Sync" runs `Kremvax::sync` for the identity in
//! `KREMVAX_HOME` (point it at a throwaway identity on a local relay). When
//! a job finishes, the window shows how long it took and how many frames
//! were drawn meanwhile: about 60 a second means the main thread was never
//! blocked.
//!
//! ```sh
//! KREMVAX_HOME=/tmp/k-alice cargo run -p kremvax-gui --example bridge-spike -- --auto
//! ```
//!
//! `--auto` runs both jobs one after the other, prints the results and quits.

use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::*;
use kremvax_client::Paths;
use kremvax_gui::backend::{self, Backend};

struct Spike {
    backend: Option<Backend>,
    frames: u64,
    running: Option<(&'static str, Instant, u64)>,
    results: Vec<String>,
    auto: bool,
    _task: Option<Task<()>>,
}

impl Spike {
    fn start(&mut self, name: &'static str, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        self.running = Some((name, Instant::now(), self.frames));
        let task = match name {
            "sleep" => backend::run(
                cx,
                async {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    "slept 3 s on tokio".to_string()
                },
                Self::finished,
            ),
            _ => match &self.backend {
                Some(b) => b.run(
                    cx,
                    |k| async move {
                        match k.sync().await {
                            Ok(r) => format!(
                                "synced: {} new events from {} relays, {} sent",
                                r.new_events(),
                                r.relays.len(),
                                r.sent.len()
                            ),
                            Err(e) => format!("sync failed: {e}"),
                        }
                    },
                    Self::finished,
                ),
                None => {
                    self.finished("no identity in KREMVAX_HOME".into(), cx);
                    return;
                }
            },
        };
        self._task = Some(task);
    }

    fn finished(&mut self, outcome: String, cx: &mut Context<Self>) {
        if let Some((name, started, frames)) = self.running.take() {
            let secs = started.elapsed().as_secs_f64();
            let drawn = self.frames - frames;
            let line = format!(
                "{name}: {outcome}; took {secs:.2} s; {drawn} frames drawn meanwhile ({:.0}/s)",
                drawn as f64 / secs
            );
            println!("{line}");
            self.results.push(line);
        }
        if self.auto {
            match self.results.len() {
                1 => self.start("sync", cx),
                _ => cx.quit(),
            }
        }
        cx.notify();
    }
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        window.request_animation_frame();
        if self.auto && self.frames == 30 {
            self.start("sleep", cx);
        }
        let status = match self.running {
            Some((name, started, _)) => {
                format!("running {name}… {:.1} s", started.elapsed().as_secs_f64())
            }
            None => "idle".to_string(),
        };
        v_flex()
            .size_full()
            .p_4()
            .gap_2()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(format!("frame {}", self.frames))
            .child(status)
            .child(
                Button::new("sleep")
                    .primary()
                    .label("Slow job (3 s)")
                    .on_click(cx.listener(|this, _, _, cx| this.start("sleep", cx))),
            )
            .child(
                Button::new("sync")
                    .label("Sync")
                    .on_click(cx.listener(|this, _, _, cx| this.start("sync", cx))),
            )
            .children(self.results.iter().cloned())
    }
}

fn main() {
    let auto = std::env::args().any(|a| a == "--auto");
    let backend = Paths::resolve(None)
        .filter(|p| p.has_identity())
        .and_then(|p| Backend::open(p).ok());
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(None, size(px(700.), px(400.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Kremvax bridge spike".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |_, cx| {
                cx.new(|_| Spike {
                    backend,
                    frames: 0,
                    running: None,
                    results: Vec::new(),
                    auto,
                    _task: None,
                })
            })
            .detach_and_log_err(cx);
        });
}
