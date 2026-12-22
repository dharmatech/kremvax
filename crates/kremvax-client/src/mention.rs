//! Writing mentions (spec section 4.4, issue #7).
//!
//! When the user posts, each `@word` outside code and quotes is looked up
//! among the people they trust, directly or through others, by display
//! name or name without regard to case. The nearest wins: someone trusted
//! directly before someone trusted through others. One match turns the
//! word into a `nostr:npub1…` link. More than one at the same distance
//! stops the post, so that the wrong person isn't told. None leaves the
//! word as text, and the caller says so. A key typed or pasted, `npub1…`
//! or `@npub1…`, becomes a link too, whoever it is: that is how to mention
//! someone the user doesn't trust.
//!
//! Everyone mentioned outside quotes, by link or by name, is tagged with
//! `p`, as NIP-22 asks, which is what lets them find the post. A mention
//! inside a quote keeps its link and gets no tag: quoting a post doesn't
//! tell the people it mentions a second time.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::compose::DraftError;
use crate::error::Result;
use crate::text::{self, Named};
use crate::view::{self, Author};

/// A body with its mentions written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    /// The body, with each `@word` that named someone, and each key, made a
    /// `nostr:npub1…` link.
    pub body: String,
    /// The people mentioned outside quotes, in order, each once, leaving
    /// out the user: whom to tag with `p`.
    pub mentioned: Vec<PublicKey>,
    /// The `@word`s that named nobody the user trusts, left as text, each
    /// once, as typed.
    pub unmatched: Vec<String>,
}

impl Kremvax {
    /// Write the mentions in `body`. Fails with
    /// [`DraftError::AmbiguousMention`] when an `@word` names more than one
    /// person the user trusts at the same distance.
    pub(crate) async fn write_mentions(&self, body: &str) -> Result<Written> {
        let names = text::names(body);
        let words: HashSet<String> = names
            .iter()
            .filter(|n| !n.quoted)
            .filter_map(|n| match &n.what {
                Named::At(word) => Some(view::fold_name(word)),
                _ => None,
            })
            .collect();
        let found = if words.is_empty() {
            HashMap::new()
        } else {
            self.trusted_by_name(&words).await?
        };

        let me = self.public_key();
        let mut out = String::with_capacity(body.len());
        let mut at = 0;
        let mut mentioned: Vec<PublicKey> = Vec::new();
        let mut unmatched: Vec<String> = Vec::new();
        for name in names.iter().filter(|n| !n.quoted) {
            let pubkey = match &name.what {
                Named::Link(pubkey) => {
                    if *pubkey != me && !mentioned.contains(pubkey) {
                        mentioned.push(*pubkey);
                    }
                    continue;
                }
                Named::Key(pubkey) => *pubkey,
                Named::At(word) => match found.get(&view::fold_name(word)).map(Vec::as_slice) {
                    Some([one]) => *one,
                    Some(many) if !many.is_empty() => {
                        return Err(self.ambiguous(word, many).await?.into());
                    }
                    _ => {
                        if !unmatched.contains(word) {
                            unmatched.push(word.clone());
                        }
                        continue;
                    }
                },
            };
            out.push_str(&body[at..name.range.start]);
            out.push_str(&text::mention_url(&pubkey));
            at = name.range.end;
            if pubkey != me && !mentioned.contains(&pubkey) {
                mentioned.push(pubkey);
            }
        }
        out.push_str(&body[at..]);
        Ok(Written {
            body: out,
            mentioned,
            unmatched,
        })
    }

    /// For each of `words` (folded), the people the user trusts who go by
    /// it, at the nearest distance any of them is. Words nobody goes by
    /// are left out.
    async fn trusted_by_name(
        &self,
        words: &HashSet<String>,
    ) -> Result<HashMap<String, Vec<PublicKey>>> {
        let web = self.trust_web().await?;
        let people = web.people();
        let profiles = self.store.profiles(people).await?;
        let mut found: HashMap<String, (usize, Vec<PublicKey>)> = HashMap::new();
        // Nearest first, so the first match of a word sets its distance.
        for pk in people {
            let (Some(profile), Some(hops)) = (profiles.get(pk), web.hops(pk)) else {
                continue;
            };
            for name in view::folded_names(profile) {
                if !words.contains(&name) {
                    continue;
                }
                let (nearest, who) = found.entry(name).or_insert((hops, Vec::new()));
                if hops == *nearest && !who.contains(pk) {
                    who.push(*pk);
                }
            }
        }
        Ok(found.into_iter().map(|(w, (_, who))| (w, who)).collect())
    }

    /// The error for an `@word` that names each of `people`.
    async fn ambiguous(&self, word: &str, people: &[PublicKey]) -> Result<DraftError> {
        let authors = self.authors(people.iter().copied()).await?;
        let people = people
            .iter()
            .map(|pk| {
                let a = &authors[pk];
                match a.trust_path() {
                    Some(path) => {
                        format!("{} ({}, trusted via {path})", a.name, view::short_npub(pk))
                    }
                    None => format!("{} ({})", a.name, view::short_npub(pk)),
                }
            })
            .collect();
        Ok(DraftError::AmbiguousMention {
            word: word.to_string(),
            people,
        })
    }
}

/// Someone the user can mention by name: a person they trust, directly or
/// through others, whose profile gives a name.
#[derive(Debug, Clone)]
pub struct Mentionable {
    pub author: Author,
    /// Their display name and name, folded.
    names: Vec<String>,
}

impl Mentionable {
    /// `author`, who goes by `names`.
    pub fn new<'a>(author: Author, names: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            author,
            names: names.into_iter().map(view::fold_name).collect(),
        }
    }

    /// Whether `typed`, what the user has typed after an `@`, starts one
    /// of this person's names or a word of one, without regard to case.
    pub fn matches(&self, typed: &str) -> bool {
        let typed = view::fold_name(typed);
        self.names.iter().any(|name| {
            let mut in_word = false;
            name.char_indices().any(|(at, c)| {
                let starts_word = c.is_alphanumeric() && !in_word;
                in_word = c.is_alphanumeric();
                (at == 0 || starts_word) && name[at..].starts_with(&typed)
            })
        })
    }
}

impl Kremvax {
    /// Everyone the user can mention by name, nearest first: what to
    /// complete an `@word` from.
    pub async fn mentionable(&self) -> Result<Vec<Mentionable>> {
        let web = self.trust_web().await?;
        let profiles = self.store.profiles(web.people()).await?;
        let mut authors = self
            .authors_with(&web, web.people().iter().copied())
            .await?;
        Ok(web
            .people()
            .iter()
            .filter_map(|pk| {
                let names = view::folded_names(profiles.get(pk)?);
                let author = authors.remove(pk)?;
                (!names.is_empty()).then_some(Mentionable { author, names })
            })
            .collect())
    }
}

/// The `@word` being typed in `body` with the caret at byte `caret`, for
/// completing it: where it is, `@` included, and the letters between the
/// `@` and the caret. `None` when the caret isn't after at least one
/// letter of an `@word`, and in code, quotes and email addresses, where
/// an `@word` mentions nobody.
pub fn typing(body: &str, caret: usize) -> Option<(Range<usize>, &str)> {
    let start = body.get(..caret)?.rfind('@')?;
    let typed = &body[start + 1..caret];
    if typed.is_empty() {
        return None;
    }
    let word_at_start = |body: &str| {
        text::names(body)
            .into_iter()
            .find(|n| n.range.start == start && !n.quoted && matches!(n.what, Named::At(_)))
            .map(|n| n.range)
    };
    let range = word_at_start(body).filter(|r| caret <= r.end)?;
    // In inline code whose closing backtick isn't typed yet, closing it
    // here makes the word code. Anywhere else one more backtick is text.
    let (before, after) = body.split_at(range.end);
    word_at_start(&format!("{before}`{after}"))?;
    Some((range, typed))
}

#[cfg(test)]
mod tests {
    use super::{Mentionable, typing};
    use crate::view::Author;
    use nostr_sdk::prelude::Keys;

    #[test]
    fn letters_match_the_start_of_a_name_or_of_a_word_of_it() {
        let author = Author::new(Keys::generate().public_key(), None);
        let person = Mentionable::new(author, ["Karen Spärck-Jones", "ksj"]);
        for typed in ["k", "KAREN", "spä", "SPÄRCK", "jon", "spärck-j", "ksj"] {
            assert!(person.matches(typed), "{typed}");
        }
        for typed in ["aren", "karens", "sj", "x"] {
            assert!(!person.matches(typed), "{typed}");
        }
    }

    /// [`typing`] with the caret at `|`: the word, and what is typed of it.
    fn at_caret(marked: &str) -> Option<(String, String)> {
        let caret = marked.find('|').expect("a caret");
        let body = marked.replacen('|', "", 1);
        typing(&body, caret).map(|(range, typed)| (body[range].to_string(), typed.to_string()))
    }

    #[test]
    fn a_word_being_typed_is_found_after_its_first_letter() {
        let found = |word: &str, typed: &str| Some((word.to_string(), typed.to_string()));
        assert_eq!(at_caret("Hi @|"), None);
        assert_eq!(at_caret("Hi @|nooga"), None);
        assert_eq!(at_caret("Hi @n|"), found("@n", "n"));
        assert_eq!(at_caret("Hi @no|oga, you"), found("@nooga", "no"));
        assert_eq!(at_caret("Hi @nooga|, you"), found("@nooga", "nooga"));
        assert_eq!(at_caret("Hi @nooga,| you"), None);
        assert_eq!(at_caret("Hi @nooga |"), None);
        assert_eq!(at_caret("@kay and @é|"), found("@é", "é"));
    }

    #[test]
    fn nothing_is_being_typed_where_a_name_mentions_nobody() {
        assert_eq!(at_caret("mail me@k|"), None);
        assert_eq!(at_caret("> quoted @k|"), None);
        assert_eq!(at_caret("`@k|`"), None);
        assert_eq!(at_caret("```\n@k|\n```"), None);
        // Code still being typed.
        assert_eq!(at_caret("see `@k|"), None);
        assert_eq!(at_caret("```\n@k|"), None);
        // Code before or after the word, but not around it.
        assert!(at_caret("`code` and @k|").is_some());
        assert!(at_caret("@k| and `code`").is_some());
    }
}
