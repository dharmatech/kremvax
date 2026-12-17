//! Trust (Phase 3 design, section 8, steps 2 and 3): the people the user
//! vouches for, the people they vouch for in turn, and the people the
//! user chose not to trust, marked wherever they appear.
//!
//! The trust list is kept in the state database and published as a
//! NIP-51 follow set: kind 30000 with the `d` tag [`TRUST_LIST_ID`] and one
//! `p` tag per person, oldest first. It is public on purpose, so that
//! trust can spread. It is never a kind 3 follow list, so Kremvax never
//! replaces the list another client keeps.
//!
//! Every change publishes the whole list again: it is signed, stored
//! locally and queued for the next sync, replacing any older version still
//! waiting there. The list in the state database is the one that counts;
//! a list published from another computer with the same key is replaced,
//! not merged (merging lists across devices is section 4.2).
//!
//! The exception is a key just imported ([`Kremvax::import`]): its list
//! may already be on relays, from Kremvax on another computer. The trust
//! list can't change until a sync has fetched it, and that sync takes on
//! the list it finds ([`Kremvax::take_on_own_trust_list`]).
//!
//! Trust spreads through the trust lists of trusted people, as far as the
//! trust depth goes (step 3): at depth 1 only the people the user trusts
//! are trusted, at depth 2 (the default) also the people on their lists,
//! and at depth 3, the most, the people on those people's lists. Each sync
//! fetches the lists it needs. Kremvax keeps the shortest path to each
//! person, to show why they are trusted; of two paths as short, the one
//! through whoever the user trusted first.
//!
//! "Don't trust" is private: it is kept in the state database and never
//! published. It overrides trust through others, and the person's own
//! list stops counting, so everyone trusted only through them is unknown
//! again. Muting someone also stops their list counting: mutes are the
//! strongest standing (section 8.2). A muted person who is trusted keeps
//! the mark.
//!
//! Trust marks people by key: a copied name and profile don't carry the
//! mark. Reading modes (step 4, [`crate::reading`]) use it to decide whose
//! posts to show.

use std::collections::{HashMap, HashSet};

use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::error::{Error, Result};
use crate::mute::Mutes;
use crate::view::{self, Author};

/// The kind of the trust list: a NIP-51 follow set.
pub const TRUST_LIST_KIND: Kind = Kind::FollowSet;

/// The trust list's `d` tag, which sets it apart from the user's other
/// follow sets.
pub const TRUST_LIST_ID: &str = "kremvax-trust";

/// The trust list's `title` tag, for clients that show follow sets.
pub const TRUST_LIST_TITLE: &str = "Kremvax trust";

/// How far trust spreads unless the config says otherwise: the people the
/// user trusts, and the people they trust.
pub const DEFAULT_TRUST_DEPTH: u8 = 2;

/// The farthest trust can spread. Trust lists are deliberate vouches and
/// stay small, but each hop multiplies the people trusted, and with them
/// the chance of a careless vouch.
pub const MAX_TRUST_DEPTH: u8 = 3;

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

/// Someone the user chose not to trust.
#[derive(Debug, Clone)]
pub struct DistrustedEntry {
    pub author: Author,
    pub distrusted_at: Timestamp,
}

/// Everyone the user trusts, directly or through trust lists, as far as
/// a depth goes, and how.
#[derive(Debug, Clone, Default)]
pub(crate) struct TrustWeb {
    /// The people between the user and each trusted person, nearest the
    /// user first, along the shortest path: empty for people the user
    /// trusts directly.
    paths: HashMap<PublicKey, Vec<PublicKey>>,
    /// Everyone trusted, nearest first, then in the order the people
    /// before them were trusted and listed them.
    order: Vec<PublicKey>,
    /// People the user chose not to trust.
    distrusted: HashSet<PublicKey>,
}

impl TrustWeb {
    /// Spread trust from `direct`, the people the user trusts in the
    /// order they were trusted, through `lists` (what each person's trust
    /// list names), to at most `depth` hops. The user, the people in
    /// `distrusted`, and anyone already reached are skipped. The lists of
    /// people the user muted don't count.
    pub(crate) fn spread(
        me: &PublicKey,
        direct: &[PublicKey],
        distrusted: HashSet<PublicKey>,
        mutes: &Mutes,
        lists: &HashMap<PublicKey, Vec<PublicKey>>,
        depth: u8,
    ) -> Self {
        let mut web = Self {
            distrusted,
            ..Self::default()
        };
        let mut frontier = Vec::new();
        for pk in direct {
            if web.reach(me, *pk, Vec::new()) {
                frontier.push(*pk);
            }
        }
        for _ in 1..depth {
            let mut next = Vec::new();
            for voucher in &frontier {
                if mutes.author(voucher) {
                    continue;
                }
                let Some(listed) = lists.get(voucher) else {
                    continue;
                };
                let mut path = web.paths[voucher].clone();
                path.push(*voucher);
                for pk in listed {
                    if web.reach(me, *pk, path.clone()) {
                        next.push(*pk);
                    }
                }
            }
            frontier = next;
        }
        web
    }

    /// Add `pk`, reached through `path`, unless they are the user, not
    /// trusted, or already reached. Returns whether they were added.
    fn reach(&mut self, me: &PublicKey, pk: PublicKey, path: Vec<PublicKey>) -> bool {
        if pk == *me || self.distrusted.contains(&pk) || self.paths.contains_key(&pk) {
            return false;
        }
        self.paths.insert(pk, path);
        self.order.push(pk);
        true
    }

    /// The people a trusted person's trust came through, nearest the user
    /// first; `None` if they are not trusted.
    pub(crate) fn path(&self, pk: &PublicKey) -> Option<&[PublicKey]> {
        self.paths.get(pk).map(Vec::as_slice)
    }

    /// How many hops away a trusted person is: 1 for the people the user
    /// trusts directly.
    pub(crate) fn hops(&self, pk: &PublicKey) -> Option<usize> {
        self.path(pk).map(|p| p.len() + 1)
    }

    /// Everyone trusted, nearest first.
    pub(crate) fn people(&self) -> &[PublicKey] {
        &self.order
    }

    /// The people exactly `hops` away, nearest first.
    pub(crate) fn at(&self, hops: usize) -> impl Iterator<Item = &PublicKey> {
        self.order
            .iter()
            .filter(move |pk| self.hops(pk) == Some(hops))
    }

    pub(crate) fn is_distrusted(&self, pk: &PublicKey) -> bool {
        self.distrusted.contains(pk)
    }
}

impl Kremvax {
    /// Trust a person, and queue the new trust list for the next sync.
    /// Returns false, publishing nothing, if they were already trusted.
    /// The user can't trust themselves. Trusting someone the user chose
    /// not to trust lifts that.
    pub async fn trust(&self, pubkey: PublicKey) -> Result<bool> {
        if pubkey == self.public_key() {
            return Err(Error::TrustSelf);
        }
        self.check_own_events_fetched()?;
        self.state.undistrust(&pubkey)?;
        let changed = self.state.trust(&pubkey)?;
        if changed {
            self.publish_trust_list().await?;
        }
        Ok(changed)
    }

    /// Stop trusting a person, and queue the new trust list for the next
    /// sync. Returns false, publishing nothing, if they were not trusted.
    pub async fn untrust(&self, pubkey: PublicKey) -> Result<bool> {
        self.check_own_events_fetched()?;
        let changed = self.state.untrust(&pubkey)?;
        if changed {
            self.publish_trust_list().await?;
        }
        Ok(changed)
    }

    /// Choose not to trust a person: they aren't trusted through others,
    /// and their own trust list stops counting for the user. Kept here
    /// and never published. If the user trusted them, they are taken off
    /// the trust list too, and the new list is queued for the next sync.
    /// Returns false if they were already not trusted. The user can't
    /// mark themselves.
    pub async fn distrust(&self, pubkey: PublicKey) -> Result<bool> {
        if pubkey == self.public_key() {
            return Err(Error::DistrustSelf);
        }
        if self.state.trusts()?.iter().any(|(pk, _)| *pk == pubkey) {
            // Taking them off the trust list publishes it.
            self.check_own_events_fetched()?;
        }
        let changed = self.state.distrust(&pubkey)?;
        if self.state.untrust(&pubkey)? {
            self.publish_trust_list().await?;
        }
        Ok(changed)
    }

    /// Undo [`Kremvax::distrust`]: trust through others counts for them
    /// again, and so does their list. Returns false if they were not
    /// marked as not trusted.
    pub async fn undistrust(&self, pubkey: PublicKey) -> Result<bool> {
        self.state.undistrust(&pubkey)
    }

    /// Everyone the user chose not to trust, most recent first, named
    /// from the local store.
    pub async fn distrusted(&self) -> Result<Vec<DistrustedEntry>> {
        let mut distrusts = self.state.distrusts()?;
        distrusts.reverse();
        let authors = self.authors(distrusts.iter().map(|(pk, _)| *pk)).await?;
        Ok(distrusts
            .into_iter()
            .map(|(pk, distrusted_at)| DistrustedEntry {
                author: authors[&pk].clone(),
                distrusted_at,
            })
            .collect())
    }

    /// Everyone trusted through others, within the trust depth, nearest
    /// first: each with the path their trust came through
    /// ([`Author::via`]).
    pub async fn trusted_through_others(&self) -> Result<Vec<Author>> {
        let web = self.trust_web().await?;
        let others: Vec<PublicKey> = web
            .people()
            .iter()
            .filter(|pk| web.hops(pk) > Some(1))
            .copied()
            .collect();
        let authors = self.authors(others.iter().copied()).await?;
        Ok(others.iter().map(|pk| authors[pk].clone()).collect())
    }

    /// How many hops trust spreads: from 1 (only the people the user
    /// trusts) to [`MAX_TRUST_DEPTH`]; [`DEFAULT_TRUST_DEPTH`] unless set.
    pub fn trust_depth(&self) -> u8 {
        self.config()
            .trust_depth
            .unwrap_or(DEFAULT_TRUST_DEPTH)
            .clamp(1, MAX_TRUST_DEPTH)
    }

    /// Change how many hops trust spreads, and save it in the config.
    /// People farther away are marked once their trust lists have been
    /// fetched, at the next sync.
    pub fn set_trust_depth(&self, depth: u8) -> Result<()> {
        let depth = crate::config::check_trust_depth(depth)?;
        self.update_config(|config| config.trust_depth = Some(depth))
    }

    /// Everyone the user trusts within the trust depth, from the trust
    /// lists stored here.
    pub(crate) async fn trust_web(&self) -> Result<TrustWeb> {
        self.trust_web_to(self.trust_depth()).await
    }

    /// Everyone the user trusts within `depth` hops, from the trust lists
    /// stored here.
    pub(crate) async fn trust_web_to(&self, depth: u8) -> Result<TrustWeb> {
        let me = self.public_key();
        let direct: Vec<PublicKey> = self.state.trusts()?.into_iter().map(|(pk, _)| pk).collect();
        let distrusted: HashSet<PublicKey> = self
            .state
            .distrusts()?
            .into_iter()
            .map(|(pk, _)| pk)
            .collect();
        let mutes = self.mutes()?;
        let mut lists: HashMap<PublicKey, Vec<PublicKey>> = HashMap::new();
        let mut web = TrustWeb::spread(&me, &direct, distrusted.clone(), &mutes, &lists, 1);
        for hop in 1..depth {
            // The lists of the people farthest out, where they count.
            let vouchers: Vec<PublicKey> = web
                .at(hop as usize)
                .filter(|pk| !mutes.author(pk))
                .copied()
                .collect();
            if vouchers.is_empty() {
                break;
            }
            for (pk, list) in self.store.trust_lists(&vouchers).await? {
                lists.insert(pk, trusted_in(&list));
            }
            web = TrustWeb::spread(&me, &direct, distrusted.clone(), &mutes, &lists, hop + 1);
        }
        Ok(web)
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

    /// The other people the user trusts, directly or through others, who
    /// go by one of `pubkey`'s names (the display name or name in their
    /// stored profiles, without regard to case), nearest first. Anyone can
    /// copy a name, so trusting someone who shares a trusted person's name
    /// deserves a second look: one of them may be an impersonator.
    pub async fn namesakes(&self, pubkey: &PublicKey) -> Result<Vec<Author>> {
        let web = self.trust_web().await?;
        let others: Vec<PublicKey> = web
            .people()
            .iter()
            .filter(|pk| *pk != pubkey)
            .copied()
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

    /// The newest version of the user's trust list stored here: as last
    /// published from here, or fetched from relays if that is newer.
    pub async fn trust_list_event(&self) -> Result<Option<Event>> {
        self.store
            .addressable(TRUST_LIST_KIND, &self.public_key(), TRUST_LIST_ID)
            .await
    }

    /// Trust everyone on the newest stored version of the user's own
    /// trust list, dated as the list is, in its order. For the first sync
    /// after a key is imported. Publishes nothing: the list is already on
    /// relays.
    pub(crate) async fn take_on_own_trust_list(&self) -> Result<()> {
        let Some(list) = self.trust_list_event().await? else {
            return Ok(());
        };
        let me = self.public_key();
        let people: Vec<PublicKey> = trusted_in(&list)
            .into_iter()
            .filter(|pk| *pk != me)
            .collect();
        self.state.trust_all(&people, list.created_at)?;
        for pk in &people {
            self.state.undistrust(pk)?;
        }
        Ok(())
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
    use crate::mute::Mute;

    fn people<const N: usize>() -> [PublicKey; N] {
        std::array::from_fn(|_| Keys::generate().public_key())
    }

    fn lists(pairs: &[(PublicKey, &[PublicKey])]) -> HashMap<PublicKey, Vec<PublicKey>> {
        pairs.iter().map(|(pk, l)| (*pk, l.to_vec())).collect()
    }

    #[test]
    fn trust_spreads_as_far_as_the_depth() {
        let [me, a, b, c, d] = people();
        let lists = lists(&[(a, &[b]), (b, &[c]), (c, &[d])]);
        let none = Mutes::default();
        let web = |depth| TrustWeb::spread(&me, &[a], HashSet::new(), &none, &lists, depth);

        assert_eq!(web(1).people(), [a]);
        assert_eq!(web(2).people(), [a, b]);
        let three = web(3);
        assert_eq!(three.people(), [a, b, c]);
        assert_eq!(three.path(&a), Some(&[][..]));
        assert_eq!(three.path(&b), Some(&[a][..]));
        assert_eq!(three.path(&c), Some(&[a, b][..]));
        assert_eq!(three.hops(&c), Some(3));
        assert_eq!(three.path(&d), None);
        assert_eq!(three.at(2).collect::<Vec<_>>(), [&b]);
    }

    #[test]
    fn the_shortest_path_wins_then_the_first_trusted() {
        let [me, a, b, c, d] = people();
        // Both a and b vouch for c; a was trusted first. b also vouches
        // for a, whom the user trusts directly, and for the user.
        let lists = lists(&[(a, &[c, d]), (b, &[me, a, c]), (c, &[d])]);
        let web = TrustWeb::spread(&me, &[a, b], HashSet::new(), &Mutes::default(), &lists, 3);
        assert_eq!(web.people(), [a, b, c, d]);
        assert_eq!(web.path(&a), Some(&[][..]));
        assert_eq!(web.path(&c), Some(&[a][..]));
        assert_eq!(web.path(&d), Some(&[a][..]));
        assert_eq!(web.path(&me), None);
    }

    #[test]
    fn not_trusting_someone_drops_them_and_their_list() {
        let [me, friend, good, troll, sock] = people();
        let lists = lists(&[(friend, &[good, troll]), (troll, &[sock])]);
        let none = Mutes::default();
        let web = TrustWeb::spread(&me, &[friend], HashSet::new(), &none, &lists, 3);
        assert_eq!(web.path(&sock), Some(&[friend, troll][..]));

        let web = TrustWeb::spread(&me, &[friend], HashSet::from([troll]), &none, &lists, 3);
        assert_eq!(web.people(), [friend, good]);
        assert!(web.is_distrusted(&troll));
        assert!(!web.is_distrusted(&sock));

        // Muting the troll keeps their mark but stops their list.
        let muted = Mutes::new([Mute::Author(troll)]);
        let web = TrustWeb::spread(&me, &[friend], HashSet::new(), &muted, &lists, 3);
        assert_eq!(web.people(), [friend, good, troll]);
    }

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
