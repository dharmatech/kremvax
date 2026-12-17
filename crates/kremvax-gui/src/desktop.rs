//! How the client fits into the desktop: quitting when its window closes,
//! and on macOS the menu bar and the usual Command-key shortcuts.
//!
//! GPUI Kit leaves these to the application. Linux desktops have no menu
//! bar convention for a client like this one, so there it sets up only
//! the quitting.

use gpui_kit::*;

actions!(
    kremvax,
    [Quit, Hide, HideOthers, ShowAll, Minimize, Zoom, CloseWindow]
);

/// Set up quitting and, on macOS, the menu bar and its shortcuts, and
/// bring the client to the front.
pub fn init(cx: &mut App) {
    // The client has one window, so closing it ends the program. Linux
    // already does this; a Mac app keeps running with no windows open
    // unless it quits itself.
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();

    if cfg!(target_os = "macos") {
        mac_menus(cx);
        // Otherwise a Mac app started from a terminal opens behind it,
        // with the terminal's menus in the menu bar, until clicked.
        cx.activate(true);
    }
}

/// The application and Window menus a Mac user expects. Each item shows
/// its shortcut, which GPUI finds in the key bindings below.
fn mac_menus(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| with_active_window(cx, |window| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| with_active_window(cx, |window| window.zoom_window()));
    cx.on_action(|_: &CloseWindow, cx| with_active_window(cx, |window| window.remove_window()));

    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
    ]);

    // macOS shows the first menu under the application's name.
    cx.set_menus([
        Menu::new("Kremvax").items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Kremvax", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Kremvax", Quit),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
    ]);
}

/// Run `f` on the window in front, if there is one.
fn with_active_window(cx: &mut App, f: impl FnOnce(&mut Window)) {
    if let Some(window) = cx.active_window() {
        let _ = window.update(cx, |_, window, _| f(window));
    }
}
