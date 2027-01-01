//! Building and reading threads and replies (spec sections 4 and 5).

use nostr::prelude::*;

use crate::group::GroupName;

/// Longest subject line shown when a thread has no `subject` tag.
pub const SUBJECT_FALLBACK_LEN: usize = 80;

/// What a kind 1111 event means in a Kremvax discussion (spec section 5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Post {
    /// Starts a discussion in `group`.
    Thread { group: GroupName },
    /// Answers `parent` within the thread whose first post is `thread`.
    Reply { thread: EventId, parent: EventId },
    /// A reply written in strict NIP-22 style: the group is its root scope,
    /// so it names only its parent. Its thread is found by following parents.
    LooseReply { group: GroupName, parent: EventId },
}

/// Why a reply could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyError {
    /// The event given as the thread's first post is not a thread.
    NotAThread,
}

impl std::fmt::Display for ReplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAThread => write!(f, "the given thread event is not a Kremvax thread"),
        }
    }
}

impl std::error::Error for ReplyError {}

fn tag<const N: usize>(values: [&str; N]) -> Tag {
    Tag::parse(values).expect("tag has at least one value")
}

/// The `t` tags of whatever is in `group`, or about a post there: one for
/// the group and one for each name above it (spec section 4.3).
/// [`index_group`](crate::index_group) reads them.
pub fn group_index_tags(group: &GroupName) -> Vec<Tag> {
    group
        .lineage()
        .iter()
        .map(|g| tag(["t", g.as_str()]))
        .collect()
}

/// Build a new thread in `group` (spec section 4.1).
pub fn thread(group: &GroupName, subject: &str, body: &str) -> EventBuilder {
    let id = group.identifier();
    let mut tags = vec![
        tag(["I", &id]),
        tag(["K", "#"]),
        tag(["i", &id]),
        tag(["k", "#"]),
    ];
    let subject = subject.trim();
    if !subject.is_empty() {
        tags.push(tag(["subject", subject]));
    }
    tags.extend(group_index_tags(group));
    EventBuilder::new(Kind::Comment, body).tags(tags)
}

/// Build a reply to `parent` in the thread started by `thread`
/// (spec section 4.2). `parent` may be the thread itself.
///
/// The subject is copied from the parent unless `subject` overrides it.
/// `relay_hint` names a relay where the thread and parent were seen.
pub fn reply(
    thread: &Event,
    parent: &Event,
    body: &str,
    subject: Option<&str>,
    relay_hint: Option<&str>,
) -> Result<EventBuilder, ReplyError> {
    let Some(Post::Thread { group }) = classify(thread) else {
        return Err(ReplyError::NotAThread);
    };
    let hint = relay_hint.unwrap_or("");
    let thread_id = thread.id.to_hex();
    let thread_author = thread.pubkey.to_hex();
    let parent_id = parent.id.to_hex();
    let parent_author = parent.pubkey.to_hex();

    let mut tags = vec![
        tag(["E", &thread_id, hint, &thread_author]),
        tag(["K", "1111"]),
        tag(["P", &thread_author, hint]),
        tag(["e", &parent_id, hint, &parent_author]),
        tag(["k", "1111"]),
        tag(["p", &parent_author, hint]),
    ];

    let subject = subject
        .map(str::to_string)
        .or_else(|| subject_tag(parent).map(str::to_string))
        .or_else(|| subject_tag(thread).map(str::to_string));
    if let Some(s) = subject.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tags.push(tag(["subject", s]));
    }

    // Copy the thread's `t` tags exactly. A thread from another client may
    // have none, in which case derive them from its group.
    let thread_t: Vec<Tag> = thread
        .tags
        .iter()
        .filter(|t| t.kind() == "t")
        .cloned()
        .collect();
    if thread_t.is_empty() {
        tags.extend(group_index_tags(&group));
    } else {
        tags.extend(thread_t);
    }

    Ok(EventBuilder::new(Kind::Comment, body).tags(tags))
}

fn first_value<'a>(event: &'a Event, name: &str) -> Option<&'a str> {
    event
        .tags
        .iter()
        .find(|t| t.kind() == name)
        .and_then(|t| t.content())
}

fn first_event_id(event: &Event, name: &str) -> Option<EventId> {
    first_value(event, name).and_then(|v| EventId::from_hex(v).ok())
}

fn first_group(event: &Event) -> Option<GroupName> {
    event
        .tags
        .iter()
        .filter(|t| t.kind() == "I")
        .find_map(|t| t.content().and_then(GroupName::from_identifier))
}

/// Whether the event's `K` tag names an event kind other than 1111. Other
/// values of `K`, such as `#` for a hashtag, are not event kinds.
fn root_is_other_kind(event: &Event) -> bool {
    first_value(event, "K")
        .and_then(|k| k.parse::<u16>().ok())
        .is_some_and(|k| k != Kind::Comment.as_u16())
}

/// Classify a kind 1111 event (spec section 5.2). Returns `None` for
/// anything that is not part of a Kremvax discussion.
pub fn classify(event: &Event) -> Option<Post> {
    if event.kind != Kind::Comment {
        return None;
    }
    let root = first_event_id(event, "E");
    let parent = first_event_id(event, "e");
    match (root, parent) {
        // A comment on a note, an article or any other kind of event: its
        // root is not a thread, which is always kind 1111.
        (Some(_), _) if root_is_other_kind(event) => None,
        (Some(thread), parent) => Some(Post::Reply {
            thread,
            parent: parent.unwrap_or(thread),
        }),
        (None, Some(parent)) => first_group(event).map(|group| Post::LooseReply { group, parent }),
        (None, None) => {
            let has_event_root = event
                .tags
                .iter()
                .any(|t| t.kind() == "E" || t.kind() == "e");
            if has_event_root {
                // Malformed ids in E or e tags.
                return None;
            }
            first_group(event).map(|group| Post::Thread { group })
        }
    }
}

/// The event's `subject` tag, if any.
pub fn subject_tag(event: &Event) -> Option<&str> {
    first_value(event, "subject")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// The subject to show for a thread (spec section 5.5): its `subject` tag,
/// or else the first line of its body cut to 80 characters.
pub fn display_subject(event: &Event) -> String {
    if let Some(s) = subject_tag(event) {
        return s.to_string();
    }
    let first_line = event.content.lines().map(str::trim).find(|l| !l.is_empty());
    let line = first_line.unwrap_or("(no subject)");
    let mut out: String = line.chars().take(SUBJECT_FALLBACK_LEN).collect();
    if line.chars().count() > SUBJECT_FALLBACK_LEN {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag_values(event: &Event) -> Vec<Vec<String>> {
        event.tags.iter().map(|t| t.as_slice().to_vec()).collect()
    }

    fn lisp() -> GroupName {
        GroupName::parse("comp.lang.lisp").unwrap()
    }

    #[test]
    fn thread_has_exactly_the_spec_tags() {
        let keys = Keys::generate();
        let ev = thread(&lisp(), "Macros vs. functions", "Body")
            .finalize(&keys)
            .unwrap();
        assert_eq!(ev.kind, Kind::Comment);
        assert_eq!(
            tag_values(&ev),
            vec![
                vec!["I", "#comp.lang.lisp"],
                vec!["K", "#"],
                vec!["i", "#comp.lang.lisp"],
                vec!["k", "#"],
                vec!["subject", "Macros vs. functions"],
                vec!["t", "comp"],
                vec!["t", "comp.lang"],
                vec!["t", "comp.lang.lisp"],
            ]
        );
        assert_eq!(classify(&ev), Some(Post::Thread { group: lisp() }));
    }

    #[test]
    fn reply_has_exactly_the_spec_tags() {
        let alice = Keys::generate();
        let bob = Keys::generate();
        let root = thread(&lisp(), "Macros", "Root").finalize(&alice).unwrap();
        let first = reply(&root, &root, "First", None, None)
            .unwrap()
            .finalize(&bob)
            .unwrap();
        let second = reply(&root, &first, "Second", None, Some("wss://relay.example"))
            .unwrap()
            .finalize(&alice)
            .unwrap();

        let (r, a, b) = (
            root.id.to_hex(),
            alice.public_key().to_hex(),
            bob.public_key().to_hex(),
        );
        let f = first.id.to_hex();
        let hint = "wss://relay.example";
        assert_eq!(
            tag_values(&second),
            vec![
                vec!["E", &r, hint, &a],
                vec!["K", "1111"],
                vec!["P", &a, hint],
                vec!["e", &f, hint, &b],
                vec!["k", "1111"],
                vec!["p", &b, hint],
                vec!["subject", "Macros"],
                vec!["t", "comp"],
                vec!["t", "comp.lang"],
                vec!["t", "comp.lang.lisp"],
            ]
        );
        assert_eq!(
            classify(&first),
            Some(Post::Reply {
                thread: root.id,
                parent: root.id
            })
        );
        assert_eq!(
            classify(&second),
            Some(Post::Reply {
                thread: root.id,
                parent: first.id
            })
        );
    }

    #[test]
    fn reply_subject_can_drift() {
        let keys = Keys::generate();
        let root = thread(&lisp(), "Macros", "Root").finalize(&keys).unwrap();
        let drift = reply(&root, &root, "x", Some("Hygiene (was: Macros)"), None)
            .unwrap()
            .finalize(&keys)
            .unwrap();
        let next = reply(&root, &drift, "y", None, None)
            .unwrap()
            .finalize(&keys)
            .unwrap();
        assert_eq!(subject_tag(&next), Some("Hygiene (was: Macros)"));
    }

    #[test]
    fn reply_to_foreign_thread_derives_index_tags() {
        // A thread from a client that writes only the I tag.
        let keys = Keys::generate();
        let foreign = EventBuilder::new(Kind::Comment, "hi")
            .tag(Tag::parse(["I", "#comp.lang.lisp"]).unwrap())
            .finalize(&keys)
            .unwrap();
        let r = reply(&foreign, &foreign, "yo", None, None)
            .unwrap()
            .finalize(&keys)
            .unwrap();
        let t: Vec<_> = r
            .tags
            .iter()
            .filter(|t| t.kind() == "t")
            .filter_map(|t| t.content())
            .collect();
        assert_eq!(t, ["comp", "comp.lang", "comp.lang.lisp"]);
    }

    #[test]
    fn reply_requires_a_thread() {
        let keys = Keys::generate();
        let note = EventBuilder::new(Kind::TextNote, "hi")
            .finalize(&keys)
            .unwrap();
        assert_eq!(
            reply(&note, &note, "x", None, None).err(),
            Some(ReplyError::NotAThread)
        );
    }

    #[test]
    fn classifies_strict_nip22_reply_as_loose() {
        let keys = Keys::generate();
        let root = thread(&lisp(), "s", "Root").finalize(&keys).unwrap();
        let loose = EventBuilder::new(Kind::Comment, "strict style")
            .tags([
                Tag::parse(["I", "#comp.lang.lisp"]).unwrap(),
                Tag::parse(["K", "#"]).unwrap(),
                Tag::parse(["e", &root.id.to_hex()]).unwrap(),
                Tag::parse(["k", "1111"]).unwrap(),
            ])
            .finalize(&keys)
            .unwrap();
        assert_eq!(
            classify(&loose),
            Some(Post::LooseReply {
                group: lisp(),
                parent: root.id
            })
        );
    }

    #[test]
    fn ignores_other_events() {
        let keys = Keys::generate();
        let note = EventBuilder::new(Kind::TextNote, "hi")
            .finalize(&keys)
            .unwrap();
        assert_eq!(classify(&note), None);
        let blog_comment = EventBuilder::new(Kind::Comment, "nice")
            .tag(Tag::parse(["I", "https://example.com/post"]).unwrap())
            .finalize(&keys)
            .unwrap();
        assert_eq!(classify(&blog_comment), None);
        let bad_id = EventBuilder::new(Kind::Comment, "x")
            .tags([
                Tag::parse(["I", "#comp"]).unwrap(),
                Tag::parse(["e", "not-hex"]).unwrap(),
            ])
            .finalize(&keys)
            .unwrap();
        assert_eq!(classify(&bad_id), None);
    }

    #[test]
    fn ignores_comments_on_other_kinds_of_event() {
        // A NIP-22 comment on a note that uses a hashtag Kremvax also uses
        // for a group: common on public relays.
        let keys = Keys::generate();
        let note = EventBuilder::new(Kind::TextNote, "gm #nostr")
            .finalize(&keys)
            .unwrap();
        let on_note = |k: &str| {
            EventBuilder::new(Kind::Comment, "nice")
                .tags([
                    Tag::parse(["E", &note.id.to_hex()]).unwrap(),
                    Tag::parse(["K", k]).unwrap(),
                    Tag::parse(["e", &note.id.to_hex()]).unwrap(),
                    Tag::parse(["k", k]).unwrap(),
                    Tag::parse(["t", "nostr"]).unwrap(),
                ])
                .finalize(&keys)
                .unwrap()
        };
        assert_eq!(classify(&on_note("1")), None);
        assert_eq!(classify(&on_note("30023")), None);
        // A reply in a thread names kind 1111, or nothing.
        assert!(matches!(
            classify(&on_note("1111")),
            Some(Post::Reply { .. })
        ));
        let root = thread(&lisp(), "s", "Root").finalize(&keys).unwrap();
        let bare = EventBuilder::new(Kind::Comment, "no K tag")
            .tag(Tag::parse(["E", &root.id.to_hex()]).unwrap())
            .finalize(&keys)
            .unwrap();
        assert!(matches!(classify(&bare), Some(Post::Reply { .. })));
    }

    #[test]
    fn display_subject_falls_back_to_first_line() {
        let keys = Keys::generate();
        let ev = EventBuilder::new(Kind::Comment, "\n  First line here\nsecond")
            .finalize(&keys)
            .unwrap();
        assert_eq!(display_subject(&ev), "First line here");
        let long = EventBuilder::new(Kind::Comment, "x".repeat(100))
            .finalize(&keys)
            .unwrap();
        assert_eq!(display_subject(&long).chars().count(), 81);
    }
}
