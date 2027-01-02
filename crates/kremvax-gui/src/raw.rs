//! The event a post is, as JSON in a dialog over the thread: for people who
//! wonder what Nostr carries, or want it for another program.
//!
//! The colors are our own work, a few lines for JSON of one known shape. GPUI
//! Kit can color JSON, but then does it in posts too, and there a stranger's
//! code block could hold up the window for seconds.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::TextView;
use gpui_kit::base::text::MarkdownExtensions;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::*;

use crate::ui;

/// As wide as the window allows, up to this: an id fits on a line.
const WIDTH: f32 = 860.0;

/// The button that copies all of it.
pub const COPY: &str = "copy-raw-json";

/// What is colored in the JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The name of a field or of a tag.
    Name,
    /// Any other string.
    Text,
    Number,
}

impl Part {
    /// What themes call it.
    fn name(self) -> &'static str {
        match self {
            Self::Name => "property",
            Self::Text => "string",
            Self::Number => "number",
        }
    }
}

/// Where the parts are in `json`, in order. It has to be JSON.
fn parts(json: &str) -> Vec<(Range<usize>, Part)> {
    let bytes = json.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        i += 1;
        match bytes[start] {
            b'"' => {
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
                // The first value of a tag says what the others are.
                let name = bytes.get(i) == Some(&b':') || json[..start].ends_with('[');
                out.push((start..i, if name { Part::Name } else { Part::Text }));
            }
            b'0'..=b'9' => {
                while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                out.push((start..i, Part::Number));
            }
            _ => {}
        }
    }
    out
}

/// Show `json`, written by [`kremvax_client::raw::formatted`]. Escape and a
/// click beside the dialog close it.
pub fn open(json: String, window: &mut Window, cx: &mut App) {
    // No line of it can end the code block early: each starts with a brace,
    // or with a quote or a bracket after some spaces.
    let block: SharedString = format!("```\n{json}\n```").into();
    let parts: Arc<[(Range<usize>, Part)]> = parts(&json).into();
    let json: SharedString = json.into();
    window.open_dialog(cx, move |dialog, _, cx| {
        let (parts, theme) = (parts.clone(), cx.theme().highlight_theme.clone());
        let text = TextView::markdown("raw-json", block.clone())
            .markdown_extensions(MarkdownExtensions::default().raw_html(false))
            .selectable(true)
            .code_block_highlighter(move |_| {
                let color = |(range, part): &(Range<usize>, Part)| {
                    Some((range.clone(), theme.style(part.name())?))
                };
                parts.iter().filter_map(color).collect()
            });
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

#[cfg(test)]
mod tests {
    use super::{Part, parts};

    #[test]
    fn names_strings_and_numbers_are_told_apart() {
        let json = r##"{
  "kind": 1111,
  "tags": [
    ["e", "12[", ""],
    ["é\"]"]
  ],
  "content": "[\"no\"]: 5\\",
  "sig": "ab"
}"##;
        let found: Vec<(&str, Part)> = parts(json)
            .into_iter()
            .map(|(range, part)| (&json[range], part))
            .collect();
        use Part::{Name, Number, Text};
        assert_eq!(
            found,
            [
                (r#""kind""#, Name),
                ("1111", Number),
                (r#""tags""#, Name),
                (r#""e""#, Name),
                (r#""12[""#, Text),
                (r#""""#, Text),
                (r#""é\"]""#, Name),
                (r#""content""#, Name),
                (r#""[\"no\"]: 5\\""#, Text),
                (r#""sig""#, Name),
                (r#""ab""#, Text),
            ]
        );
        // Not JSON, but no reason to fall over.
        for odd in ["\"", "\"\\", "\"é\\", "[\"", "5"] {
            parts(odd);
        }
    }
}
