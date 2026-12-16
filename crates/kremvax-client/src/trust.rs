//! Trust, one hop (Phase 3 design, section 8, step 2): the people the
//! user vouches for, marked wherever they appear.
//!
//! The trust list is kept in the state database and published as a
//! NIP-51 follow set: kind 30000 with the `d` tag [`TRUST_LIST_ID`] and one
//! `p` tag per person, oldest first. It is public on purpose, so that
//! trust can spread in a later step. It is never a kind 3 follow list, so
//! Kremvax never replaces the list another client keeps.
//!
//! Every change publishes the whole list again: it is signed, stored
//! locally and queued for the next sync, replacing any older version still
//! waiting there. The list in the state database is the one that counts;
//! a list published from another computer with the same key is replaced,
//! not merged (merging lists across devices is section 4.2).
//!
//! Trust only marks people, by key: a copied name and profile don't carry
//! the mark. Nothing is hidden or shown because of it yet.

use std::collections::HashSet;

use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::error::{Error, Result};
use crate::view::{self, Author};

/// The kind of the trust list: a NIP-51 follow set.
pub const TRUST_LIST_KIND: Kind = Kind::FollowSet;

/// The trust list's `d` tag, which sets it apart from the user's other
/// follow sets.
pub const TRUST_LIST_ID: &str = "kremvax-trust";

/// The trust list's `title` tag, for clients that show follow sets.
pub const TRUST_LIST_TITLE: &str = "Kremvax trust";

/// Whether `event` is a Kremvax trust list.
pub fn is_trust_list(event: &Event) -> bool {
    event.kind == TRUST_LIST_KIND && event.tags.identifier().as_deref() == Some(TRUST_LIST_ID)
}

/// The trust lists of `authors`.
pub fn trust_list_filter(authors: &[PublicKey]) -> Filter {
    Filter::new()
        .kind(TRUST_LIST_KIND)
        .authors(authors.iter().copied())
        .identifier(TRUST_LIST_ID)
}

/// The people a trust list names, in order, each once.
pub fn trusted_in(list: &Event) -> Vec<PublicKey> {
    let mut seen = HashSet::new();
    list.tags
        .public_keys()
        .filter(|pk| seen.insert(*pk))
        .collect()
}

/// A trust list naming `people`, to be signed.
pub fn trust_list(people: &[PublicKey]) -> EventBuilder {
    let mut tags = vec![
        Tag::identifier(TRUST_LIST_ID),
        Tag::parse(["title", TRUST_LIST_TITLE]).expect("a valid tag"),
    ];
    tags.extend(people.iter().map(|pk| Tag::public_key(*pk)));
    EventBuilder::new(TRUST_LIST_KIND, "").tags(tags)
}

/// Someone the user trusts.
#[derive(Debug, Clone)]
pub struct TrustedEntry {
    pub author: Author,
    pub trusted_at: Timestamp,
}

impl Kremvax {
    /// Trust a person, and queue the new trust list for the next sync.
    /// Returns false, publishing nothing, if they were already trusted.
    /// The user can't trust themselves.
    pub async fn trust(&self, pubkey: PublicKey) -> Result<bool> {
        if pubkey == self.public_key() {
            return Err(Error::TrustSelf);
        }
        let changed = self.state.trust(&pubkey)?;
        if changed {
            self.publish_trust_list().await?;
        }
        Ok(changed)
    }

    /// Stop trusting a person, and queue the new trust list for the next
    /// sync. Returns false, publishing nothing, if they were not trusted.
    pub async fn untrust(&self, pubkey: PublicKey) -> Result<bool> {
        let changed = self.state.untrust(&pubkey)?;
        if changed {
            self.publish_trust_list().await?;
        }
        Ok(changed)
    }

    /// Everyone the user trusts, most recently trusted first, named from
    /// the local store.
    pub async fn trusted(&self) -> Result<Vec<TrustedEntry>> {
        let mut trusts = self.state.trusts()?;
        trusts.reverse();
        let authors = self.authors(trusts.iter().map(|(pk, _)| *pk)).await?;
        Ok(trusts
            .into_iter()
            .map(|(pk, trusted_at)| TrustedEntry {
                author: authors[&pk].clone(),
                trusted_at,
            })
            .collect())
    }

    /// The other people the user trusts who go by one of `pubkey`'s names
    /// (the display name or name in their stored profiles, without regard
    /// to case), in the order they were trusted. Anyone can copy a name,
    /// so trusting someone who shares a trusted person's name deserves a
    /// second look: one of them may be an impersonator.
    pub async fn namesakes(&self, pubkey: &PublicKey) -> Result<Vec<Author>> {
        let others: Vec<PublicKey> = self
            .state
            .trusts()?
            .into_iter()
            .map(|(pk, _)| pk)
            .filter(|pk| pk != pubkey)
            .collect();
        if others.is_empty() {
            return Ok(Vec::new());
        }
        let mut keys = others.clone();
        keys.push(*pubkey);
        let profiles = self.store.profiles(&keys).await?;
        let Some(names) = profiles.get(pubkey).map(view::folded_names) else {
            return Ok(Vec::new());
        };
        let same: Vec<PublicKey> = others
            .into_iter()
            .filter(|pk| {
                profiles
                    .get(pk)
                    .is_some_and(|p| view::folded_names(p).iter().any(|n| names.contains(n)))
            })
            .collect();
        let authors = self.authors(same.iter().copied()).await?;
        Ok(same.iter().map(|pk| authors[pk].clone()).collect())
    }

    /// The people the user trusts, for marking them.
    pub(crate) fn trusts(&self) -> Result<HashSet<PublicKey>> {
        Ok(self.state.trusts()?.into_iter().map(|(pk, _)| pk).collect())
    }

    /// The user's trust list as last published from here, if it ever was.
    pub async fn trust_list_event(&self) -> Result<Option<Event>> {
        self.store
            .addressable(TRUST_LIST_KIND, &self.public_key(), TRUST_LIST_ID)
            .await
    }

    /// Sign the trust list as it stands, store it, and queue it in place
    /// of any older version not yet sent.
    async fn publish_trust_list(&self) -> Result<Event> {
        let people: Vec<PublicKey> = self.state.trusts()?.into_iter().map(|(pk, _)| pk).collect();
        // A replaceable event with the same date as the one it replaces
        // may lose to it (NIP-01 keeps the lower id), so each version is
        // dated after the last, even within one second.
        let now = Timestamp::now();
        let created_at = match self.trust_list_event().await? {
            Some(last) if last.created_at >= now => last.created_at + 1u64,
            _ => now,
        };
        let event = trust_list(&people)
            .custom_created_at(created_at)
            .finalize(&self.keys)?;
        for entry in self.state.outbox()? {
            if is_trust_list(&entry.event) && entry.event.pubkey == self.public_key() {
                self.state.unqueue(&entry.event.id)?;
            }
        }
        self.store.save(&event).await?;
        self.state.queue(&event)?;
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trust_list_is_a_kremvax_follow_set() {
        let keys = Keys::generate();
        let (a, b) = (Keys::generate().public_key(), Keys::generate().public_key());
        let list = trust_list(&[a, b, a]).finalize(&keys).unwrap();
        assert_eq!(list.kind.as_u16(), 30000);
        assert!(is_trust_list(&list));
        assert_eq!(list.tags.identifier().as_deref(), Some("kremvax-trust"));
        assert_eq!(trusted_in(&list), [a, b]);
        assert!(
            trust_list_filter(&[keys.public_key()]).match_event(&list, MatchEventOptions::new())
        );

        let other_set = EventBuilder::new(Kind::FollowSet, "")
            .tags([Tag::identifier("friends"), Tag::public_key(a)])
            .finalize(&keys)
            .unwrap();
        assert!(!is_trust_list(&other_set));
        let contacts = EventBuilder::new(Kind::ContactList, "")
            .tags([Tag::public_key(a)])
            .finalize(&keys)
            .unwrap();
        assert!(!is_trust_list(&contacts));
    }
}
