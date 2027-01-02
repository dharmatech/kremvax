//! The event a post is, as JSON in a dialog over the thread: for people who
//! wonder what Nostr carries, or want it for another program.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::*;

use crate::ui;

/// As wide as the window allows, up to this: an id fits on a line.
const WIDTH: f32 = 860.0;

/// The button that copies all of it.
pub const COPY: &str = "copy-raw-json";

/// Show `json`, written by [`kremvax_client::raw::formatted`]. Escape and a
/// click beside the dialog close it.
pub fn open(json: String, window: &mut Window, cx: &mut App) {
    // No line of it can end the code block early: each starts with a brace,
    // or with a quote or a bracket after some spaces.
    let block: SharedString = format!("```json\n{json}\n```").into();
    let json: SharedString = json.into();
    window.open_dialog(cx, move |dialog, _, cx| {
        let text = TextView::markdown("raw-json", block.clone())
            .markdown_extensions(MarkdownExtensions::default().raw_html(false))
            .selectable(true);
        dialog
            .title("Raw JSON")
            .w(px(WIDTH))
            .child(
                v_flex()
                    .gap_3()
                    .child(ui::hint(
                        "This is the post as relays keep it: a Nostr event, signed by its author.",
                        cx,
                    ))
                    .child(text),
            )
            .footer(
                DialogFooter::new().child(
                    Clipboard::new(COPY)
                        .label("Copy")
                        .small()
                        .value(json.clone()),
                ),
            )
    });
}
