//! What the tree view of a thread draws on each post's line: the lines that
//! join it to the post it answers, and a snippet of what its author wrote.

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kremvax_client::PublicKey;
use kremvax_client::text::{self, Block, Span};

/// Height of a line of the tree.
pub const ROW: f32 = 26.0;
/// Indentation per level.
const INDENT: f32 = 16.0;
/// Where the line down from a post is, from the left of its level.
const STEM: f32 = 7.0;
/// Characters in a snippet: more than fits, since the line cuts it off.
const SNIPPET: usize = 240;

/// What one level of indentation shows on a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guide {
    /// Nothing: no more posts to come at this level.
    Blank,
    /// The line going down to a later post.
    Pass,
    /// This post, with more at its level to come.
    Tee,
    /// This post, the last at its level.
    Elbow,
}

/// The guides of each line, from the depths of all of them in display
/// order.
pub fn guides(depths: &[usize]) -> Vec<Vec<Guide>> {
    // For each depth, whether a line further down hangs from the same post.
    let mut later: Vec<bool> = Vec::new();
    let mut out: Vec<Vec<Guide>> = depths
        .iter()
        .rev()
        .map(|&depth| {
            if later.len() <= depth {
                later.resize(depth + 1, false);
            }
            let line = (1..=depth)
                .map(|level| match (level == depth, later[level]) {
                    (false, false) => Guide::Blank,
                    (false, true) => Guide::Pass,
                    (true, true) => Guide::Tee,
                    (true, false) => Guide::Elbow,
                })
                .collect();
            later.truncate(depth + 1);
            later[depth] = true;
            line
        })
        .collect();
    out.reverse();
    out
}

/// Draw a line's guides.
pub fn draw(guides: &[Guide], cx: &App) -> Div {
    let color = cx.theme().muted_foreground.opacity(0.45);
    let middle = ROW / 2.;
    div()
        .flex()
        .flex_none()
        .children(guides.iter().map(move |guide| {
            let down = match guide {
                Guide::Blank => 0.,
                Guide::Elbow => middle,
                Guide::Pass | Guide::Tee => ROW,
            };
            div()
                .relative()
                .flex_none()
                .w(px(INDENT))
                .h(px(ROW))
                .when(down > 0., |level| {
                    level.child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(STEM))
                            .w(px(1.))
                            .h(px(down))
                            .bg(color),
                    )
                })
                .when(matches!(guide, Guide::Tee | Guide::Elbow), |level| {
                    level.child(
                        div()
                            .absolute()
                            .top(px(middle))
                            .left(px(STEM))
                            .w(px(INDENT - STEM - 2.))
                            .h(px(1.))
                            .bg(color),
                    )
                })
        }))
}

/// The start of what a post's author wrote themselves, on one line: without
/// what they quote, nor the `NAME wrote:` before it. A post that only
/// quotes gives the start of its quote, after a `>`.
pub fn snippet(body: &str, mention: impl Fn(&PublicKey) -> String) -> String {
    let blocks = text::parse(body);
    let mut out = String::new();
    own_words(&blocks, &mention, &mut out);
    if out.is_empty() {
        for block in &blocks {
            if let Block::Quote(quoted) = block {
                own_words(quoted, &mention, &mut out);
            }
            if !out.is_empty() {
                out.insert_str(0, "> ");
                break;
            }
        }
    }
    out
}

fn own_words(blocks: &[Block], mention: &impl Fn(&PublicKey) -> String, out: &mut String) {
    for (i, block) in blocks.iter().enumerate() {
        match block {
            Block::Paragraph(lines) => {
                let quotes_next = matches!(blocks.get(i + 1), Some(Block::Quote(_)));
                for (n, line) in lines.iter().enumerate() {
                    let line: String = line
                        .iter()
                        .map(|span| match span {
                            Span::Text { text, .. } | Span::Code(text) | Span::Url(text) => {
                                text.clone()
                            }
                            Span::Mention(pubkey) => mention(pubkey),
                        })
                        .collect();
                    if quotes_next && n + 1 == lines.len() && is_attribution(&line) {
                        continue;
                    }
                    add_words(out, &line);
                }
            }
            Block::Code { text, .. } => add_words(out, text),
            Block::Quote(_) => {}
        }
        if out.chars().count() >= SNIPPET {
            *out = out.chars().take(SNIPPET).collect();
            return;
        }
    }
}

/// The line above a quote that says whose words it holds.
fn is_attribution(line: &str) -> bool {
    let line = line.trim_end();
    line.ends_with("wrote:") || line.ends_with("writes:")
}

fn add_words(out: &mut String, text: &str) {
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
}

/// A changed subject without the old one in `(was: …)` after it, which
/// the lines above it show.
pub fn new_subject(subject: &str) -> &str {
    match subject.find("(was:") {
        Some(at) if at > 0 && subject.ends_with(')') => subject[..at].trim_end(),
        _ => subject,
    }
}

#[cfg(test)]
mod tests {
    use super::{Guide, SNIPPET, guides, new_subject, snippet};

    /// The guides as the command-line tool would draw them.
    fn drawn(depths: &[usize]) -> Vec<String> {
        guides(depths)
            .iter()
            .map(|line| {
                line.iter()
                    .map(|guide| match guide {
                        Guide::Blank => "  ",
                        Guide::Pass => "│ ",
                        Guide::Tee => "├─",
                        Guide::Elbow => "└─",
                    })
                    .collect()
            })
            .collect()
    }

    fn own(body: &str) -> String {
        snippet(body, |_| "@someone".into())
    }

    #[test]
    fn guides_join_each_post_to_the_one_it_answers() {
        assert_eq!(
            drawn(&[0, 1, 2, 3, 2, 1, 2]),
            ["", "├─", "│ ├─", "│ │ └─", "│ └─", "└─", "  └─"]
        );
        assert!(drawn(&[]).is_empty());
    }

    #[test]
    fn a_branch_that_ended_is_not_joined_to_the_next_one() {
        // The two posts at depth 2 answer different posts.
        assert_eq!(drawn(&[0, 1, 2, 1, 2]), ["", "├─", "│ └─", "└─", "  └─"]);
    }

    #[test]
    fn a_snippet_is_what_the_author_wrote() {
        assert_eq!(
            own("nooga wrote:\n> Hello Kremvax!\n>\n> This is very cool!\n\nHey nooga!\n\nThanks."),
            "Hey nooga! Thanks."
        );
        assert_eq!(own("Two\nlines   here"), "Two lines here");
        // Only what introduces a quote is left out.
        assert_eq!(
            own("See what I wrote:\n\nnothing"),
            "See what I wrote: nothing"
        );
        assert_eq!(own("I like this:\n> A line\n\nYes."), "I like this: Yes.");
    }

    #[test]
    fn a_post_that_only_quotes_shows_its_quote() {
        assert_eq!(
            own("bob wrote:\n> alice wrote:\n> > Hi\n>\n> Hello"),
            "> Hello"
        );
        assert_eq!(own(""), "");
    }

    #[test]
    fn a_long_snippet_is_cut() {
        assert_eq!(own(&"é ".repeat(400)).chars().count(), SNIPPET);
    }

    #[test]
    fn a_changed_subject_is_shown_without_the_old_one() {
        assert_eq!(
            new_subject("Browse doesn't update (was: This is a test)"),
            "Browse doesn't update"
        );
        assert_eq!(new_subject("Macros"), "Macros");
        assert_eq!(new_subject("(was: Macros)"), "(was: Macros)");
    }
}
