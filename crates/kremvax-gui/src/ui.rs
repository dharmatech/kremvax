//! Small drawing helpers shared by the screens.

use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::*;
use kremvax_client::{Activity, Author, PublicKey, text, view};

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

/// A warning: something to look at twice, not a failure.
pub fn warning_text(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().warning)
        .child(text.into())
}

/// The warning after trusting `name` when the user already trusts other
/// people by that name, directly or through others, one of whom may be a
/// copy; `None` if there are none. The caller says how to undo it.
pub fn namesake_warning(name: &str, namesakes: &[Author]) -> Option<String> {
    let keys: Vec<String> = namesakes
        .iter()
        .map(|a| match a.trust_path() {
            Some(path) => format!("{}, trusted via {path}", view::short_npub(&a.pubkey)),
            None => view::short_npub(&a.pubkey),
        })
        .collect();
    match keys.as_slice() {
        [] => None,
        [key] => Some(format!(
            "Careful: you also trust someone else called {name} ({key}). Anyone can copy a \
             name and a profile."
        )),
        _ => Some(format!(
            "Careful: you also trust {} other people called {name} ({}). Anyone can copy a \
             name and a profile.",
            keys.len(),
            keys.join("; ")
        )),
    }
}

/// A person as a message names them: their name and short npub, or just
/// the short npub when no profile has named them.
pub fn who(author: &Author) -> String {
    if author.is_named() {
        format!("{} ({})", author.name, view::short_npub(&author.pubkey))
    } else {
        author.name.clone()
    }
}

/// A mention in a post's text: `@name`, then ✓ for someone the user
/// trusts, or words for someone they chose not to trust and for a copy of
/// a trusted person's name, as the post's header says them.
pub fn mention_label(author: &Author) -> String {
    let mut out = format!("@{}", author.name);
    if author.trusted {
        out.push_str(" ✓");
    } else if author.distrusted {
        out.push_str(" (not trusted)");
    }
    if author.shares_trusted_name {
        out.push_str(&format!(" (not the {} you trust)", author.name));
    }
    out
}

/// The tooltip over a mention: who it names, by key, and how the user
/// stands with them.
pub fn mention_tip(author: &Author) -> String {
    let mut out = who(author);
    if author.distrusted {
        add_sentence(&mut out, "You chose not to trust them.");
    } else if let Some(path) = author.trust_path() {
        add_sentence(
            &mut out,
            &format!("Trusted through others: you → {path} → {}.", author.name),
        );
    } else if author.trusted {
        add_sentence(&mut out, "You trust them.");
    }
    if author.shares_trusted_name {
        add_sentence(
            &mut out,
            &format!(
                "Not the {} you trust: another key with that name.",
                author.name
            ),
        );
    }
    out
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

/// `1 person`, `2 people`.
/// `1 reply`, `2 replies`.
pub fn replies(n: usize) -> String {
    if n == 1 {
        "1 reply".to_string()
    } else {
        format!("{n} replies")
    }
}

pub fn people(n: usize) -> String {
    if n == 1 {
        "1 person".to_string()
    } else {
        format!("{n} people")
    }
}

/// A group's activity in one short line, for the Browse list: recent
/// posts and people, or when the last post was.
pub fn activity_brief(a: &Activity, days: u64) -> String {
    match (a.posts, a.last_post_at) {
        (0, _) | (_, None) => "No posts yet".to_string(),
        (_, Some(last)) if a.recent_posts == 0 => {
            format!(
                "Last post {} · {}",
                view::utc_date(last),
                people(a.people())
            )
        }
        _ => format!(
            "{} in {} · {}",
            plural(a.recent_posts, "post"),
            plural(days as usize, "day"),
            people(a.people())
        ),
    }
}

/// Add `sentence` to `text`, ending what is there with a full stop.
pub fn add_sentence(text: &mut String, sentence: &str) {
    if !text.is_empty() {
        if !text.ends_with(['.', '!', '?']) {
            text.push('.');
        }
        text.push(' ');
    }
    text.push_str(sentence);
}

/// A branch's activity in one short line, for the Browse list: how many
/// groups, and recent posts or when the last post was.
pub fn branch_brief(a: &Activity, groups: usize, days: u64) -> String {
    let posts = match a.last_post_at {
        None => "no posts yet".to_string(),
        Some(last) if a.recent_posts == 0 => format!("last post {}", view::utc_date(last)),
        Some(_) => format!(
            "{} in {}",
            plural(a.recent_posts, "post"),
            plural(days as usize, "day")
        ),
    };
    format!("{} · {posts}", plural(groups, "group"))
}

/// A group's activity in full, for the top of its thread list.
pub fn activity_line(a: &Activity, days: u64) -> String {
    let Some(last) = a.last_post_at else {
        return "No posts yet.".to_string();
    };
    format!(
        "Last {}: {}, {}. In all: {}, {}, {}. Latest {}.",
        plural(days as usize, "day"),
        plural(a.recent_threads, "thread"),
        plural(a.recent_posts, "post"),
        plural(a.threads, "thread"),
        plural(a.posts, "post"),
        people(a.people()),
        view::utc_date(last),
    )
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
