//! Building and reading likes (NIP-25 reactions, `docs/likes.md`).

use nostr::prelude::*;

use crate::group::GroupName;
use crate::post::group_index_tags;

/// Build a like of `post`: a kind 7 reaction whose content is `+` (spec
/// section 4.7).
///
/// `group` is the group the post is in, for the like's index tags. Without
/// it the like has none, as those of other clients and of Kremvax up to
/// alpha.27.
/// `relay_hint` names a relay where the post was seen.
pub fn like(post: &Event, group: Option<&GroupName>, relay_hint: Option<&str>) -> EventBuilder {
    let hint = relay_hint.unwrap_or("");
    let (id, author) = (post.id.to_hex(), post.pubkey.to_hex());
    let kind = post.kind.as_u16().to_string();
    let tag = |values: &[&str]| Tag::parse(values.iter().copied()).expect("tag has a value");
    EventBuilder::new(Kind::Reaction, "+")
        .tags([
            tag(&["e", &id, hint, &author]),
            tag(&["p", &author, hint]),
            tag(&["k", &kind]),
        ])
        .tags(group.map(group_index_tags).unwrap_or_default())
}

/// The event a reaction is to: its last `e` tag, since NIP-25 has a client
/// that writes several put the target last. `None` if `event` is not a
/// reaction, or names nothing.
pub fn reaction_target(event: &Event) -> Option<EventId> {
    if event.kind != Kind::Reaction {
        return None;
    }
    event
        .tags
        .iter()
        .rfind(|t| t.kind() == "e")
        .and_then(|t| t.content())
        .and_then(|id| EventId::from_hex(id).ok())
}

/// The event that `event` likes. NIP-25 calls a reaction a like when its
/// content is `+` or empty; `-` is a dislike, and an emoji is neither, even
/// ❤️ or 👍.
pub fn liked(event: &Event) -> Option<EventId> {
    matches!(event.content.as_str(), "+" | "")
        .then(|| reaction_target(event))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{index_group, thread};

    fn lisp() -> GroupName {
        GroupName::parse("comp.lang.lisp").unwrap()
    }

    fn post(keys: &Keys) -> Event {
        thread(&lisp(), "Macros", "Macros?").finalize(keys).unwrap()
    }

    fn reaction(content: &str, targets: &[EventId]) -> Event {
        let tags = targets
            .iter()
            .map(|id| Tag::parse(["e", &id.to_hex()]).unwrap());
        EventBuilder::new(Kind::Reaction, content)
            .tags(tags)
            .finalize(&Keys::generate())
            .unwrap()
    }

    #[test]
    fn a_like_names_the_post_its_author_its_kind_and_its_group() {
        let author = Keys::generate();
        let post = post(&author);
        let (id, pk) = (post.id.to_hex(), author.public_key().to_hex());
        let about_the_post = [
            vec!["e", &id, "", &pk],
            vec!["p", &pk, ""],
            vec!["k", "1111"],
        ];
        let about_its_group = [
            vec!["t", "comp"],
            vec!["t", "comp.lang"],
            vec!["t", "comp.lang.lisp"],
        ];
        let lisp = lisp();
        for (group, group_tags) in [(Some(&lisp), &about_its_group[..]), (None, &[])] {
            let like = like(&post, group, None)
                .finalize(&Keys::generate())
                .unwrap();
            assert_eq!(like.kind.as_u16(), 7);
            assert_eq!(like.content, "+");
            let tags: Vec<Vec<String>> = like.tags.iter().map(|t| t.clone().to_vec()).collect();
            assert_eq!(tags, [&about_the_post[..], group_tags].concat());
            assert_eq!(liked(&like), Some(post.id));
            assert_eq!(index_group(&like).as_ref(), group);
        }
    }

    #[test]
    fn only_plus_and_empty_reactions_are_likes() {
        let post = post(&Keys::generate());
        for content in ["+", ""] {
            assert_eq!(liked(&reaction(content, &[post.id])), Some(post.id));
        }
        for content in ["-", "❤️", "👍", ":soapbox:", "++"] {
            let r = reaction(content, &[post.id]);
            assert_eq!(liked(&r), None, "{content}");
            assert_eq!(reaction_target(&r), Some(post.id), "{content}");
        }
    }

    #[test]
    fn the_last_e_tag_is_the_target() {
        let keys = Keys::generate();
        let (root, answer) = (post(&keys), post(&Keys::generate()));
        let r = reaction("+", &[root.id, answer.id]);
        assert_eq!(liked(&r), Some(answer.id));
        assert_eq!(liked(&reaction("+", &[])), None);
        // A post is not a reaction, whatever it says.
        assert_eq!(reaction_target(&root), None);
    }
}
