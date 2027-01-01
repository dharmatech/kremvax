//! Links from one post to another (spec section 4.4).
//!
//! A post links to another with `nostr:nevent1…` in its text. What the
//! link shows comes from the reader's own store: the subject, the author
//! and how the post starts, never the words around the link. A link to a
//! post that isn't stored here says only that. It is fetched when the
//! reader asks ([`Kremvax::download`]) and not before: a relay learns from
//! the request what they are reading.
//!
//! A link can name relays that have the post. Kremvax asks only the user's
//! own relays, as whoever wrote the link could name one of theirs, to
//! learn the addresses of the people who follow it.

use std::collections::{HashMap, HashSet};

use kremvax_core::{Post, classify, display_subject, subject_tag};
use nostr_sdk::prelude::*;

use crate::Kremvax;
use crate::error::{Error, Result};
use crate::mute::Mutes;
use crate::store::{CHUNK, deletions_filter, replies_filter};
use crate::sync::{Found, RelayPass, RelayReport, SyncOptions};
use crate::text::{self, Linked};
use crate::traffic::Errand;
use crate::trust::TrustWeb;
use crate::view::{LinkedPost, short_npub};

/// Longest start of a post shown over a link to it, in characters.
const LINKED_EXCERPT: usize = 280;

/// What asking the relays for a post brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fetched {
    /// The post is stored here now, in this thread.
    Post { thread: EventId },
    /// The post is stored here now, but no relay has the thread it is in.
    ThreadMissing,
    /// It is something else: a note in another Nostr client, for one.
    NotAPost,
    /// No relay that answered has it.
    NotFound,
}

/// What [`Kremvax::download`] did.
#[derive(Debug, Clone)]
pub struct Downloaded {
    pub fetched: Fetched,
    /// One entry per configured relay, in config order.
    pub relays: Vec<RelayReport>,
}

impl Downloaded {
    /// The relays that could not be reached or didn't answer in full, so
    /// that what they have isn't known.
    pub fn unanswered(&self) -> impl Iterator<Item = &RelayUrl> {
        self.relays
            .iter()
            .filter(|r| !r.connected || !r.problems.is_empty())
            .map(|r| &r.url)
    }
}

impl Kremvax {
    /// The post a link leads to, as a link to it shows it. `None` when it,
    /// or the thread it is in, is not in the local store.
    pub async fn linked_post(&self, id: &EventId) -> Result<Option<LinkedPost>> {
        let (web, mutes) = self.standings().await?;
        Ok(self.linked_among(&web, &mutes, [*id]).await?.remove(id))
    }

    /// Those of the posts `ids` that are stored here, as links to them show
    /// them.
    pub(crate) async fn linked_among(
        &self,
        web: &TrustWeb,
        mutes: &Mutes,
        ids: impl IntoIterator<Item = EventId>,
    ) -> Result<HashMap<EventId, LinkedPost>> {
        let ids: HashSet<EventId> = ids.into_iter().collect();
        let mut found: Vec<(Event, Event)> = Vec::new();
        for id in &ids {
            let root = match self.find_root(id).await {
                Ok(root) => root,
                Err(Error::NotFound(_) | Error::ThreadMissing(_) | Error::NotAPost(_)) => continue,
                Err(e) => return Err(e),
            };
            if let Some(event) = self.store.event(id).await? {
                found.push((event, root));
            }
        }
        if found.is_empty() {
            return Ok(HashMap::new());
        }

        let events: Vec<&Event> = found.iter().flat_map(|(e, root)| [e, root]).collect();
        let deleted = self.deleted_among(&events).await?;
        let mut people: Vec<PublicKey> = Vec::new();
        for (event, _) in &found {
            people.push(event.pubkey);
            people.extend(text::mentions(&event.content).into_iter().map(|(_, pk)| pk));
        }
        let names = self.authors_with(web, people).await?;

        let mut out = HashMap::new();
        for (event, root) in &found {
            let Some(Post::Thread { group }) = classify(root) else {
                continue;
            };
            let gone = deleted.contains(&event.id);
            let subject = match subject_tag(event) {
                Some(subject) if !gone => subject.to_string(),
                _ if deleted.contains(&root.id) => "(deleted)".to_string(),
                _ => display_subject(root),
            };
            let excerpt = if gone {
                String::new()
            } else {
                text::excerpt(&event.content, LINKED_EXCERPT, |linked| match linked {
                    Linked::Person(pk) => match names.get(&pk) {
                        Some(person) => format!("@{}", person.name),
                        None => format!("@{}", short_npub(&pk)),
                    },
                    Linked::Post(_) => text::A_POST.to_string(),
                })
            };
            out.insert(
                event.id,
                LinkedPost {
                    id: event.id,
                    thread: root.id,
                    group,
                    subject,
                    author: names[&event.pubkey].clone(),
                    created_at: event.created_at,
                    excerpt,
                    deleted: gone,
                    muted: mutes.author(&event.pubkey),
                },
            );
        }
        Ok(out)
    }

    /// Ask the user's relays for a post, and for the thread it is in, with
    /// default options.
    pub async fn download(&self, id: &EventId) -> Result<Downloaded> {
        self.download_with(id, &SyncOptions::default()).await
    }

    /// Ask the user's relays for a post that isn't stored here, such as one
    /// a post links to, and for the thread it is in: its first post, every
    /// reply, what their authors deleted, and the names of those who wrote
    /// them. It is a few requests to each relay. Sync positions don't move,
    /// and the user isn't subscribed to the group.
    pub async fn download_with(&self, id: &EventId, opts: &SyncOptions) -> Result<Downloaded> {
        let (line, mut relays) = self.connect(opts).await?;
        let fetched = self
            .download_inner(&line.client, id, opts, &mut relays)
            .await;
        self.hang_up(line, Errand::Download, &mut relays).await;
        Ok(Downloaded {
            fetched: fetched?,
            relays,
        })
    }

    async fn download_inner(
        &self,
        client: &Client,
        id: &EventId,
        opts: &SyncOptions,
        relays: &mut [RelayReport],
    ) -> Result<Fetched> {
        let mut found = Found::default();
        let mut something_else = false;

        // The post, and the first post of its thread.
        for report in relays.iter_mut().filter(|r| r.connected) {
            let url = report.url.clone();
            let mut pass = RelayPass {
                kremvax: self,
                client,
                url: &url,
                opts,
                report,
                found: &mut found,
                followed: None,
                group: None,
            };
            if !self.store.has(id).await? {
                let (events, _) = pass.fetch(Filter::new().id(*id)).await;
                something_else |= events.iter().any(|e| classify(e).is_none());
                pass.accept(events).await?;
            }
            if let Some(post) = self.store.event(id).await? {
                pass.fetch_missing(vec![post]).await?;
            }
            if self.find_root(id).await.is_ok() {
                break;
            }
        }
        let thread = match self.find_root(id).await {
            Ok(root) => root.id,
            Err(Error::NotFound(_)) if !something_else => return Ok(Fetched::NotFound),
            Err(Error::NotFound(_) | Error::NotAPost(_)) => return Ok(Fetched::NotAPost),
            Err(Error::ThreadMissing(_)) => return Ok(Fetched::ThreadMissing),
            Err(e) => return Err(e),
        };

        // The rest of the thread, of which each relay may have a part, and
        // then what was deleted, which a relay may know of a post it lacks.
        self.fetch_all(
            client,
            opts,
            relays,
            vec![replies_filter(&[thread])],
            &mut found,
        )
        .await?;
        let mut posts: Vec<EventId> = vec![thread];
        posts.extend(self.store.replies_to(&[thread]).await?.iter().map(|e| e.id));
        let requests = posts.chunks(CHUNK).map(deletions_filter).collect();
        self.fetch_all(client, opts, relays, requests, &mut found)
            .await?;
        self.fetch_profiles(client, opts, relays, found.people)
            .await?;
        Ok(Fetched::Post { thread })
    }
}
