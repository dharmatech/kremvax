//! Small drawing helpers shared by the screens.

use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::*;
use kremvax_client::{PublicKey, text};

/// A color for a person, the same every time.
pub fn person_color(pubkey: &PublicKey) -> Hsla {
    const PALETTE: [u32; 8] = [
        0x3b6ea8, 0xc05a3a, 0x4a8f5c, 0x8a5aa8, 0xb08a2a, 0x3a8f96, 0xb0456e, 0x6b7a2f,
    ];
    let first = pubkey.as_bytes()[0] as usize;
    rgb(PALETTE[first % PALETTE.len()]).into()
}

/// A round badge with a person's initial.
pub fn avatar(name: &str, color: Hsla) -> Div {
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    div()
        .size(px(22.))
        .flex_shrink_0()
        .rounded_full()
        .bg(color)
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(white())
        .child(initial)
}

/// A small label, such as "new" or "not sent yet", in `color` on a pale
/// background of the same color.
pub fn tag(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .px_1p5()
        .rounded_sm()
        .border_1()
        .border_color(color.opacity(0.5))
        .bg(color.opacity(0.15))
        .text_color(color)
        .text_xs()
        .child(text.into())
}

/// A heading for a part of a pane.
pub fn section(title: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .pt_3()
        .pb_1()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().muted_foreground)
        .child(title.into())
}

/// A line of muted text.
pub fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// One line of text the mouse can select, shown exactly as written.
pub fn selectable(id: impl Into<ElementId>, line: &str) -> TextView {
    TextView::markdown(id, text::literal(line))
        .markdown_extensions(MarkdownExtensions::default().raw_html(false))
        .selectable(true)
}

/// An error message.
pub fn error_text(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().danger)
        .child(text.into())
}

/// A row with a label on the left and content on the right.
pub fn field(label: &'static str, content: impl IntoElement) -> Div {
    h_flex()
        .gap_3()
        .items_center()
        .child(div().w(px(90.)).flex_shrink_0().text_sm().child(label))
        .child(div().flex_1().min_w_0().child(content))
}

/// `comp.lang.lisp` as `comp › lang › lisp`.
pub fn group_path(group: &str) -> String {
    group.split('.').collect::<Vec<_>>().join(" › ")
}

/// `1 thread`, `2 threads`.
pub fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// `the body is empty` as `The body is empty.`: the library's messages,
/// written to fit inside other text, made into a sentence.
pub fn sentence(text: &str) -> String {
    let mut chars = text.trim().chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out: String = first.to_uppercase().chain(chars).collect();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}
