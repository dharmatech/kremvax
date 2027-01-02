//! Who has posted in the groups stored here, by their first post: how many
//! there are, and who came when.
//!
//! This reads the local store and asks no relay anything, so it knows only
//! of the posts stored here. Times are those the authors gave their posts.
//! It goes by the same rules as [`Kremvax::posts`]: whoever is listed has
//! as many posts here as [`PostQuery::by`](crate::PostQuery::by) finds.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};

use kremvax_core::GroupName;
use nostr_sdk::prelude::*;

use crate::error::Result;
use crate::explore::keeps;
use crate::posts::{ThreadPost, thread_posts};
use crate::reading::Reading;
use crate::view::{ListedPerson, PeopleList};
use crate::{Kremvax, build_trees};

/// Which people to list. The default is everyone who has posted in any
/// group stored here, followed or not, the user included.
#[derive(Debug, Clone, Default)]
pub struct PeopleQuery {
    /// Only people who posted in this group and the groups under it, and
    /// only what they posted there.
    pub prefix: Option<GroupName>,
    /// Count posts by people the user muted and posts in threads they
    /// muted, too, and so list those who wrote no others.
    pub muted: bool,
}

/// What became of one person's posts.
enum Verdict<'a> {
    Listed(Vec<ThreadPost<'a>>),
    Deleted,
    Muted,
    Hidden,
}

/// Whether someone who wrote `posts` is listed, and the posts that count.
///
/// The reading mode judges posts, and may hide one and show another of the
/// same person, whom someone trusted answered in one thread only. Then all
/// of them count, since the user can see who wrote them.
fn verdict(mut posts: Vec<ThreadPost>, with_muted: bool) -> Verdict {
    posts.retain(|p| !p.deleted);
    if posts.is_empty() {
        return Verdict::Deleted;
    }
    posts.retain(|p| with_muted || !p.muted);
    if posts.is_empty() {
        return Verdict::Muted;
    }
    if posts.iter().all(|p| p.hidden) {
        return Verdict::Hidden;
    }
    Verdict::Listed(posts)
}

impl Kremvax {
    /// The people who wrote the posts stored locally that `query` asks
    /// for, whoever posted first first. Reads only the local store.
    pub async fn people(&self, query: &PeopleQuery) -> Result<PeopleList> {
        let followed: HashSet<GroupName> = self.subscriptions()?.into_iter().collect();
        let comments = self.store.comments().await?;
        let by_id: HashMap<EventId, &Event> = comments.iter().map(|e| (e.id, e)).collect();
        let trees = build_trees(&comments, |_, group| {
            let within = query.prefix.as_ref().is_none_or(|p| group.is_within(p));
            within && keeps(group, &followed)
        });
        let taken_back = self.store.deletion_requests().await?;
        let (web, mutes) = self.standings().await?;
        let reading = Reading::new(self.reading_mode(), self.public_key(), &web, &mutes);

        let mut wrote: HashMap<PublicKey, Vec<ThreadPost>> = HashMap::new();
        for post in thread_posts(&trees, &by_id, &taken_back, &reading, &mutes) {
            wrote.entry(post.post.pubkey).or_default().push(post);
        }
        let (mut muted, mut unknown, mut deleted) = (0, 0, 0);
        let mut found = Vec::new();
        for (pubkey, posts) in wrote {
            match verdict(posts, query.muted) {
                Verdict::Listed(posts) => found.push((pubkey, posts)),
                Verdict::Deleted => deleted += 1,
                Verdict::Muted => muted += 1,
                Verdict::Hidden => unknown += 1,
            }
        }

        let authors = found.iter().map(|(pubkey, _)| *pubkey);
        let names = self.authors_with(&web, authors).await?;
        let mut people: Vec<ListedPerson> = found
            .into_iter()
            .map(|(pubkey, mut posts)| {
                posts.sort_by_key(|p| p.post.created_at);
                let groups: BTreeSet<&GroupName> = posts.iter().map(|p| p.group).collect();
                ListedPerson {
                    author: names[&pubkey].clone(),
                    posts: posts.len(),
                    first_post_at: posts[0].post.created_at,
                    last_post_at: posts[posts.len() - 1].post.created_at,
                    groups: groups.into_iter().cloned().collect(),
                    muted: posts.iter().all(|p| p.muted),
                }
            })
            .collect();
        // In the same second, whoever wrote more, and then by key, so that
        // the order is always the same.
        people.sort_by_key(|p| (p.first_post_at, Reverse(p.posts), p.author.pubkey));
        Ok(PeopleList {
            people,
            muted,
            unknown,
            deleted,
            mode: reading.mode,
        })
    }
}
