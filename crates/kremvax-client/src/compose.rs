//! Drafts written as plain text: a few header lines, a blank line, then
//! the body. This is the format `kremvax post` and `kremvax reply` open in
//! an editor.
//!
//! ```text
//! Group: comp.lang.lisp
//! Subject: Macros vs. functions for DSLs
//!
//! Do you reach for macros or plain functions?
//! ```

use std::fmt;

use kremvax_core::GroupName;

/// Longest subject Kremvax writes (spec section 4.1: under 80 characters).
pub const MAX_SUBJECT_CHARS: usize = 80;

/// A parsed draft. Which fields are required depends on whether it starts
/// a thread or answers a post; see [`crate::Kremvax::post_thread`] and
/// [`crate::Kremvax::post_reply`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    /// The `Group:` header, as written.
    pub group: Option<String>,
    /// The `Subject:` header, trimmed.
    pub subject: Option<String>,
    /// Everything after the first blank line, without leading blank lines
    /// or trailing whitespace.
    pub body: String,
}

/// Why a draft cannot be posted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftError {
    /// A line in the header block is not `Name: value`.
    NotAHeader {
        line: usize,
        text: String,
    },
    /// A header Kremvax does not know.
    UnknownHeader(String),
    /// The same header twice.
    DuplicateHeader(String),
    /// A reply cannot choose its group.
    GroupInReply,
    MissingGroup,
    /// A new thread in a top-level name, such as `emacs`.
    TopLevelGroup(GroupName),
    EmptySubject,
    SubjectTooLong(usize),
    EmptyBody,
    /// An `@word` names more than one person the user trusts, as the
    /// nearest of them: each described by name, short npub and how trust
    /// reaches them.
    AmbiguousMention {
        word: String,
        people: Vec<String>,
    },
}

impl fmt::Display for DraftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAHeader { line, text } => write!(
                f,
                "line {line} ({text:?}) is not a header; leave one blank line between the headers and the body"
            ),
            Self::UnknownHeader(h) => {
                write!(f, "unknown header {h:?}; only Group and Subject are used")
            }
            Self::DuplicateHeader(h) => write!(f, "the {h} header appears twice"),
            Self::GroupInReply => write!(
                f,
                "a reply goes to the group of its thread; remove the Group header"
            ),
            Self::MissingGroup => write!(f, "a new thread needs a Group header"),
            Self::TopLevelGroup(group) => write!(
                f,
                "{:?} is a top-level name, which is only a heading in Kremvax; start the \
                 thread in a group under one, such as comp.editors.emacs",
                group.as_str()
            ),
            Self::EmptySubject => write!(f, "a new thread needs a subject"),
            Self::SubjectTooLong(n) => write!(
                f,
                "the subject is {n} characters long; keep it under {MAX_SUBJECT_CHARS}"
            ),
            Self::EmptyBody => write!(f, "the body is empty"),
            Self::AmbiguousMention { word, people } => write!(
                f,
                "@{word} could mean {} people you trust: {}. Paste the npub of the one you \
                 mean instead of @{word}",
                people.len(),
                people.join("; ")
            ),
        }
    }
}

impl std::error::Error for DraftError {}

/// A template for a new thread.
pub fn thread_template(group: Option<&str>) -> String {
    format!("Group: {}\nSubject: \n\n", group.unwrap_or(""))
}

/// A template for a reply, quoting the post being answered.
pub fn reply_template(subject: &str, author: &str, parent_body: &str) -> String {
    reply_text(subject, &quote(author, parent_body))
}

/// A reply draft with its `Subject:` header and a body that has been
/// started already, such as with [`quote`].
pub fn reply_text(subject: &str, body: &str) -> String {
    format!("Subject: {subject}\n\n{body}")
}

/// `AUTHOR wrote:`, then `parent_body` with each line starting with `>`,
/// then a blank line for the answer.
pub fn quote(author: &str, parent_body: &str) -> String {
    let mut out = format!("{author} wrote:\n");
    for line in parent_body.trim_end().lines() {
        if line.is_empty() {
            out.push_str(">\n");
        } else {
            out.push_str("> ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push('\n');
    out
}

/// Parse a draft. Header names are case-insensitive.
pub fn parse(text: &str) -> Result<Draft, DraftError> {
    let mut draft = Draft::default();
    let mut lines = text.lines().enumerate();
    for (i, line) in lines.by_ref() {
        if line.trim().is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(DraftError::NotAHeader {
                line: i + 1,
                text: line.to_string(),
            });
        };
        let name = name.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
            return Err(DraftError::NotAHeader {
                line: i + 1,
                text: line.to_string(),
            });
        }
        let value = value.trim().to_string();
        let slot = match name.to_ascii_lowercase().as_str() {
            "group" => &mut draft.group,
            "subject" => &mut draft.subject,
            _ => return Err(DraftError::UnknownHeader(name.to_string())),
        };
        if slot.is_some() {
            return Err(DraftError::DuplicateHeader(name.to_string()));
        }
        *slot = Some(value);
    }
    let body: Vec<&str> = lines.map(|(_, l)| l).collect();
    draft.body = body.join("\n").trim_end().to_string();
    // Drop leading blank lines but keep the first line's indentation.
    while draft.body.starts_with('\n') {
        draft.body.remove(0);
    }
    if draft.body.trim().is_empty() {
        draft.body.clear();
    }
    Ok(draft)
}

/// Check that a new thread can go in `group`: not in a top-level name,
/// which other Nostr clients share as a hashtag (spec section 3.3).
pub fn check_group(group: &GroupName) -> Result<(), DraftError> {
    if group.is_top_level() {
        return Err(DraftError::TopLevelGroup(group.clone()));
    }
    Ok(())
}

/// Check a subject Kremvax is about to write.
pub fn check_subject(subject: &str) -> Result<(), DraftError> {
    let n = subject.chars().count();
    if n >= MAX_SUBJECT_CHARS {
        return Err(DraftError::SubjectTooLong(n));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headers_and_body() {
        let d = parse("Group: comp.lang.lisp\nsubject:  Macros \n\n\nLine one\n\n  indented\n\n")
            .unwrap();
        assert_eq!(d.group.as_deref(), Some("comp.lang.lisp"));
        assert_eq!(d.subject.as_deref(), Some("Macros"));
        assert_eq!(d.body, "Line one\n\n  indented");
    }

    #[test]
    fn body_may_contain_colons_and_header_like_lines() {
        let d = parse("Subject: x\n\nNote: this is body text.\n").unwrap();
        assert_eq!(d.body, "Note: this is body text.");
    }

    #[test]
    fn headers_only_gives_empty_body() {
        let d = parse("Subject: x\n").unwrap();
        assert_eq!(d.body, "");
        let d = parse("Subject: x\n\n   \n").unwrap();
        assert_eq!(d.body, "");
    }

    #[test]
    fn rejects_bad_headers() {
        assert_eq!(
            parse("Subject: x\nHello there\n").unwrap_err(),
            DraftError::NotAHeader {
                line: 2,
                text: "Hello there".into()
            }
        );
        assert!(matches!(
            parse("Subject: x\nSee: http://x\n").unwrap_err(),
            DraftError::UnknownHeader(_)
        ));
        assert!(matches!(
            parse("Subject: a\nSubject: b\n\nx").unwrap_err(),
            DraftError::DuplicateHeader(_)
        ));
        assert!(matches!(
            parse("Two words: x\n\nbody").unwrap_err(),
            DraftError::NotAHeader { .. }
        ));
    }

    #[test]
    fn templates_parse_back() {
        let t = parse(&thread_template(Some("comp.lang.lisp"))).unwrap();
        assert_eq!(t.group.as_deref(), Some("comp.lang.lisp"));
        assert_eq!(t.subject.as_deref(), Some(""));
        assert_eq!(t.body, "");

        let r = reply_template("Macros", "bob", "First line\n\nSecond line\n");
        assert_eq!(
            r,
            "Subject: Macros\n\nbob wrote:\n> First line\n>\n> Second line\n\n"
        );
        let r = parse(&r).unwrap();
        assert_eq!(r.subject.as_deref(), Some("Macros"));
        assert!(r.body.starts_with("bob wrote:"));
    }

    #[test]
    fn new_threads_need_a_group_with_a_dot() {
        let check = |name: &str| check_group(&GroupName::parse(name).unwrap());
        assert!(check("comp.editors.emacs").is_ok());
        assert!(check("test.kremvax").is_ok());
        let refused = check("emacs").unwrap_err().to_string();
        assert!(
            refused.starts_with("\"emacs\" is a top-level name"),
            "{refused}"
        );
        assert!(refused.ends_with("such as comp.editors.emacs"), "{refused}");
    }

    #[test]
    fn subject_length() {
        assert!(check_subject(&"x".repeat(79)).is_ok());
        assert_eq!(
            check_subject(&"x".repeat(80)),
            Err(DraftError::SubjectTooLong(80))
        );
    }
}
