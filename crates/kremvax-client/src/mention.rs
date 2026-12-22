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

use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::compose::DraftError;
use crate::error::Result;
use crate::text::{self, Named};
use crate::view;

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
