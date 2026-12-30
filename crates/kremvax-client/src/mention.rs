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
//!
//! Links to other posts are written here too. A `nevent1…` or `note1…`
//! pasted without its `nostr:` gets it, and each post linked to outside
//! quotes is cited with a `q` tag, as NIP-22 says. Its author isn't told.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use nostr_sdk::prelude::*;

use crate::compose::DraftError;
use crate::error::Result;
use crate::text::{self, Named};
use crate::trust::TrustWeb;
use crate::view::{self, Author};
use crate::{Kremvax, tag};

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
    /// The posts linked to outside quotes, in order, each once, with their
    /// authors where known: what to cite with `q`.
    pub cited: Vec<(EventId, Option<PublicKey>)>,
}

impl Written {
    /// The tags that tell the people mentioned, but for `told`, who is
    /// tagged already, and that cite the posts linked to.
    pub(crate) fn tags(&self, told: Option<&PublicKey>) -> Result<Vec<Tag>> {
        let mut tags: Vec<Tag> = self
            .mentioned
            .iter()
            .filter(|pk| Some(*pk) != told)
            .map(|pk| Tag::public_key(*pk))
            .collect();
        for (id, author) in &self.cited {
            // No relay hint: the store does not record where events were
            // seen.
            let id = id.to_hex();
            let author = author.map(|pk| pk.to_hex());
            tags.push(match &author {
                Some(author) => tag(["q", &id, "", author])?,
                None => tag(["q", &id])?,
            });
        }
        Ok(tags)
    }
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
        let (out, cited) = self.write_links(&out).await?;
        Ok(Written {
            body: out,
            mentioned,
            unmatched,
            cited,
        })
    }

    /// Write the links to posts in `body`: make links of the bare ones
    /// outside quotes, and say which posts are linked to there.
    async fn write_links(&self, body: &str) -> Result<(String, Vec<(EventId, Option<PublicKey>)>)> {
        let mut out = String::with_capacity(body.len());
        let mut at = 0;
        let mut cited: Vec<(EventId, Option<PublicKey>)> = Vec::new();
        for link in text::post_refs(body).into_iter().filter(|l| !l.quoted) {
            if link.bare {
                out.push_str(&body[at..link.range.start]);
                out.push_str("nostr:");
                at = link.range.start;
            }
            if cited.iter().all(|(id, _)| *id != link.id) {
                // The post itself knows best who wrote it.
                let stored = self.store.event(&link.id).await?.map(|e| e.pubkey);
                cited.push((link.id, stored.or(link.author)));
            }
        }
        out.push_str(&body[at..]);
        Ok((out, cited))
    }

    /// For each of `words` (folded), the people the user trusts who go by
    /// it, at the nearest distance any of them is. Words nobody goes by
    /// are left out.
    async fn trusted_by_name(
        &self,
        words: &HashSet<String>,
    ) -> Result<HashMap<String, Vec<PublicKey>>> {
        let web = self.trust_web().await?;
        let profiles = self.store.profiles(web.people()).await?;
        let mut found = by_name(&web, &profiles);
        found.retain(|name, _| words.contains(name));
        Ok(found)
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

/// For each name (folded) that people the user trusts go by, who they are,
/// at the nearest distance any of them is: whom `@name` means in a post.
fn by_name(
    web: &TrustWeb,
    profiles: &HashMap<PublicKey, Metadata>,
) -> HashMap<String, Vec<PublicKey>> {
    let mut found: HashMap<String, (usize, Vec<PublicKey>)> = HashMap::new();
    // Nearest first, so the first person with a name sets its distance.
    for pk in web.people() {
        let (Some(profile), Some(hops)) = (profiles.get(pk), web.hops(pk)) else {
            continue;
        };
        for name in view::folded_names(profile) {
            let (nearest, who) = found.entry(name).or_insert((hops, Vec::new()));
            if hops == *nearest && !who.contains(pk) {
                who.push(*pk);
            }
        }
    }
    found
        .into_iter()
        .map(|(name, (_, who))| (name, who))
        .collect()
}

/// Whether `@name`, typed in a post, is read as that name and nothing
/// else: one word, that isn't a key.
fn is_a_word(name: &str) -> bool {
    let typed = format!("@{name}");
    matches!(
        text::names(&typed).as_slice(),
        [n] if n.range == (0..typed.len()) && matches!(n.what, Named::At(_))
    )
}

/// Someone the user can mention by name: a person they trust, directly or
/// through others, whose profile gives a name.
#[derive(Debug, Clone)]
pub struct Mentionable {
    pub author: Author,
    /// What to write in a post to mention them: `@name`, if that means
    /// them and nobody else, or else their `nostr:npub1…` link.
    pub write: String,
    /// Their display name and name, as shown.
    names: Vec<String>,
    /// The same, folded.
    folded: Vec<String>,
}

impl Mentionable {
    /// `author`, who goes by `names`, the one to show first, and is
    /// mentioned by their link.
    pub fn new<'a>(author: Author, names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut mentionable = Self {
            write: text::mention_url(&author.pubkey),
            author,
            names: Vec::new(),
            folded: Vec::new(),
        };
        for name in names {
            let folded = view::fold_name(name);
            if !folded.is_empty() && !mentionable.folded.contains(&folded) {
                mentionable.names.push(view::shown_name(name));
                mentionable.folded.push(folded);
            }
        }
        mentionable
    }

    /// Their display name and name, leaving out one they don't have, and a
    /// name that differs from the display name only in case.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Whether `typed`, what the user has typed after an `@`, starts one
    /// of this person's names or a word of one, without regard to case.
    pub fn matches(&self, typed: &str) -> bool {
        let typed = view::fold_name(typed);
        self.folded.iter().any(|name| {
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
        let found = by_name(&web, &profiles);
        Ok(web
            .people()
            .iter()
            .filter_map(|pk| {
                let profile = profiles.get(pk)?;
                let names = [&profile.display_name, &profile.name];
                let names = names.into_iter().flatten().map(String::as_str);
                let mut person = Mentionable::new(authors.remove(pk)?, names);
                let means_them = |name: &String| {
                    is_a_word(name) && found.get(&view::fold_name(name)) == Some(&vec![*pk])
                };
                if let Some(name) = person.names.iter().find(|n| means_them(n)) {
                    person.write = format!("@{name}");
                }
                (!person.names.is_empty()).then_some(person)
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
    use super::{Mentionable, is_a_word, typing};
    use crate::text;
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

    #[test]
    fn a_person_has_each_name_once() {
        let author = Author::new(Keys::generate().public_key(), None);
        let link = text::mention_url(&author.pubkey);
        let person = Mentionable::new(author, ["Alan  Kay", "alan kay", " ", "kay"]);
        assert_eq!(person.names(), ["Alan Kay", "kay"]);
        assert_eq!(person.write, link);
    }

    #[test]
    fn a_name_is_a_word_if_all_of_it_follows_the_at() {
        for name in ["nooga", "Spärck-Jones", "j.mccarthy", "x_1"] {
            assert!(is_a_word(name), "{name}");
        }
        let npub = Author::new(Keys::generate().public_key(), None).npub();
        for name in ["Alan Kay", "J.R.", "@nooga", "nooga!", "`x`", "", &npub] {
            assert!(!is_a_word(name), "{name}");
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
