//! Likes of the user's posts, in any group, whether the user subscribes
//! to it or not (`docs/likes.md`).
//!
//! Sync asks every relay for them by the ids of the posts (see the `sync`
//! module); this reads them from the local store, one entry for each post.
//! A like counts by the rule threads count by: if the user would be shown
//! a post by that person in that thread. So a flood of new keys can't
//! bring news to someone whose reading mode hides people they don't know,
//! and otherwise brings one entry for each post it likes. Likes in threads
//! the user muted are left out.
//!
//! A person's like of a post is news once, until the user has been told of
//! it ([`Kremvax::mark_likes_seen`]). Taking a like back is not news, nor
//! is liking the same post again afterwards, so nobody can call on the
//! user by changing their mind. Likes from before this home first ran a
//! Kremvax that tells of them (`State::likes_since`) are listed, but are
//! not news.

use std::collections::{HashMap, HashSet};

use kremvax_core::{GroupName, display_subject, liked, subject_tag};
use nostr_sdk::prelude::*;

use crate::error::Result;
use crate::like::Counted;
use crate::reading::Reading;
use crate::replies::root_of;
use crate::view::{LIKED_EXCERPT, LikedPost, LikesOfYou, short_npub};
use crate::{Kremvax, build_trees, text};

/// One person's likes of one post.
struct Liker {
    /// The earliest of their likes that they haven't taken back.
    first: Option<(Timestamp, EventId)>,
    /// When they made the latest of those.
    last: Timestamp,
    /// The user has been told of a like of theirs, taken back or not, or
    /// it is older than the news.
    known: bool,
    /// All their likes are among those asked about: a sync that brings
    /// another like of the same post brings no news.
    arrived: bool,
}

/// A post to list, before the people in it are named.
struct Found<'a> {
    post: &'a Event,
    root: &'a Event,
    group: GroupName,
    /// Everyone who likes it.
    all: Counted,
    /// Those whose likes are news.
    new: Counted,
    latest: Timestamp,
}

impl Kremvax {
    /// The user's posts that people like (see [`LikesOfYou`]). Reads only
    /// the local store.
    pub async fn likes_of_you(&self) -> Result<LikesOfYou> {
        self.read_likes_of_you(None).await
    }

    /// The user has been shown `likes`: none of them is news any more, nor
    /// are those it left out and only counted.
    pub fn mark_likes_seen(&self, likes: &LikesOfYou) -> Result<()> {
        if likes.unseen.is_empty() {
            return Ok(());
        }
        self.state.mark_read(&likes.unseen)?;
        Ok(())
    }

    /// The posts with news among `arrived`, likes a sync just stored, as
    /// [`Kremvax::likes_of_you`] lists them, but for `new` and `new_people`,
    /// which go by those likes alone.
    pub(crate) async fn news_of_likes(&self, arrived: &HashSet<EventId>) -> Result<Vec<LikedPost>> {
        if arrived.is_empty() {
            return Ok(Vec::new());
        }
        let mut posts = self.read_likes_of_you(Some(arrived)).await?.posts;
        posts.retain(|p| p.new > 0);
        Ok(posts)
    }

    async fn read_likes_of_you(&self, arrived: Option<&HashSet<EventId>>) -> Result<LikesOfYou> {
        let me = self.public_key();
        let mut out = LikesOfYou {
            posts: Vec::new(),
            unknown: 0,
            muted: 0,
            mode: self.reading_mode(),
            unseen: Vec::new(),
        };
        let comments = self.store.comments().await?;
        let by_id: HashMap<EventId, &Event> = comments.iter().map(|e| (e.id, e)).collect();

        // Every like of the user's posts by others, taken back or not.
        let likes: Vec<(Event, EventId)> = self
            .store
            .reactions()
            .await?
            .into_iter()
            .filter(|e| e.pubkey != me)
            .filter_map(|e| liked(&e).map(|post| (e, post)))
            .filter(|(_, post)| by_id.get(post).is_some_and(|p| p.pubkey == me))
            .collect();
        if likes.is_empty() {
            return Ok(out);
        }
        let taken_back = self.store.deletion_requests().await?;
        let since = self.state.likes_since()?;
        let ids: Vec<EventId> = likes.iter().map(|(e, _)| e.id).collect();
        let told = self.state.read_among(&ids)?;

        // Who likes each post.
        let mut likers: HashMap<EventId, HashMap<PublicKey, Liker>> = HashMap::new();
        for (like, post) in &likes {
            let known = like.created_at < since || told.contains(&like.id);
            if !known {
                out.unseen.push(like.id);
            }
            let person = likers
                .entry(*post)
                .or_default()
                .entry(like.pubkey)
                .or_insert(Liker {
                    first: None,
                    last: Timestamp::from(0),
                    known: false,
                    arrived: true,
                });
            person.known |= known;
            person.arrived &= arrived.is_none_or(|ids| ids.contains(&like.id));
            if !taken_back.contains(&(like.pubkey, like.id)) {
                let this = (like.created_at, like.id);
                person.first = Some(person.first.map_or(this, |first| first.min(this)));
                person.last = person.last.max(like.created_at);
            }
        }
        likers.retain(|post, people| {
            people.retain(|_, person| person.first.is_some());
            !people.is_empty() && !taken_back.contains(&(me, *post))
        });

        // Whose likes count, as the post's thread shows it.
        let roots: HashSet<EventId> = likers
            .keys()
            .filter_map(|post| root_of(by_id[post], &by_id))
            .map(|root| root.id)
            .collect();
        let (web, mutes) = self.standings().await?;
        let reading = Reading::new(self.reading_mode(), me, &web, &mutes);
        let mut found: Vec<Found> = Vec::new();
        for (group, trees) in build_trees(&comments, |root, _| roots.contains(&root.id)) {
            for tree in &trees {
                let lines = tree.lines();
                let events: Vec<&Event> = lines.iter().map(|l| &l.node.event).collect();
                let root = by_id[&tree.root];
                let thread_muted = mutes.thread(root).is_some();
                let known = reading.known(&events);
                for post in events {
                    let Some(people) = likers.get(&post.id) else {
                        continue;
                    };
                    if thread_muted {
                        out.muted += people.len();
                        continue;
                    }
                    let mut order: Vec<&PublicKey> = people.keys().collect();
                    order.sort_by_key(|pk| people[*pk].first);
                    let order: Vec<PublicKey> = order.into_iter().copied().collect();
                    let count = |likers: &[PublicKey]| {
                        Counted::new(likers, &me, &web, &mutes, &reading, &known)
                    };
                    let all = count(&order);
                    out.unknown += all.unknown;
                    out.muted += all.muted;
                    if all.count == 0 {
                        continue;
                    }
                    let mut news = order.clone();
                    news.retain(|pk| people[pk].arrived && !people[pk].known);
                    let latest = people
                        .iter()
                        .filter(|(pk, _)| !mutes.author(pk) && !reading.hides(pk, &known))
                        .map(|(_, person)| person.last)
                        .max()
                        .unwrap_or(post.created_at);
                    found.push(Found {
                        post: by_id[&post.id],
                        root,
                        group: group.clone(),
                        all,
                        new: count(&news),
                        latest,
                    });
                }
            }
        }
        found.sort_by(|a, b| b.latest.cmp(&a.latest).then(a.post.id.cmp(&b.post.id)));

        let mut people: Vec<PublicKey> = Vec::new();
        for f in &found {
            people.extend(
                text::mentions(&f.post.content)
                    .into_iter()
                    .map(|(_, pk)| pk),
            );
            people.extend(f.all.named.iter().chain(&f.new.named));
        }
        let names = self.authors_with(&web, people).await?;
        out.posts = found
            .into_iter()
            .map(|f| LikedPost {
                id: f.post.id,
                thread: f.root.id,
                group: f.group,
                subject: subject_tag(f.post)
                    .map(str::to_string)
                    .unwrap_or_else(|| display_subject(f.root)),
                excerpt: text::excerpt(&f.post.content, LIKED_EXCERPT, |linked| match linked {
                    text::Linked::Person(pk) => match names.get(&pk) {
                        Some(person) => format!("@{}", person.name),
                        None => format!("@{}", short_npub(&pk)),
                    },
                    text::Linked::Post(_) => text::A_POST.to_string(),
                }),
                created_at: f.post.created_at,
                liked_at: f.latest,
                new: f.new.count,
                new_people: f.new.named(&names).people,
                likes: f.all.named(&names),
            })
            .collect();
        Ok(out)
    }
}
