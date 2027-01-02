//! `kremvax people`: who has posted in the groups stored here, by their
//! first post.

use std::fmt::Write as _;

use kremvax_client::view::utc_date;
use kremvax_client::{GroupName, Kremvax, PeopleList, PeopleQuery};
use unicode_width::UnicodeWidthStr;

use crate::{Res, author_name, json, legend, plural, prefix, print_json, take_flag};

/// `kremvax people [PREFIX] [--all]`.
pub async fn command(k: &Kremvax, mut args: Vec<String>, json: bool) -> Res {
    let muted = take_flag(&mut args, "--all");
    let prefix = prefix(args)?;
    let query = PeopleQuery { prefix, muted };
    let found = k.people(&query).await?;
    if json {
        return print_json(&json::People::from(&found));
    }
    print!("{}", render(&found, query.prefix.as_ref()));
    Ok(())
}

/// `1 person`, `2 people`.
pub fn persons(n: usize) -> String {
    if n == 1 {
        "1 person".to_string()
    } else {
        format!("{n} people")
    }
}

/// The list as text.
fn render(found: &PeopleList, prefix: Option<&GroupName>) -> String {
    let mut out = String::new();
    if found.people.is_empty() && found.muted + found.unknown + found.deleted == 0 {
        let place = prefix.map_or("any group".to_string(), GroupName::to_string);
        let _ = writeln!(out, "No posts in {place} are stored here.");
    } else if found.people.is_empty() {
        out.push_str("Nobody to list.\n");
    } else {
        let place = prefix.map_or(String::new(), |p| format!(" in {p}"));
        // What makes `posts` list as many of someone's as the line says.
        let only = prefix.map_or(String::new(), |p| format!(" {p}"));
        let _ = writeln!(out, "People who have posted{place}, by first post:\n");
        rows(&mut out, found);
        let _ = writeln!(
            out,
            "\n{}, {} in {}. `kremvax posts{only} --by NAME` lists someone's posts.",
            persons(found.people.len()),
            plural(found.posts(), "post"),
            plural(found.groups(), "group"),
        );
        if found.people.iter().any(|p| p.muted) {
            out.push_str("m is someone you muted, or who wrote only in threads you muted.\n");
        }
        for line in legend(found.people.iter().map(|p| &p.author)) {
            let _ = writeln!(out, "{line}");
        }
    }
    left_out(&mut out, found);
    out.push_str(
        "This counts the posts on this computer. There may be more you haven't fetched.\n",
    );
    out
}

/// A line for each person.
fn rows(out: &mut String, found: &PeopleList) {
    let people = &found.people;
    let names: Vec<String> = people.iter().map(|p| author_name(&p.author)).collect();
    let name_width = names.iter().map(|n| n.width()).max().unwrap_or(0).max(4);
    let n_width = people.len().to_string().len().max(2);
    let _ = writeln!(
        out,
        " {:>n_width$}  {:name_width$}  {:10}  {:10}  POSTS",
        "#", "NAME", "FIRST", "LATEST"
    );
    for (n, (p, name)) in people.iter().zip(&names).enumerate() {
        let _ = writeln!(
            out,
            "{}{:>n_width$}  {name}{:pad$}  {:10}  {:10}  {:>5}",
            if p.muted { 'm' } else { ' ' },
            n + 1,
            "",
            utc_date(p.first_post_at),
            utc_date(p.last_post_at),
            p.posts,
            pad = name_width - name.width(),
        );
    }
}

/// How many people are not in the list, and why.
fn left_out(out: &mut String, found: &PeopleList) {
    let mut parts = Vec::new();
    if found.unknown > 0 {
        parts.push(format!(
            "{} you don't know, whose posts your reading mode ({}) hides",
            persons(found.unknown),
            found.mode
        ));
    }
    if found.muted > 0 {
        parts.push(format!(
            "{} you muted, or who wrote only in threads you muted (--all lists them)",
            persons(found.muted)
        ));
    }
    if found.deleted > 0 {
        parts.push(format!(
            "{} who deleted all they wrote",
            persons(found.deleted)
        ));
    }
    if !parts.is_empty() {
        let _ = writeln!(out, "Not listed: {}.", parts.join(", and "));
    }
}

#[cfg(test)]
mod tests {
    use kremvax_client::nostr_sdk::prelude::Keys;
    use kremvax_client::{Author, ListedPerson, ReadingMode, Timestamp};

    use super::*;

    const DAY: u64 = 24 * 60 * 60;
    const STORED_HERE: &str =
        "This counts the posts on this computer. There may be more you haven't fetched.\n";

    fn group(name: &str) -> GroupName {
        GroupName::parse(name).unwrap()
    }

    /// Someone who posted from the `first` to the `last` day on.
    fn person(name: &str, posts: usize, first: u64, last: u64, groups: &[&str]) -> ListedPerson {
        let at = |day: u64| Timestamp::from(1_765_000_000 + day * DAY);
        ListedPerson {
            author: Author {
                name: name.to_string(),
                ..Author::new(Keys::generate().public_key(), None)
            },
            posts,
            first_post_at: at(first),
            last_post_at: at(last),
            groups: groups.iter().map(|name| group(name)).collect(),
            muted: false,
        }
    }

    fn list(people: Vec<ListedPerson>) -> PeopleList {
        PeopleList {
            people,
            muted: 0,
            unknown: 0,
            deleted: 0,
            mode: ReadingMode::Everyone,
        }
    }

    #[test]
    fn a_line_says_who_since_when_and_how_much() {
        let mut people = vec![
            person("rms", 12, 0, 26, &["comp.lang.lisp", "test.kremvax"]),
            person("日本語", 1, 2, 2, &["test.kremvax"]),
            person("Deals Daily", 1804, 3, 9, &["comp.lang.awk"]),
        ];
        people[0].author.trusted = true;
        people[2].muted = true;
        assert_eq!(
            render(&list(people), None),
            format!(
                "People who have posted, by first post:\n\
                 \n  \
                 #  NAME         FIRST       LATEST      POSTS\n  \
                 1  rms ✓        2025-12-06  2026-01-01     12\n  \
                 2  日本語       2025-12-08  2025-12-08      1\n\
                 m 3  Deals Daily  2025-12-09  2025-12-15   1804\n\
                 \n\
                 3 people, 1817 posts in 3 groups. `kremvax posts --by NAME` lists someone's \
                 posts.\n\
                 m is someone you muted, or who wrote only in threads you muted.\n\
                 ✓ marks people you trust.\n\
                 {STORED_HERE}"
            )
        );
    }

    #[test]
    fn numbers_stay_in_their_column() {
        let people = (0..120).map(|n| person("rms", 1, n, n, &["test.kremvax"]));
        let out = render(&list(people.collect()), None);
        let lines: Vec<&str> = out.lines().skip(2).take(121).collect();
        assert!(lines[0].starts_with("   #  NAME"), "{out}");
        assert!(lines[1].starts_with("   1  rms "), "{out}");
        assert!(lines[120].starts_with(" 120  rms "), "{out}");
        assert!(lines.iter().all(|l| l.len() == lines[0].len()), "{out}");
    }

    #[test]
    fn it_says_where_it_looked_and_who_is_left_out() {
        let comp = group("comp");
        let one = list(vec![person("rms", 1, 0, 0, &["comp.lang.lisp"])]);
        let said = render(&one, Some(&comp));
        assert!(
            said.starts_with("People who have posted in comp, by first post:\n\n"),
            "{said}"
        );
        let total = "\n1 person, 1 post in 1 group. `kremvax posts comp --by NAME` lists ";
        assert!(said.contains(total), "{said}");
        assert!(!said.contains("Not listed"), "{said}");

        let none = list(Vec::new());
        assert_eq!(
            render(&none, None),
            format!("No posts in any group are stored here.\n{STORED_HERE}")
        );
        // Also when nobody else is there to list.
        let hidden = PeopleList {
            muted: 1,
            unknown: 2,
            deleted: 1,
            mode: ReadingMode::Trusted,
            ..none
        };
        assert_eq!(
            render(&hidden, Some(&comp)),
            format!(
                "Nobody to list.\n\
                 Not listed: 2 people you don't know, whose posts your reading mode (trusted) \
                 hides, and 1 person you muted, or who wrote only in threads you muted (--all \
                 lists them), and 1 person who deleted all they wrote.\n\
                 {STORED_HERE}"
            )
        );
    }
}
