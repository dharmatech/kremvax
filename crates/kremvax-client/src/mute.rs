//! Muting: hiding an author's posts, or a whole thread, from the user's
//! own view (Phase 3 design, section 8, step 1).
//!
//! Mutes are kept in the state database and publish nothing. Nothing is
//! deleted either: a muted post is still stored, still counted where it
//! is hidden, and can be shown on request.
//!
//! - A muted author's threads leave thread lists, and their replies in
//!   other threads become stubs that keep their place in the tree.
//! - A muted thread leaves thread lists.
//! - Neither counts as unread, bumps a thread, or counts in Browse.

use std::collections::HashSet;

use kremvax_core::{GroupName, Post, classify, display_subject};
use nostr_sdk::prelude::*;

use crate::error::{Error, Result};
use crate::view::Author;
use crate::{Kremvax, view};

/// Something the user muted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mute {
    /// Everything this person writes.
    Author(PublicKey),
    /// The thread whose first post this is.
    Thread(EventId),
}

impl Mute {
    /// How the mute is stored: a kind and a hex value.
    pub(crate) fn key(&self) -> (&'static str, String) {
        match self {
            Self::Author(pk) => ("author", pk.to_hex()),
            Self::Thread(id) => ("thread", id.to_hex()),
        }
    }

    /// The mute stored as `kind` and `value`; `None` for kinds a later
    /// Kremvax may add.
    pub(crate) fn from_key(kind: &str, value: &str) -> Option<Self> {
        match kind {
            "author" => PublicKey::from_hex(value).ok().map(Self::Author),
            "thread" => EventId::from_hex(value).ok().map(Self::Thread),
            _ => None,
        }
    }
}

/// Why a thread is left out of thread lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Muted {
    /// The user muted the thread.
    Thread,
    /// The user muted the person who started it.
    Author,
}

/// Every mute, for deciding what to hide.
#[derive(Debug, Clone, Default)]
pub struct Mutes {
    authors: HashSet<PublicKey>,
    threads: HashSet<EventId>,
}

impl Mutes {
    pub fn new(mutes: impl IntoIterator<Item = Mute>) -> Self {
        let mut out = Self::default();
        for mute in mutes {
            match mute {
                Mute::Author(pk) => out.authors.insert(pk),
                Mute::Thread(id) => out.threads.insert(id),
            };
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.authors.is_empty() && self.threads.is_empty()
    }

    /// Whether everything `pubkey` writes is hidden.
    pub fn author(&self, pubkey: &PublicKey) -> bool {
        self.authors.contains(pubkey)
    }

    /// Why the thread whose first post is `root` is hidden, if it is. A
    /// muted thread is reported before a muted author.
    pub fn thread(&self, root: &Event) -> Option<Muted> {
        if self.threads.contains(&root.id) {
            Some(Muted::Thread)
        } else if self.author(&root.pubkey) {
            Some(Muted::Author)
        } else {
            None
        }
    }

    /// The posts among `events` that are not hidden: not by a muted author,
    /// and not in a thread that is muted or was started by a muted author.
    /// A reply whose thread is not among `events` is judged by its author
    /// alone.
    pub fn visible<'a>(&self, events: &'a [Event]) -> Vec<&'a Event> {
        if self.is_empty() {
            return events.iter().collect();
        }
        let hidden_threads: HashSet<EventId> = events
            .iter()
            .filter(|e| matches!(classify(e), Some(Post::Thread { .. })))
            .filter(|e| self.thread(e).is_some())
            .map(|e| e.id)
            .chain(self.threads.iter().copied())
            .collect();
        events
            .iter()
            .filter(|e| !self.author(&e.pubkey))
            .filter(|e| match classify(e) {
                Some(Post::Thread { .. }) => !hidden_threads.contains(&e.id),
                Some(Post::Reply { thread, .. }) => !hidden_threads.contains(&thread),
                _ => true,
            })
            .collect()
    }
}

/// A mute, with what to show for it.
#[derive(Debug, Clone)]
pub enum MutedEntry {
    Author {
        author: Author,
        muted_at: Timestamp,
    },
    Thread {
        id: EventId,
        /// The thread's group and subject, when its first post is stored.
        group: Option<GroupName>,
        subject: Option<String>,
        muted_at: Timestamp,
    },
}

impl MutedEntry {
    pub fn mute(&self) -> Mute {
        match self {
            Self::Author { author, .. } => Mute::Author(author.pubkey),
            Self::Thread { id, .. } => Mute::Thread(*id),
        }
    }

    pub fn muted_at(&self) -> Timestamp {
        match self {
            Self::Author { muted_at, .. } | Self::Thread { muted_at, .. } => *muted_at,
        }
    }
}

impl Kremvax {
    /// Mute an author or a thread. A thread may be named by any post in
    /// it. Returns false if it was already muted. The user can't mute
    /// themselves.
    pub async fn mute(&self, mute: Mute) -> Result<bool> {
        let mute = match mute {
            Mute::Author(pk) if pk == self.public_key() => return Err(Error::MuteSelf),
            Mute::Thread(id) => Mute::Thread(self.find_root(&id).await?.id),
            other => other,
        };
        self.state.mute(&mute)
    }

    /// Undo a mute. A thread may be named by any post in it that is
    /// stored. Returns false if it was not muted.
    pub async fn unmute(&self, mute: Mute) -> Result<bool> {
        let mute = match mute {
            Mute::Thread(id) => match self.find_root(&id).await {
                Ok(root) => Mute::Thread(root.id),
                Err(_) => Mute::Thread(id),
            },
            other => other,
        };
        self.state.unmute(&mute)
    }

    /// Every mute, most recent first, with names and subjects from the
    /// local store.
    pub async fn muted(&self) -> Result<Vec<MutedEntry>> {
        let mutes = self.state.mutes()?;
        let authors = self
            .authors(mutes.iter().filter_map(|(m, _)| match m {
                Mute::Author(pk) => Some(*pk),
                Mute::Thread(_) => None,
            }))
            .await?;
        let mut out = Vec::new();
        for (mute, muted_at) in mutes {
            out.push(match mute {
                Mute::Author(pk) => MutedEntry::Author {
                    author: authors[&pk].clone(),
                    muted_at,
                },
                Mute::Thread(id) => {
                    let root = self.store.event(&id).await?;
                    let group = root.as_ref().and_then(|e| match classify(e) {
                        Some(Post::Thread { group }) => Some(group),
                        _ => None,
                    });
                    MutedEntry::Thread {
                        id,
                        group,
                        subject: root.as_ref().map(display_subject),
                        muted_at,
                    }
                }
            });
        }
        Ok(out)
    }

    /// Whether the user muted this person.
    pub fn mutes_author(&self, pubkey: &PublicKey) -> Result<bool> {
        Ok(self.mutes()?.author(pubkey))
    }

    /// Every mute, for deciding what to hide.
    pub(crate) fn mutes(&self) -> Result<Mutes> {
        Ok(Mutes::new(self.state.mutes()?.into_iter().map(|(m, _)| m)))
    }

    /// Turn what a person typed into a person: an `npub1` or `nprofile1`
    /// key, a hex key, a post (as [`Kremvax::resolve`] reads it), which
    /// names its author, or a name. A 64-digit hex string is a post if one
    /// with that id is stored, otherwise a key.
    ///
    /// A name is looked for, without regard to case and with or without a
    /// leading `@`, among the display names and names of the profiles
    /// stored here. Anyone can copy anyone's name, so a name that more
    /// than one person uses is refused with their keys
    /// ([`Error::SeveralPeople`]).
    pub async fn resolve_author(&self, input: &str) -> Result<PublicKey> {
        let input = input.trim();
        let text = input.strip_prefix("nostr:").unwrap_or(input);
        let is_hex_key = text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit());
        if text.starts_with("npub1") || text.starts_with("nprofile1") {
            return PublicKey::parse(text).map_err(|_| Error::NotAPerson(input.to_string()));
        }
        if is_hex_key {
            let id = EventId::from_hex(text).map_err(|e| Error::Nostr(e.to_string()))?;
            if let Some(event) = self.store.event(&id).await? {
                return Ok(event.pubkey);
            }
            return PublicKey::from_hex(text).map_err(|_| Error::NotAPerson(input.to_string()));
        }
        let id = match self.resolve(text).await {
            Ok(id) => id,
            Err(Error::NotFound(_)) => return self.person_named(input).await,
            Err(other) => return Err(other),
        };
        match self.store.event(&id).await? {
            Some(event) => Ok(event.pubkey),
            None => Err(Error::NotFound(view::short_id(&id))),
        }
    }

    /// The one person whose stored profile has `name` as its display name
    /// or name.
    async fn person_named(&self, name: &str) -> Result<PublicKey> {
        let wanted = view::fold_name(name.strip_prefix('@').unwrap_or(name));
        if wanted.is_empty() {
            return Err(Error::NotAPerson(name.to_string()));
        }
        let mut found: Vec<PublicKey> = self
            .store
            .every_profile()
            .await?
            .into_iter()
            .filter(|(_, profile)| view::folded_names(profile).contains(&wanted))
            .map(|(pk, _)| pk)
            .collect();
        match found.len() {
            0 => Err(Error::NotAPerson(name.to_string())),
            1 => Ok(found[0]),
            _ => {
                found.sort();
                Err(Error::SeveralPeople(
                    name.to_string(),
                    found
                        .iter()
                        .map(|pk| pk.to_bech32().unwrap_or_else(|_| pk.to_hex()))
                        .collect(),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(name: &str) -> GroupName {
        GroupName::parse(name).unwrap()
    }

    #[test]
    fn keys_round_trip() {
        let pk = Keys::generate().public_key();
        let id = EventBuilder::new(Kind::TextNote, "x")
            .finalize(&Keys::generate())
            .unwrap()
            .id;
        for mute in [Mute::Author(pk), Mute::Thread(id)] {
            let (kind, value) = mute.key();
            assert_eq!(Mute::from_key(kind, &value), Some(mute));
        }
        assert_eq!(Mute::from_key("word", "spam"), None);
        assert_eq!(Mute::from_key("author", "not hex"), None);
    }

    #[test]
    fn visible_hides_authors_and_whole_threads() {
        let (alice, bob, spammer) = (Keys::generate(), Keys::generate(), Keys::generate());
        let g = group("comp.lang.lisp");
        let ok = kremvax_core::thread(&g, "Macros", "?")
            .finalize(&alice)
            .unwrap();
        let spam = kremvax_core::thread(&g, "Deals", "!")
            .finalize(&spammer)
            .unwrap();
        let quiet = kremvax_core::thread(&g, "Off topic", "…")
            .finalize(&bob)
            .unwrap();
        let reply = |root: &Event, keys: &Keys| {
            kremvax_core::reply(root, root, "re", None, None)
                .unwrap()
                .finalize(keys)
                .unwrap()
        };
        let spam_reply = reply(&ok, &spammer);
        let good_reply = reply(&ok, &bob);
        let answer_to_spam = reply(&spam, &bob);
        let in_quiet = reply(&quiet, &alice);
        let events = vec![
            ok.clone(),
            spam,
            quiet.clone(),
            spam_reply,
            good_reply.clone(),
            answer_to_spam,
            in_quiet,
        ];

        assert_eq!(Mutes::default().visible(&events).len(), events.len());

        let mutes = Mutes::new([Mute::Author(spammer.public_key()), Mute::Thread(quiet.id)]);
        let ids: Vec<EventId> = mutes.visible(&events).iter().map(|e| e.id).collect();
        assert_eq!(ids, [ok.id, good_reply.id]);
        assert_eq!(mutes.thread(&ok), None);
        assert_eq!(mutes.thread(&quiet), Some(Muted::Thread));
        assert!(mutes.author(&spammer.public_key()));
    }
}
