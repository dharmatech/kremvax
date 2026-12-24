//! What the tree view of a thread draws on each post's line to join it to
//! the post it answers.

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Height of a line of the tree.
pub const ROW: f32 = 26.0;
/// Indentation per level.
const INDENT: f32 = 16.0;
/// Where the line down from a post is, from the left of its level.
const STEM: f32 = 7.0;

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

#[cfg(test)]
mod tests {
    use super::{Guide, guides};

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
}
