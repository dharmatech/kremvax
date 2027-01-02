//! The Kremvax graphical client.
//!
//! The screens only draw state and send commands. Everything they show
//! comes from `kremvax-client`, and every change goes through it, so this
//! client and the `kremvax` command-line tool stay in step. Commands run
//! on a tokio runtime in the background ([`backend`]).
//!
//! - [`app`]: chooses between the first-run screen and the main screen.
//! - [`welcome`]: creates an identity.
//! - [`workspace`]: groups, threads and the open thread, side by side, with
//!   the sync status underneath.
//! - [`compose`]: writes a new thread or a reply.
//! - `completion`: whom to list while an `@name` is typed in it.
//! - [`settings`]: name, relays and background sync.
//! - `raw`: shows the Nostr event a post is.
//! - `tree`: what the tree view of a thread draws on each line.
//! - `assets`: the icons.
//! - `desktop`: quitting, and the menu bar on macOS.

pub mod app;
mod assets;
pub mod backend;
mod completion;
pub mod compose;
mod desktop;
mod fonts;
mod pace;
mod raw;
pub mod settings;
mod tree;
mod ui;
pub mod welcome;
pub mod workspace;

use std::path::PathBuf;

use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::*;
use kremvax_client::Paths;

/// What desktops know the client by. They find its name and icon in the
/// desktop file of this name, which the Flatpak in `packaging/flatpak`
/// installs. The Flatpak also keeps the identity in a folder of this name,
/// so it must not change.
pub const APP_ID: &str = "io.github.dharmatech.kremvax";

fn usage() -> String {
    format!(
        "\
Usage: kremvax-gui [--home DIR] [--dark | --light]

The Kremvax graphical client.

  --home DIR   Keep the identity, config and stores under DIR instead of
               {places}.
               KREMVAX_HOME=DIR does the same.
  --dark       Use the dark theme.
  --light      Use the light theme. Without either, follow the system.
  --version    Show Kremvax's version.
",
        places = Paths::standard_places()
    )
}

struct Args {
    home: Option<PathBuf>,
    mode: Option<ThemeMode>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        home: None,
        mode: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--home" => args.home = Some(it.next().ok_or("--home needs a directory")?.into()),
            "--dark" => args.mode = Some(ThemeMode::Dark),
            "--light" => args.mode = Some(ThemeMode::Light),
            "-h" | "--help" => {
                print!("{}", usage());
                std::process::exit(0);
            }
            "--version" => {
                println!("kremvax-gui {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(args)
}

/// Run the client.
pub fn main() {
    let args = match parse_args() {
        Ok(args) => args,
        Err(e) => {
            eprintln!("kremvax-gui: {e}\n\n{}", usage());
            std::process::exit(2);
        }
    };
    let Some(paths) = Paths::resolve(args.home.as_deref()) else {
        eprintln!("kremvax-gui: cannot find your home directory; use --home DIR");
        std::process::exit(1);
    };

    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            fonts::load(cx);
            desktop::init(cx);
            match args.mode {
                Some(mode) => Theme::change(mode, None, cx),
                None => Theme::sync_system_appearance(None, cx),
            }
            let bounds = Bounds::centered(None, size(px(1400.), px(900.)), cx);
            // Ask the desktop for its own title bar. Where it draws none,
            // as GNOME on Wayland, GPUI falls back to client-side
            // decorations and `TitleBar` draws the window buttons; where it
            // draws one, `TitleBar` is just a toolbar under it.
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(560.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Kremvax".into()),
                    ..TitleBar::title_bar_options()
                }),
                window_decorations: Some(WindowDecorations::Server),
                app_id: Some(APP_ID.into()),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| app::KremvaxApp::new(paths, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
