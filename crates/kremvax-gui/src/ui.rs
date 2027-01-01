//! Small drawing helpers shared by the screens.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Icon, IconName, h_flex};
use gpui_kit::*;
use kremvax_client::{
    Activity, Author, Likes, LinkedPost, OlderReport, Posted, PublicKey, RelayReport, SyncReport,
    Timestamp, text, view,
};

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

/// A link to a post that isn't stored here. Only the post itself could say
/// more: the link's author could write anything.
pub const NOT_HERE: &str = "⇣ a post you don't have yet";

/// Most characters of a subject in a link to a post.
const LINK_SUBJECT: usize = 60;

/// A link to a post, in another post's text: `↗ Macros · nooga ✓,
/// 2026-12-23`.
pub fn post_label(post: &LinkedPost) -> String {
    let mut subject: String = post.subject.chars().take(LINK_SUBJECT).collect();
    if subject.len() < post.subject.len() {
        subject.push('…');
    }
    // As a mention names people, but for the `@`: it doesn't tell them.
    let author = mention_label(&post.author);
    format!(
        "↗ {subject} · {}, {}",
        author.trim_start_matches('@'),
        view::list_time(post.created_at, Timestamp::now())
    )
}

/// The tooltip over a link to a post: its group, and how the post starts.
/// `None` stands for a post that isn't stored here.
pub fn post_tip(post: Option<&LinkedPost>) -> String {
    let Some(post) = post else {
        return "Click to see about downloading it.".to_string();
    };
    let start = match post {
        _ if post.deleted => "Deleted by its author.".to_string(),
        _ if post.muted => format!("You muted {}.", post.author.name),
        _ if post.excerpt.is_empty() => String::new(),
        _ => post.excerpt.clone(),
    };
    format!("In {}\n{start}", group_path(post.group.as_str()))
        .trim_end()
        .to_string()
}

/// A tooltip that wraps: the start of a post is longer than a window is
/// wide.
pub fn wide_tooltip(text: String, window: &mut Window, cx: &mut App) -> AnyView {
    let text = SharedString::from(text);
    Tooltip::element(move |_, _| div().max_w(px(420.)).child(text.clone())).build(window, cx)
}

/// How far the mouse may move between pressing and releasing its button for
/// that to be a click, in text that can be selected. A letter is wider.
const CLICK_MOVES: f64 = 6.;

/// Lets a click on a link in text that can be selected go through when the
/// mouse isn't held perfectly still. GPUI Kit (1.2 too) takes a press that
/// moves by even one pixel as selecting text, and then as no click. So the
/// text isn't told of moves until they add up to more than [`CLICK_MOVES`].
/// What is then selected still starts where the button was pressed.
#[derive(Clone, Default)]
pub struct SteadyClicks(Rc<Cell<Option<Press>>>);

/// The mouse's button is down, since it was pressed over the text.
#[derive(Clone, Copy)]
struct Press {
    at: Point<Pixels>,
    /// The mouse has moved too far for a click.
    drags: bool,
}

impl SteadyClicks {
    /// `text`, with small moves kept from it. The listeners are drawn anew
    /// with every frame, so what they know of the press is kept in `self`.
    pub fn over(&self, text: impl IntoElement) -> Div {
        let press = self.0.clone();
        let listen = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            window.on_mouse_event({
                let press = press.clone();
                move |event: &MouseDownEvent, phase, _, _| {
                    let over = bounds.contains(&event.position);
                    if phase.capture() && event.button == MouseButton::Left && over {
                        press.set(Some(Press {
                            at: event.position,
                            drags: false,
                        }));
                    }
                }
            });
            window.on_mouse_event({
                let press = press.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    let Some(Press { at, drags: false }) = press.get() else {
                        return;
                    };
                    if !phase.capture() || event.pressed_button != Some(MouseButton::Left) {
                        return;
                    }
                    if (event.position - at).magnitude() > CLICK_MOVES {
                        press.set(Some(Press { at, drags: true }));
                    } else {
                        cx.stop_propagation();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, _| {
                if phase.capture() && event.button == MouseButton::Left {
                    press.set(None);
                }
            });
        };
        div()
            .relative()
            .child(canvas(|_, _, _| (), listen).absolute().size_full())
            .child(text)
    }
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

/// What a list of replies to the user holds: `2 replies`, `1 mention`,
/// `2 replies and 1 mention`. A mention here is a post that only
/// mentions the user.
pub fn replies_and_mentions(replies: usize, mentions: usize) -> String {
    match (replies, mentions) {
        (r, 0) => self::replies(r),
        (0, m) => plural(m, "mention"),
        (r, m) => format!("{} and {}", self::replies(r), plural(m, "mention")),
    }
}

/// New posts for the user after a sync: `1 new reply to you`, `2 new
/// mentions of you`, `1 new reply to you and 1 new mention of you`.
pub fn new_for_you(replies: usize, mentions: usize) -> String {
    let replies = match replies {
        0 => None,
        1 => Some("1 new reply to you".to_string()),
        n => Some(format!("{n} new replies to you")),
    };
    let mentions = match mentions {
        0 => None,
        1 => Some("1 new mention of you".to_string()),
        n => Some(format!("{n} new mentions of you")),
    };
    [replies, mentions]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" and ")
}

/// What a sync brought, for the status line. It says what the sync
/// covered, so that "nothing new" isn't read as "nothing to fetch". Likes
/// of the user's posts come last: they are the least urgent.
pub fn sync_news(report: &SyncReport) -> String {
    let for_you = match report.replies.len() + report.mentions.len() {
        0 => None,
        _ => Some(new_for_you(report.replies.len(), report.mentions.len())),
    };
    let likes = report.news_of_likes();
    let mut text = match (report.groups.is_empty(), report.new_events(), for_you) {
        (true, _, Some(for_you)) => format!("{for_you}."),
        (true, _, None) if likes.is_some() => String::new(),
        (true, _, None) => "no new replies to you or likes of your posts.".to_string(),
        (false, 0, _) => "nothing new in your groups, replies to you or likes.".to_string(),
        (false, 1, None) => "1 new post or update.".to_string(),
        (false, n, None) => format!("{n} new posts or updates."),
        (false, n, Some(for_you)) => format!("{n} new posts or updates, including {for_you}."),
    };
    if let Some(likes) = likes {
        add_sentence(&mut text, &likes);
    }
    if report.groups.is_empty() {
        add_sentence(
            &mut text,
            "You aren't subscribed to any groups, so no other posts were fetched.",
        );
    }
    text
}

/// What a sync did with one relay, of `groups` the user follows: `1 item
/// accepted, 52 received, 1 new, whole sync`.
pub fn relay_result(relay: &RelayReport, groups: usize) -> String {
    if !relay.connected {
        return "not reached".to_string();
    }
    let mut text = format!(
        "{} accepted, {} received, {} new",
        plural(relay.accepted, "item"),
        relay.received,
        relay.new
    );
    match relay.whole {
        0 => {}
        n if n >= groups => text.push_str(", whole sync"),
        n => text.push_str(&format!(", {n} of {} in full", plural(groups, "group"))),
    }
    text
}

/// What else there is to say about it: what went wrong, what the short checks
/// had missed, and what the relay is still to be asked about.
pub fn relay_notes(relay: &RelayReport, groups: usize) -> Vec<String> {
    let mut notes = relay.problems.clone();
    if relay.only_whole > 0 {
        let how = if relay.whole >= groups {
            "with the whole sync"
        } else {
            "by asking in full"
        };
        let what = plural(relay.only_whole, "item");
        notes.push(format!("{what} came only {how}"));
    }
    if let Some(left) = relay.waiting {
        let what = [
            (left.groups > 0).then(|| plural(left.groups, "group")),
            left.you.then(|| "replies to you".to_string()),
            left.people.then(|| "people you trust".to_string()),
        ];
        let what: Vec<String> = what.into_iter().flatten().collect();
        let when = match left.until {
            Some(until) => format!(
                "after {}, or when you click Sync",
                view::utc_datetime(until)
            ),
            None => "at the next sync".to_string(),
        };
        notes.push(format!(
            "not asked about in full yet: {}. That goes on {when}",
            what.join(", ")
        ));
    }
    notes
}

/// A heart: an outline, or filled for a post the user likes.
pub fn heart(filled: bool) -> Icon {
    // Lucide's heart, whose set has no filled one.
    const FILLED: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"/></svg>"#;
    if filled {
        Icon::empty().data(FILLED)
    } else {
        Icon::new(IconName::Heart)
    }
}

/// The most people a tooltip names as liking a post.
const LIKERS_SHOWN: usize = 5;

/// Who likes a post, for a tooltip: `You, Alan Kay ✓ and 3 others like
/// this.`, and on a line of its own, what isn't counted: `Not counted: 950
/// from people you don't know.` `None` when there is neither.
pub fn likes_tip(likes: &Likes) -> Option<String> {
    let (named, others) = likes.named(LIKERS_SHOWN);
    let mut names: Vec<String> = named
        .into_iter()
        .enumerate()
        .map(|(i, a)| match (i, likes.mine) {
            // The user comes first.
            (0, true) => "You".to_string(),
            _ if a.trusted => format!("{} ✓", a.name),
            _ => a.name.clone(),
        })
        .collect();
    match (others, names.is_empty()) {
        (0, _) => {}
        (n, true) => names.push(people(n)),
        (1, false) => names.push("1 other".to_string()),
        (n, false) => names.push(format!("{n} others")),
    }
    let mut lines = Vec::new();
    match likes.count {
        0 => {}
        1 if !likes.mine => lines.push(format!("{} likes this.", and_list(&names))),
        _ => lines.push(format!("{} like this.", and_list(&names))),
    }
    if let Some(left_out) = likes.left_out() {
        lines.push(format!("Not counted: {left_out}."));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What to say once older threads were asked for. Nothing, when some came
/// and every relay answered: they are in the list.
pub fn older_notice(report: &OlderReport) -> Option<String> {
    let silent: Vec<String> = report.unanswered().map(|url| url.to_string()).collect();
    let mut out = match (report.threads, report.more) {
        (0, _) if silent.len() == report.relays.len() => "No older threads arrived.".to_string(),
        (0, true) if silent.is_empty() => {
            "No older threads arrived this time, but there may still be some.".to_string()
        }
        (0, false) => format!("Your relays have no older threads in {}.", report.group),
        _ => String::new(),
    };
    if !silent.is_empty() {
        let names: Vec<&str> = silent.iter().map(String::as_str).collect();
        add_sentence(
            &mut out,
            &format!(
                "{} didn't answer in full, so there may be more.",
                and_list(&names)
            ),
        );
    }
    (!out.is_empty()).then_some(out)
}

/// What became of the people a post names, for the notice after posting:
/// whom it mentions, and the `@word`s left as text. `None` when it names
/// nobody.
pub fn posted_notice(posted: &Posted) -> Option<String> {
    let mut out = String::new();
    if !posted.mentioned.is_empty() {
        let names: Vec<&str> = posted.mentioned.iter().map(|a| a.name.as_str()).collect();
        out = format!(
            "Mentioned {}, who can find the post once it is sent.",
            and_list(&names)
        );
    }
    if !posted.unmatched.is_empty() {
        let words: Vec<String> = posted.unmatched.iter().map(|w| format!("@{w}")).collect();
        let (who, verb) = match words.len() {
            1 => ("isn't anyone", "stays"),
            _ => ("aren't anyone", "stay"),
        };
        add_sentence(
            &mut out,
            &format!(
                "{} {who} you trust, so {} as text. To mention someone you don't trust, \
                 paste their npub.",
                and_list(&words),
                if words.len() == 1 {
                    format!("it {verb}")
                } else {
                    format!("they {verb}")
                }
            ),
        );
    }
    (!out.is_empty()).then_some(out)
}

/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[impl AsRef<str>]) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_string(),
        [rest @ .., last] => format!(
            "{} and {}",
            rest.iter()
                .map(|s| s.as_ref())
                .collect::<Vec<_>>()
                .join(", "),
            last.as_ref()
        ),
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

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's prelude has a `test` macro of its own.
    use super::{
        likes_tip, new_for_you, older_notice, posted_notice, relay_notes, relay_result,
        replies_and_mentions, sync_news,
    };
    use kremvax_client::nostr_sdk::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};
    use kremvax_client::{
        Author, EventId, GroupName, LikedPost, Likes, OlderReport, Posted, RelayReport, RelayUrl,
        SyncReport, Timestamp, Waiting,
    };

    #[test]
    fn counts_say_replies_and_mentions() {
        assert_eq!(replies_and_mentions(2, 0), "2 replies");
        assert_eq!(replies_and_mentions(0, 1), "1 mention");
        assert_eq!(replies_and_mentions(1, 2), "1 reply and 2 mentions");
        assert_eq!(new_for_you(1, 0), "1 new reply to you");
        assert_eq!(new_for_you(0, 2), "2 new mentions of you");
        assert_eq!(
            new_for_you(2, 1),
            "2 new replies to you and 1 new mention of you"
        );
    }

    #[test]
    fn the_notice_after_posting_says_who_was_mentioned_and_what_stayed_text() {
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "hi")
            .finalize(&keys)
            .unwrap();
        let person = |name: &str| Author {
            name: name.to_string(),
            ..Author::new(Keys::generate().public_key(), None)
        };
        let posted = |mentioned: Vec<Author>, unmatched: &[&str]| Posted {
            event: event.clone(),
            mentioned,
            unmatched: unmatched.iter().map(|w| w.to_string()).collect(),
        };
        assert_eq!(posted_notice(&posted(vec![], &[])), None);
        assert_eq!(
            posted_notice(&posted(vec![person("nooga"), person("gavr")], &[])).unwrap(),
            "Mentioned nooga and gavr, who can find the post once it is sent."
        );
        assert_eq!(
            posted_notice(&posted(vec![person("nooga")], &["foo", "bar", "baz"])).unwrap(),
            "Mentioned nooga, who can find the post once it is sent. @foo, @bar and @baz \
             aren't anyone you trust, so they stay as text. To mention someone you don't \
             trust, paste their npub."
        );
        assert_eq!(
            posted_notice(&posted(vec![], &["foo"])).unwrap(),
            "@foo isn't anyone you trust, so it stays as text. To mention someone you don't \
             trust, paste their npub."
        );
    }

    /// A relay that was reached and had nothing.
    fn relay(url: &str) -> RelayReport {
        RelayReport {
            url: RelayUrl::parse(url).unwrap(),
            connected: true,
            accepted: 0,
            received: 0,
            new: 0,
            duplicates: 0,
            invalid: 0,
            problems: vec![],
            cut_short: false,
            interrupted: 0,
            incomplete: 0,
            capped: false,
            whole: 0,
            only_whole: 0,
            waiting: None,
            traffic: Default::default(),
        }
    }

    #[test]
    fn details_say_what_each_relay_was_asked_about() {
        let asked = |whole, only_whole| RelayReport {
            received: 53,
            new: 1,
            whole,
            only_whole,
            ..relay("wss://relay.example")
        };
        let quiet = asked(0, 0);
        let first = "0 items accepted, 53 received, 1 new";
        assert_eq!(relay_result(&quiet, 8), first);
        assert!(relay_notes(&quiet, 8).is_empty());
        let whole = asked(8, 1);
        assert_eq!(relay_result(&whole, 8), format!("{first}, whole sync"));
        assert_eq!(
            relay_notes(&whole, 8),
            ["1 item came only with the whole sync"]
        );

        let waiting = |until| {
            Some(Waiting {
                groups: 6,
                you: true,
                people: true,
                until,
            })
        };
        let strict = |until| RelayReport {
            problems: vec!["asked Kremvax to slow down".into()],
            waiting: waiting(until),
            ..asked(2, 3)
        };
        let strict_now = strict(None);
        assert_eq!(
            relay_result(&strict_now, 8),
            format!("{first}, 2 of 8 groups in full")
        );
        let left = "not asked about in full yet: 6 groups, replies to you, people you trust.";
        assert_eq!(
            relay_notes(&strict_now, 8),
            [
                "asked Kremvax to slow down",
                "3 items came only by asking in full",
                &format!("{left} That goes on at the next sync"),
            ]
        );
        let later = strict(Some(Timestamp::from(1_798_761_600)));
        assert_eq!(
            relay_notes(&later, 8)[2],
            format!("{left} That goes on after 2027-01-01 00:00 UTC, or when you click Sync")
        );
        let away = RelayReport {
            connected: false,
            ..relay("wss://away.example")
        };
        assert_eq!(relay_result(&away, 8), "not reached");
    }

    #[test]
    fn a_notice_says_when_older_threads_did_not_come() {
        let away = || RelayReport {
            connected: false,
            ..relay("wss://away.example")
        };
        let slow = || RelayReport {
            problems: vec!["hung up".into()],
            ..relay("wss://slow.example")
        };
        let notice = |threads, more, relays| {
            older_notice(&OlderReport {
                group: GroupName::parse("test.kremvax").unwrap(),
                threads,
                more,
                relays,
                took: Default::default(),
            })
        };
        let good = || relay("wss://good.example");
        assert_eq!(notice(100, true, vec![good()]), None);
        assert_eq!(notice(3, false, vec![good()]), None);
        assert_eq!(
            notice(0, false, vec![good()]).unwrap(),
            "Your relays have no older threads in test.kremvax."
        );
        assert_eq!(
            notice(0, true, vec![good()]).unwrap(),
            "No older threads arrived this time, but there may still be some."
        );
        assert_eq!(
            notice(7, true, vec![good(), away()]).unwrap(),
            "wss://away.example didn't answer in full, so there may be more."
        );
        assert_eq!(
            notice(0, true, vec![away(), slow()]).unwrap(),
            "No older threads arrived. wss://away.example and wss://slow.example didn't \
             answer in full, so there may be more."
        );
    }

    #[test]
    fn the_status_line_says_what_a_sync_brought() {
        let group = GroupName::parse("test.kremvax").unwrap();
        let id = |n: u8| EventId::from_byte_array([n; 32]);
        let liked = |n: u8| LikedPost {
            id: id(n),
            thread: id(1),
            group: group.clone(),
            subject: "Terminals".into(),
            excerpt: "A VT220.".into(),
            created_at: Timestamp::from(0),
            liked_at: Timestamp::from(0),
            new: 3,
            new_people: vec![Author {
                name: "nooga".into(),
                ..Author::new(Keys::generate().public_key(), None)
            }],
            likes: Likes {
                count: 3,
                people: vec![Author {
                    name: "nooga".into(),
                    ..Author::new(Keys::generate().public_key(), None)
                }],
                ..Likes::default()
            },
        };
        let report = |new: usize, groups: &[&GroupName], replies: &[u8], likes: &[u8]| {
            let relay = RelayReport {
                received: new,
                new,
                ..relay("wss://relay.example")
            };
            sync_news(&SyncReport {
                groups: groups.iter().map(|g| (*g).clone()).collect(),
                replies: replies.iter().map(|n| id(*n)).collect(),
                likes: likes.iter().map(|n| liked(*n)).collect(),
                relays: vec![relay],
                ..SyncReport::default()
            })
        };
        assert_eq!(
            report(0, &[&group], &[], &[]),
            "nothing new in your groups, replies to you or likes."
        );
        assert_eq!(report(1, &[&group], &[], &[]), "1 new post or update.");
        assert_eq!(
            report(3, &[&group], &[], &[1]),
            "3 new posts or updates. nooga and 2 others liked your post."
        );
        assert_eq!(
            report(9, &[&group], &[5], &[1, 2]),
            "9 new posts or updates, including 1 new reply to you. 2 of your posts have \
             new likes."
        );
        let rest = "You aren't subscribed to any groups, so no other posts were fetched.";
        assert_eq!(
            report(0, &[], &[], &[]),
            format!("no new replies to you or likes of your posts. {rest}")
        );
        assert_eq!(
            report(3, &[], &[], &[1]),
            format!("nooga and 2 others liked your post. {rest}")
        );
        assert_eq!(
            report(4, &[], &[5], &[1]),
            format!("1 new reply to you. nooga and 2 others liked your post. {rest}")
        );
    }

    #[test]
    fn a_tooltip_says_who_likes_a_post() {
        let person = |name: &str, trusted: bool| Author {
            name: name.to_string(),
            trusted,
            ..Author::new(Keys::generate().public_key(), None)
        };
        let tip = |likes: &Likes| likes_tip(likes).unwrap();
        assert_eq!(likes_tip(&Likes::default()), None);
        let mut likes = Likes {
            count: 1,
            people: vec![person("Alan Kay", true)],
            ..Likes::default()
        };
        assert_eq!(tip(&likes), "Alan Kay ✓ likes this.");
        likes.mine = true;
        assert_eq!(tip(&likes), "You like this.");
        likes.count = 5;
        likes.people.push(person("nooga", false));
        assert_eq!(tip(&likes), "You, nooga and 3 others like this.");
        likes.unknown = 950;
        assert_eq!(
            tip(&likes),
            "You, nooga and 3 others like this.\nNot counted: 950 from people you don't know."
        );
        likes = Likes {
            muted: 1,
            ..Likes::default()
        };
        assert_eq!(tip(&likes), "Not counted: 1 from someone you muted.");
        // Keys without a name are only counted.
        let key = Author::new(Keys::generate().public_key(), None);
        likes = Likes {
            count: 1_755,
            people: vec![key; 10],
            ..Likes::default()
        };
        assert_eq!(tip(&likes), "1755 people like this.");
    }
}
