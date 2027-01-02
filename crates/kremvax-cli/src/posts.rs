//! `kremvax posts`: the posts stored here in one list, newest first, and
//! what narrows it.

use std::fmt::Write as _;
use std::io::IsTerminal;

use kremvax_client::view::{short_id, utc_minute};
use kremvax_client::{Kremvax, ListedPost, PostList, PostQuery};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::progress::window_size;
use crate::{
    Res, author_name, clean, json, legend, name_mentions, plural, prefix, print_json, take_flag,
    take_number, take_value, usage,
};

/// How many posts are listed when nothing else says.
const LATEST: u64 = 20;

/// The mark of a post that is for the user.
const FOR_YOU: char = '@';

/// `kremvax posts [PREFIX] [--by PERSON | --others] [--new] [--count N]
/// [--days N] [--all] [--full]`.
pub async fn command(k: &Kremvax, mut args: Vec<String>, json: bool) -> Res {
    let by = take_value(&mut args, "--by")?;
    let others = take_flag(&mut args, "--others");
    if others && by.is_some() {
        return usage("--others doesn't go with --by, which lists one person's posts");
    }
    let count = take_number(&mut args, "--count", "posts")?;
    let days = take_number(&mut args, "--days", "days")?;
    let unread = take_flag(&mut args, "--new");
    let muted = take_flag(&mut args, "--all");
    let full = take_flag(&mut args, "--full");
    let prefix = prefix(args)?;
    let by = match by.as_deref().map(str::trim) {
        None => None,
        Some(who) if who.eq_ignore_ascii_case("me") => Some(k.public_key()),
        Some(who) => Some(k.resolve_author(who).await?),
    };
    let query = PostQuery {
        prefix,
        by,
        others,
        unread,
        days,
        // Days say how many there are; otherwise the list has to end.
        count: count
            .or(days.is_none().then_some(LATEST))
            .map(|n| usize::try_from(n).unwrap_or(usize::MAX)),
        down_to: None,
        muted,
    };
    let found = k.posts(&query).await?;
    if json {
        return print_json(&json::Posts::new(&found, full));
    }
    let by = match by {
        None => None,
        Some(pk) if pk == k.public_key() => Some("you".to_string()),
        Some(pk) => Some(author_name(&k.author(&pk).await?)),
    };
    let stdout = std::io::stdout();
    let columns = stdout.is_terminal().then(|| window_size().0);
    print!("{}", render(&found, &query, by.as_deref(), full, columns));
    let followed_only = query.prefix.is_none() && query.by.is_none();
    if found.total == 0 && followed_only && k.subscriptions()?.is_empty() {
        println!(
            "You don't follow any groups. To list the posts in one all the same, name it: \
             `kremvax posts GROUP`."
        );
    }
    Ok(())
}

/// Which posts were asked for: `by alice in comp.lang from the last 7 days`.
/// `found` is whether there are any.
fn scope(query: &PostQuery, by: Option<&str>, found: bool) -> String {
    let mut out = String::new();
    if let Some(by) = by {
        let _ = write!(out, "by {by} ");
    } else if query.others {
        out.push_str("by others ");
    }
    match &query.prefix {
        Some(prefix) => {
            let _ = write!(out, "in {prefix}");
        }
        None if by.is_none() => out.push_str("in the groups you follow"),
        None if found => out.push_str("in every group stored here"),
        None => out.push_str("in any group stored here"),
    }
    match query.days {
        None => {}
        Some(1) => out.push_str(" from the last day"),
        Some(days) => {
            let _ = write!(out, " from the last {days} days");
        }
    }
    out
}

/// The list as text, for a terminal of `columns`, or with whole lines when
/// it goes elsewhere.
fn render(
    found: &PostList,
    query: &PostQuery,
    by: Option<&str>,
    full: bool,
    columns: Option<usize>,
) -> String {
    let mut out = String::new();
    let list = &found.posts;
    let scope = scope(query, by, !list.is_empty());
    if list.is_empty() {
        let new = if query.unread { "new " } else { "" };
        let _ = writeln!(out, "No {new}posts {scope}.");
    } else {
        let posts = if query.unread { "New posts" } else { "Posts" };
        let _ = write!(out, "{posts} {scope}: ");
        if list.len() < found.total {
            let _ = write!(out, "the latest {} of ", list.len());
        }
        let _ = write!(out, "{}", found.total);
        if !query.unread {
            // Of them all, not only of those listed.
            let _ = write!(out, ", {} new", found.unread);
        }
        out.push_str("\n\n");
        rows(&mut out, list, full, columns);
        footer(&mut out, list, full);
    }
    let mut left_out = Vec::new();
    if found.unknown > 0 {
        left_out.push(format!(
            "{} from people you don't know, which your reading mode ({}) hides",
            plural(found.unknown, "post"),
            found.mode
        ));
    }
    if found.muted > 0 {
        left_out.push(format!(
            "{} by people you muted or in threads you muted (--all lists them)",
            plural(found.muted, "post")
        ));
    }
    match found.deleted {
        0 => {}
        1 => left_out.push("1 post its author deleted".to_string()),
        n => left_out.push(format!("{n} posts their authors deleted")),
    }
    if !left_out.is_empty() {
        let _ = writeln!(out, "Not listed: {}.", left_out.join(", and "));
    }
    out
}

/// A line for each post, and with `full`, its text under it.
fn rows(out: &mut String, list: &[ListedPost], full: bool, columns: Option<usize>) {
    let names: Vec<String> = list.iter().map(|p| author_name(&p.author)).collect();
    let name_width = names.iter().map(|n| n.width()).max().unwrap_or(0).max(4);
    let group_width = list
        .iter()
        .map(|p| p.group.as_str().len())
        .max()
        .unwrap_or(0)
        .max(5);
    let heading = format!(
        "   {:8}  {:16}  {:name_width$}  {:group_width$}  SUBJECT{}",
        "ID",
        "DATE (UTC)",
        "FROM",
        "GROUP",
        if full { "" } else { " · TEXT" }
    );
    let _ = writeln!(out, "{}", fit(&heading, columns));
    for (p, name) in list.iter().zip(&names) {
        let mark = match (p.muted, p.unread) {
            (true, _) => 'm',
            (false, true) => '*',
            (false, false) => ' ',
        };
        let line = format!(
            "{mark}{} {}  {}  {name}{:pad$}  {:group_width$}  {}",
            if p.for_you() { FOR_YOU } else { ' ' },
            short_id(&p.id),
            utc_minute(p.created_at),
            "",
            p.group.as_str(),
            words(p, full),
            pad = name_width - name.width(),
        );
        let _ = writeln!(out, "{}", fit(&line, columns));
        if full {
            for line in name_mentions(p.body.trim_end(), &p.mentions).lines() {
                let _ = writeln!(out, "{}", format!("    {}", clean(line)).trim_end());
            }
            out.push('\n');
        }
    }
    if !full {
        out.push('\n');
    }
}

/// What a post's line says of it: its subject, and how its text starts,
/// unless the whole text follows.
fn words(p: &ListedPost, full: bool) -> String {
    // On one line, whatever spaces its author put in.
    let subject = clean(&p.subject.split_whitespace().collect::<Vec<_>>().join(" "));
    let text = clean(&p.excerpt);
    if full || text.is_empty() {
        return subject;
    }
    if p.starts_with_subject() {
        return text;
    }
    format!("{subject} · {text}")
}

/// What the marks in the list mean.
fn footer(out: &mut String, list: &[ListedPost], full: bool) {
    if list.iter().any(|p| p.unread && !p.muted) {
        out.push_str("* is new. ");
    }
    out.push_str("Read a post in its thread with `kremvax show ID`.\n");
    if list.iter().any(ListedPost::for_you) {
        let _ = writeln!(
            out,
            "{FOR_YOU} is for you: it answers one of your posts, is in a thread you started, or \
             mentions you."
        );
    }
    if list.iter().any(|p| p.muted) {
        out.push_str("m is by someone you muted, or in a thread you muted.\n");
    }
    // Those the texts mention are named only where the texts are shown.
    let people = list.iter().flat_map(|p| {
        let mentioned = p.mentions.iter().filter(move |_| full);
        std::iter::once(&p.author).chain(mentioned.map(|m| &m.person))
    });
    for line in legend(people) {
        let _ = writeln!(out, "{line}");
    }
}

/// `line` cut to what fits in `columns`, with `…` at the end then. Some
/// characters, such as emoji, are two columns wide.
fn fit(line: &str, columns: Option<usize>) -> String {
    let Some(columns) = columns.filter(|c| line.width() > *c) else {
        return line.to_string();
    };
    let mut left = columns.saturating_sub(1);
    let mut out = String::new();
    for c in line.chars() {
        let width = c.width().unwrap_or(0);
        if width > left {
            break;
        }
        left -= width;
        out.push(c);
    }
    out.truncate(out.trim_end().len());
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use kremvax_client::nostr_sdk::prelude::{Keys, ToBech32};
    use kremvax_client::{Author, EventId, GroupName, Mention, ReadingMode, Timestamp, text};

    use super::*;

    fn person(name: &str) -> Author {
        Author {
            name: name.to_string(),
            ..Author::new(Keys::generate().public_key(), None)
        }
    }

    /// The `n`th post, a reply to the first.
    fn post(n: u8, author: Author, subject: &str, body: &str) -> ListedPost {
        ListedPost {
            id: EventId::from_byte_array([n; 32]),
            thread: EventId::from_byte_array([1; 32]),
            parent: EventId::from_byte_array([1; 32]),
            group: GroupName::parse("test.kremvax").unwrap(),
            subject: subject.to_string(),
            author,
            created_at: Timestamp::from(1_765_000_000 + 60 * u64::from(n)),
            to_your_post: false,
            in_your_thread: false,
            mentions_you: false,
            unread: false,
            muted: false,
            excerpt: text::excerpt(body, 240, |_| "@rms".to_string()),
            body: body.to_string(),
            mentions: Vec::new(),
        }
    }

    fn list(posts: Vec<ListedPost>) -> PostList {
        PostList {
            total: posts.len(),
            unread: posts.iter().filter(|p| p.unread && !p.muted).count(),
            posts,
            muted: 0,
            unknown: 0,
            deleted: 0,
            mode: ReadingMode::Everyone,
        }
    }

    fn all() -> PostQuery {
        PostQuery::default()
    }

    #[test]
    fn a_line_says_when_who_where_and_what() {
        let mut posts = vec![
            post(3, person("ggxx"), "Editors", "Vi, I think.\n\nAnd you?"),
            post(
                2,
                person("rms"),
                "Editors",
                "rms wrote:\n> Which?\n\nEmacs.",
            ),
            post(1, person("rms"), "Which one?", "Which one?\nI have two."),
        ];
        posts[0].unread = true;
        posts[0].in_your_thread = true;
        posts[1].author.trusted = true;
        posts[1].muted = true;
        posts[1].unread = true;
        // The new ones are counted among all of them, listed or not.
        let mut found = list(posts);
        (found.total, found.unread) = (7, 4);
        assert_eq!(
            render(&found, &all(), None, false, None),
            "Posts in the groups you follow: the latest 3 of 7, 4 new\n\
             \n   \
             ID        DATE (UTC)        FROM   GROUP         SUBJECT · TEXT\n\
             *@ 03030303  2025-12-06 05:49  ggxx   test.kremvax  Editors · Vi, I think. And you?\n\
             m  02020202  2025-12-06 05:48  rms ✓  test.kremvax  Editors · Emacs.\n   \
             01010101  2025-12-06 05:47  rms    test.kremvax  Which one? I have two.\n\
             \n\
             * is new. Read a post in its thread with `kremvax show ID`.\n\
             @ is for you: it answers one of your posts, is in a thread you started, or mentions \
             you.\n\
             m is by someone you muted, or in a thread you muted.\n\
             ✓ marks people you trust.\n"
        );
    }

    #[test]
    fn a_whole_text_goes_under_its_line() {
        let rms = Author {
            trusted: true,
            ..person("rms")
        };
        let Ok(npub) = rms.pubkey.to_bech32();
        let body = format!("Ask nostr:{npub}.\n\n\u{1b}[31m> He knows.\n");
        let mut asks = post(2, person("ggxx"), "Editors", &body);
        let range = text::mentions(&body)[0].0.clone();
        asks.mentions = vec![Mention { range, person: rms }];
        let found = list(vec![asks, post(1, person("ggxx"), "Editors", "Which?")]);
        assert_eq!(
            render(&found, &all(), None, true, None),
            "Posts in the groups you follow: 2, 0 new\n\
             \n   \
             ID        DATE (UTC)        FROM  GROUP         SUBJECT\n   \
             02020202  2025-12-06 05:48  ggxx  test.kremvax  Editors\n    \
             Ask @rms ✓.\n\
             \n    \
             [31m> He knows.\n\
             \n   \
             01010101  2025-12-06 05:47  ggxx  test.kremvax  Editors\n    \
             Which?\n\
             \n\
             Read a post in its thread with `kremvax show ID`.\n\
             ✓ marks people you trust.\n"
        );
        // Without the texts, nobody is marked.
        assert!(!render(&found, &all(), None, false, None).contains('✓'));
    }

    #[test]
    fn a_line_is_cut_where_the_terminal_ends() {
        let long = "🙋 Hey, 日本語 and so on. ".repeat(9);
        let found = list(vec![post(1, person("ggxx"), "Editors\tand\nmore", &long)]);
        let whole = render(&found, &all(), None, false, None);
        assert!(whole.contains("  Editors and more · 🙋 Hey, 日本語 and so on. 🙋"));
        for columns in 1..200 {
            let out = render(&found, &all(), None, false, Some(columns));
            let line = out.lines().nth(3).unwrap();
            assert!(line.width() <= columns && line.ends_with('…'), "{line}");
            // In the text, no more is missing than a wide character that
            // would not fit, or a space.
            let in_text = line.contains('·');
            assert!(!in_text || line.width() + 2 >= columns, "{line}");
        }
        let line = whole.lines().nth(3).unwrap();
        assert_eq!(fit(line, Some(line.width())), line, "it fits");
    }

    #[test]
    fn it_says_what_was_asked_for_and_what_is_left_out() {
        let first = |found: &PostList, query: &PostQuery, by: Option<&str>| -> String {
            let out = render(found, query, by, false, None);
            out.lines().next().unwrap().to_string()
        };
        let lang = PostQuery {
            prefix: Some(GroupName::parse("comp.lang").unwrap()),
            days: Some(7),
            ..all()
        };
        let new = PostQuery {
            unread: true,
            days: Some(1),
            ..all()
        };
        let none = list(Vec::new());
        assert_eq!(
            first(&none, &lang, Some("ggxx")),
            "No posts by ggxx in comp.lang from the last 7 days."
        );
        assert_eq!(
            first(&none, &new, None),
            "No new posts in the groups you follow from the last day."
        );
        let mut one = post(2, person("ggxx"), "Editors", "Vi.");
        one.unread = true;
        let mut some = list(vec![one]);
        assert_eq!(
            first(&some, &lang, Some("you")),
            "Posts by you in comp.lang from the last 7 days: 1, 1 new"
        );
        // One person's posts are looked for in every group.
        assert_eq!(
            first(&some, &all(), Some("ggxx")),
            "Posts by ggxx in every group stored here: 1, 1 new"
        );
        assert_eq!(
            first(&none, &all(), Some("ggxx")),
            "No posts by ggxx in any group stored here."
        );
        let others = PostQuery {
            others: true,
            ..all()
        };
        assert_eq!(
            first(&some, &others, None),
            "Posts by others in the groups you follow: 1, 1 new"
        );
        some.total = 30;
        assert_eq!(
            first(&some, &new, None),
            "New posts in the groups you follow from the last day: the latest 1 of 30"
        );

        let last = |found: &PostList| -> String {
            let out = render(found, &all(), None, false, None);
            out.lines().last().unwrap().to_string()
        };
        some.deleted = 1;
        assert_eq!(last(&some), "Not listed: 1 post its author deleted.");
        // Also when nothing else is there to list.
        let some = PostList {
            muted: 1,
            unknown: 2,
            deleted: 3,
            mode: ReadingMode::Collapse,
            ..none
        };
        assert_eq!(
            last(&some),
            "Not listed: 2 posts from people you don't know, which your reading mode (collapse) \
             hides, and 1 post by people you muted or in threads you muted (--all lists them), \
             and 3 posts their authors deleted."
        );
    }
}
