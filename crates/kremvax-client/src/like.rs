//! Likes: liking a post, taking that back, and counting who likes it
//! (`docs/likes.md`).
//!
//! A like is a NIP-25 reaction, public like a post. Taking one back is a
//! deletion request for it. Reactions with an emoji are stored, but aren't
//! likes and aren't counted.
//!
//! Keys are free, so anyone can like a post a thousand times over. One
//! rule decides whose likes count: those of the people whose posts the
//! user would be shown in that thread. A muted person's never do, and in
//! the reading modes that hide people the user doesn't know, neither do
//! theirs. Likes are counted when a thread is read, from the local store,
//! so muting, trusting or changing the reading mode changes the counts at
//! once, back again too.

use std::collections::{HashMap, HashSet};

use kremvax_core::{classify, group_index_tags, liked, reaction_target};
use nostr_sdk::prelude::*;

use crate::error::{Error, Result};
use crate::mute::Mutes;
use crate::reading::Reading;
use crate::trust::TrustWeb;
use crate::view::{Author, Likes};
use crate::{Kremvax, tag, view};

/// The most people named for one post ([`Likes::people`]).
pub const LIKERS_NAMED: usize = 10;

/// [`Likes`], before the people in it are named.
#[derive(Debug, Default)]
pub(crate) struct Counted {
    pub(crate) count: usize,
    mine: bool,
    /// The people to name, in order.
    pub(crate) named: Vec<PublicKey>,
    pub(crate) unknown: usize,
    pub(crate) muted: usize,
}

impl Counted {
    /// Count the likes of `likers`, in a thread where `known` are known.
    /// `likers` are in the order they are to be named in, but for the
    /// people who go first: the user, and those they trust, nearest first.
    pub(crate) fn new(
        likers: &[PublicKey],
        me: &PublicKey,
        web: &TrustWeb,
        mutes: &Mutes,
        reading: &Reading,
        known: &HashSet<PublicKey>,
    ) -> Self {
        let mut counted = Self::default();
        for pk in likers {
            if mutes.author(pk) {
                counted.muted += 1;
            } else if reading.hides(pk, known) {
                counted.unknown += 1;
            } else {
                counted.count += 1;
                counted.mine |= pk == me;
                counted.named.push(*pk);
            }
        }
        counted.named.sort_by_key(|pk| {
            if pk == me {
                0
            } else {
                web.hops(pk).unwrap_or(usize::MAX)
            }
        });
        counted.named.truncate(LIKERS_NAMED);
        counted
    }

    pub(crate) fn named(self, names: &HashMap<PublicKey, Author>) -> Likes {
        Likes {
            count: self.count,
            mine: self.mine,
            people: self.named.iter().map(|pk| names[pk].clone()).collect(),
            unknown: self.unknown,
            muted: self.muted,
        }
    }
}

impl Kremvax {
    /// Like a post: sign a like, store it, so it counts at once, and queue
    /// it for the next sync. Likes are public. Returns false, publishing
    /// nothing, if the user likes the post already. The user can't like
    /// their own posts, nor a deleted one.
    pub async fn like(&self, post: &EventId) -> Result<bool> {
        let short = view::short_id(post);
        let event = self
            .store
            .event(post)
            .await?
            .ok_or_else(|| Error::NotFound(short.clone()))?;
        if classify(&event).is_none() {
            return Err(Error::NotAPost(short));
        }
        if event.pubkey == self.public_key() {
            return Err(Error::LikeOwnPost);
        }
        if !self.deleted_among(&[&event]).await?.is_empty() {
            return Err(Error::LikeDeleted(short));
        }
        let (standing, newest) = self.own_likes(post).await?;
        if !standing.is_empty() {
            return Ok(false);
        }
        // Dated after any like taken back: one made in the same second
        // would be the same event, which the request to delete it covers.
        let now = Timestamp::now();
        let at = newest.map_or(now, |t| now.max(Timestamp::from(t.as_secs() + 1)));
        // No relay hint: the store does not record where events were seen.
        let group = self.group_of(&event).await?;
        let like = kremvax_core::like(&event, group.as_ref(), None)
            .custom_created_at(at)
            .finalize(&self.keys)?;
        self.publish_locally(&like).await?;
        Ok(true)
    }

    /// Take back the user's like of a post, wherever they made it: ask
    /// relays to delete it. Returns false, publishing nothing, if they
    /// don't like the post.
    pub async fn unlike(&self, post: &EventId) -> Result<bool> {
        let (standing, newest) = self.own_likes(post).await?;
        if standing.is_empty() {
            return Ok(false);
        }
        let mut tags = Vec::with_capacity(standing.len() + 1);
        for like in &standing {
            tags.push(tag(["e", &like.id.to_hex()])?);
            // A like that hasn't been sent needn't be. The request goes out
            // all the same, in case a sync is sending the like just now.
            self.state.unqueue(&like.id)?;
        }
        tags.push(tag(["k", &Kind::Reaction.as_u16().to_string()])?);
        // The post's group, and not the tags of the like: one made by an
        // older version has none.
        if let Some(post) = self.store.event(post).await?
            && let Some(group) = self.group_of(&post).await?
        {
            tags.extend(group_index_tags(&group));
        }
        let request = EventBuilder::new(Kind::EventDeletion, "")
            .tags(tags)
            .custom_created_at(Timestamp::now().max(newest.unwrap_or_default()))
            .finalize(&self.keys)?;
        self.publish_locally(&request).await?;
        Ok(true)
    }

    /// The user's likes of `post` that stand, and when they made the last
    /// one, taken back or not.
    async fn own_likes(&self, post: &EventId) -> Result<(Vec<Event>, Option<Timestamp>)> {
        let me = self.public_key();
        let mut likes = self
            .store
            .query(Filter::new().kind(Kind::Reaction).author(me))
            .await?;
        likes.retain(|e| liked(e) == Some(*post));
        let newest = likes.iter().map(|e| e.created_at).max();
        let taken_back = self.store.deletion_requests().await?;
        likes.retain(|e| !taken_back.contains(&(me, e.id)));
        Ok((likes, newest))
    }

    /// The people who like each of `posts`, whoever they are, the earliest
    /// like first. Each counts once, however often they liked the post;
    /// likes taken back don't count, nor do those of a post's own author.
    pub(crate) async fn likers(
        &self,
        posts: &[&Event],
    ) -> Result<HashMap<EventId, Vec<PublicKey>>> {
        let authors: HashMap<EventId, PublicKey> = posts.iter().map(|e| (e.id, e.pubkey)).collect();
        let mut likes: Vec<(Event, EventId)> = self
            .standing_reactions(|post| authors.contains_key(post))
            .await?
            .into_iter()
            .filter_map(|e| liked(&e).map(|post| (e, post)))
            .collect();
        likes.sort_by_key(|(e, _)| (e.created_at, e.id));
        let mut seen: HashSet<(EventId, PublicKey)> = HashSet::new();
        let mut out: HashMap<EventId, Vec<PublicKey>> = HashMap::new();
        for (like, post) in likes {
            if authors[&post] != like.pubkey && seen.insert((post, like.pubkey)) {
                out.entry(post).or_default().push(like.pubkey);
            }
        }
        Ok(out)
    }

    /// The stored reactions, likes or not, to the posts `to` picks, but
    /// for those taken back.
    pub(crate) async fn standing_reactions(
        &self,
        to: impl Fn(&EventId) -> bool,
    ) -> Result<Vec<Event>> {
        let mut reactions = self.store.reactions().await?;
        reactions.retain(|e| reaction_target(e).is_some_and(|post| to(&post)));
        if !reactions.is_empty() {
            let taken_back = self.store.deletion_requests().await?;
            reactions.retain(|e| !taken_back.contains(&(e.pubkey, e.id)));
        }
        Ok(reactions)
    }
}
