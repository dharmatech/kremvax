//! Phase 3 discovery spike: a read-only survey of public relays.
//!
//! It sends only REQ, COUNT and CLOSE messages, never EVENT or AUTH, so it
//! cannot publish anything. What it found is in docs/phase-3-design.md.
//!
//! ```text
//! discovery-spike survey RELAY...      hashtag communities, Kremvax-style
//!                                      `t` queries, lists, COUNT support
//! discovery-spike wot SEED PROFILES hashtag|comments
//!                                      follow-graph measurements: authors of
//!                                      hashtag communities (or of any kind
//!                                      1111 comment in the last week) on
//!                                      SEED, their follow lists from PROFILES
//! discovery-spike pow BITS...          time NIP-13 mining of a typical post
//! discovery-spike count RELAY FILTER   one NIP-45 COUNT, FILTER as JSON
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use nostr::nips::nip13::SingleThreadPow;
use nostr::prelude::{Event, EventId, Keys, Kind, PublicKey, Tag, Timestamp, UnsignedEvent};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

const TIMEOUT: Duration = Duration::from_secs(15);
/// The `limit` on every request, as in Kremvax.
const PAGE: usize = 500;
/// A response this large may have been cut short (spec section 7).
const PAGE_CHECK: usize = 20;
const DAY: u64 = 86_400;
/// Ids or authors per filter.
const CHUNK: usize = 200;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

// --- Talking to a relay ------------------------------------------------------

struct Conn {
    ws: Ws,
    next: u64,
    bytes: usize,
    notices: Vec<String>,
    auth_challenge: bool,
    eose_hints: BTreeMap<String, usize>,
}

#[derive(Default)]
struct Page {
    events: Vec<Event>,
    invalid: usize,
    closed: Option<String>,
    timed_out: bool,
}

#[derive(Default)]
struct Fetch {
    events: Vec<Event>,
    pages: usize,
    invalid: usize,
    complete: bool,
    problem: Option<String>,
}

impl Fetch {
    fn status(&self) -> String {
        let mut s = format!("{} events, {} pages", self.events.len(), self.pages);
        if self.invalid > 0 {
            s += &format!(", {} invalid", self.invalid);
        }
        match (&self.problem, self.complete) {
            (Some(p), _) => s += &format!(", stopped: {p}"),
            (None, true) => s += ", complete",
            (None, false) => s += ", page cap reached (more exist)",
        }
        s
    }

    fn span(&self) -> String {
        let oldest = self.events.iter().map(|e| e.created_at.as_secs()).min();
        let newest = self.events.iter().map(|e| e.created_at.as_secs()).max();
        match (oldest, newest) {
            (Some(o), Some(n)) => format!(
                "newest {} days old, oldest {} days old",
                (now().saturating_sub(n)) / DAY,
                (now().saturating_sub(o)) / DAY
            ),
            _ => "none".into(),
        }
    }
}

impl Conn {
    async fn open(url: &str) -> Result<Conn, String> {
        let (ws, _) = tokio::time::timeout(TIMEOUT, connect_async(url))
            .await
            .map_err(|_| "connect timed out".to_string())?
            .map_err(|e| e.to_string())?;
        Ok(Conn {
            ws,
            next: 0,
            bytes: 0,
            notices: vec![],
            auth_challenge: false,
            eose_hints: BTreeMap::new(),
        })
    }

    fn sub_id(&mut self) -> String {
        self.next += 1;
        format!("k{}", self.next)
    }

    async fn send(&mut self, v: Value) -> Result<(), String> {
        self.ws
            .send(Message::Text(v.to_string().into()))
            .await
            .map_err(|e| e.to_string())
    }

    /// The next relay message, or None on timeout or close.
    async fn recv(&mut self, deadline: Instant) -> Option<Value> {
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            let msg = match tokio::time::timeout(left, self.ws.next()).await {
                Ok(Some(Ok(m))) => m,
                _ => return None,
            };
            match msg {
                Message::Text(t) => {
                    self.bytes += t.len();
                    let Ok(v) = serde_json::from_str::<Value>(&t) else {
                        continue;
                    };
                    match v.get(0).and_then(Value::as_str) {
                        Some("NOTICE") => {
                            self.notices.push(v[1].as_str().unwrap_or("").to_string())
                        }
                        Some("AUTH") => self.auth_challenge = true,
                        _ => return Some(v),
                    }
                }
                Message::Close(_) => return None,
                _ => {}
            }
        }
    }

    /// One request, up to EOSE.
    async fn req(&mut self, filter: &Value) -> Page {
        let id = self.sub_id();
        let mut page = Page::default();
        if self.send(json!(["REQ", id, filter])).await.is_err() {
            page.timed_out = true;
            return page;
        }
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let Some(v) = self.recv(deadline).await else {
                page.timed_out = true;
                break;
            };
            if v.get(1).and_then(Value::as_str) != Some(id.as_str()) {
                continue;
            }
            match v[0].as_str() {
                Some("EVENT") => match serde_json::from_value::<Event>(v[2].clone()) {
                    Ok(e) if e.verify().is_ok() => page.events.push(e),
                    _ => page.invalid += 1,
                },
                Some("EOSE") => {
                    if let Some(hints) = v.get(2).and_then(Value::as_array) {
                        for h in hints {
                            *self.eose_hints.entry(h.to_string()).or_default() += 1;
                        }
                    }
                    break;
                }
                Some("CLOSED") => {
                    page.closed = Some(v[2].as_str().unwrap_or("").to_string());
                    break;
                }
                _ => {}
            }
        }
        if page.closed.is_none() {
            let _ = self.send(json!(["CLOSE", id])).await;
        }
        page
    }

    /// Every event matching `filter`, paging as the Kremvax spec does
    /// (section 7), for at most `max_pages` requests.
    async fn fetch(&mut self, filter: &Value, max_pages: usize) -> Fetch {
        let mut out = Fetch::default();
        let mut seen = HashSet::new();
        let mut until: Option<u64> = None;
        for _ in 0..max_pages {
            let mut f = filter.clone();
            f["limit"] = json!(PAGE);
            if let Some(u) = until {
                f["until"] = json!(u);
            }
            let page = self.req(&f).await;
            out.pages += 1;
            out.invalid += page.invalid;
            if page.timed_out {
                out.problem = Some("timed out".into());
                break;
            }
            if let Some(r) = page.closed {
                out.problem = Some(format!("CLOSED: {r}"));
                break;
            }
            let n = page.events.len();
            let oldest = page.events.iter().map(|e| e.created_at.as_secs()).min();
            let mut fresh = 0;
            for e in page.events {
                if seen.insert(e.id) {
                    out.events.push(e);
                    fresh += 1;
                }
            }
            if n < PAGE_CHECK {
                out.complete = true;
                break;
            }
            let oldest = oldest.unwrap();
            until = Some(if fresh == 0 {
                oldest.saturating_sub(1)
            } else {
                oldest
            });
        }
        out
    }

    /// Events by many authors or ids, `CHUNK` per filter.
    async fn fetch_chunked(
        &mut self,
        base: &Value,
        key: &str,
        values: &[String],
        max_pages: usize,
    ) -> Fetch {
        let mut out = Fetch {
            complete: true,
            ..Fetch::default()
        };
        for chunk in values.chunks(CHUNK) {
            let mut f = base.clone();
            f[key] = json!(chunk);
            let r = self.fetch(&f, max_pages).await;
            out.pages += r.pages;
            out.invalid += r.invalid;
            out.complete &= r.complete;
            if r.problem.is_some() {
                out.problem = r.problem;
            }
            out.events.extend(r.events);
        }
        out
    }

    async fn count(&mut self, filter: &Value) -> String {
        let id = self.sub_id();
        let notices = self.notices.len();
        if self.send(json!(["COUNT", id, filter])).await.is_err() {
            return "send failed".into();
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let Some(v) = self.recv(deadline).await else {
                let notice = self.notices[notices..].join(" | ");
                return format!("no answer; notices: {notice:?}");
            };
            if v.get(1).and_then(Value::as_str) != Some(id.as_str()) {
                continue;
            }
            return match v[0].as_str() {
                Some("COUNT") => v[2].to_string(),
                Some("CLOSED") => format!("CLOSED: {}", v[2].as_str().unwrap_or("")),
                other => format!("unexpected {other:?}"),
            };
        }
    }
}

// --- Reading events ------------------------------------------------------------

fn values<'a>(e: &'a Event, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    e.tags.iter().filter_map(move |t| {
        let s = t.as_slice();
        if s.first().map(String::as_str) == Some(name) {
            s.get(1).map(String::as_str)
        } else {
            None
        }
    })
}

fn first<'a>(e: &'a Event, name: &'a str) -> Option<&'a str> {
    values(e, name).next()
}

fn has(e: &Event, name: &str) -> bool {
    e.tags
        .iter()
        .any(|t| t.as_slice().first().map(String::as_str) == Some(name))
}

/// Leading zero bits of the id (NIP-13).
fn pow(e: &Event) -> u32 {
    let mut n = 0;
    for b in e.id.as_bytes() {
        if *b == 0 {
            n += 8;
        } else {
            n += b.leading_zeros();
            break;
        }
    }
    n
}

fn top<K: Clone + Ord>(counts: &HashMap<K, usize>, n: usize) -> Vec<(K, usize)> {
    let mut v: Vec<(K, usize)> = counts.iter().map(|(k, c)| (k.clone(), *c)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

fn pct(part: usize, whole: usize) -> String {
    if whole == 0 {
        "-".into()
    } else {
        format!("{:.0}%", 100.0 * part as f64 / whole as f64)
    }
}

fn quantile(sorted: &[usize], q: f64) -> usize {
    if sorted.is_empty() {
        0
    } else {
        sorted[((sorted.len() - 1) as f64 * q).round() as usize]
    }
}

/// The newest event per author (and `d` tag), as relays should keep for
/// replaceable events. Some relays keep old versions.
fn newest_per_author(events: Vec<Event>) -> Vec<Event> {
    let mut by: HashMap<(PublicKey, String), Event> = HashMap::new();
    for e in events {
        let key = (e.pubkey, first(&e, "d").unwrap_or("").to_string());
        match by.get(&key) {
            Some(old) if old.created_at >= e.created_at => {}
            _ => {
                by.insert(key, e);
            }
        }
    }
    by.into_values().collect()
}

// --- Survey ----------------------------------------------------------------------

#[derive(Default)]
struct GroupStat {
    threads: usize,
    strict_replies: usize,
    replies: usize,
    authors: HashSet<PublicKey>,
}

struct Topical {
    /// Posts per author.
    authors: HashMap<PublicKey, usize>,
    top_group: Option<String>,
}

/// Hashtag-rooted kind 1111 comments: the open topical communities draft,
/// and Kremvax, in the wild.
async fn topical(c: &mut Conn, days: u64, max_pages: usize) -> Topical {
    let since = now() - days * DAY;
    let r = c
        .fetch(
            &json!({"kinds": [1111], "#K": ["#"], "since": since}),
            max_pages,
        )
        .await;
    println!("### Hashtag-rooted comments (kind 1111, `#K: [\"#\"]`), last {days} days\n");
    println!("- fetched: {} ({})", r.status(), r.span());

    let mut groups: HashMap<String, GroupStat> = HashMap::new();
    let mut threads: Vec<(EventId, String, u64)> = vec![];
    let mut kinds = (0, 0, 0); // thread, strict reply, other
    let mut authors: HashMap<PublicKey, usize> = HashMap::new();
    let mut nonce = 0;
    let mut pow_hist: BTreeMap<&str, usize> = BTreeMap::new();
    let mut targets: HashMap<String, usize> = HashMap::new();
    let mut clients: HashMap<String, usize> = HashMap::new();
    let mut with_client = 0;
    let (mut with_t, mut t_matches, mut dotted_t) = (0, 0, 0);
    let mut with_subject = 0;
    let mut extra_i = 0;

    for e in &r.events {
        *authors.entry(e.pubkey).or_default() += 1;
        let i = first(e, "I").filter(|i| i.starts_with('#'));
        let is_thread = i.is_some() && !has(e, "E") && !has(e, "e");
        let is_strict = i.is_some() && !has(e, "E") && has(e, "e");
        if let Some(i) = i {
            let g = groups.entry(i.to_string()).or_default();
            g.authors.insert(e.pubkey);
            if is_thread {
                g.threads += 1;
                threads.push((e.id, i.to_string(), e.created_at.as_secs()));
            } else if is_strict {
                g.strict_replies += 1;
            }
        }
        if values(e, "I").count() > 1 {
            extra_i += 1;
        }
        match (is_thread, is_strict) {
            (true, _) => kinds.0 += 1,
            (_, true) => kinds.1 += 1,
            _ => kinds.2 += 1,
        }
        if let Some(n) = e
            .tags
            .iter()
            .find(|t| t.as_slice().first().map(String::as_str) == Some("nonce"))
        {
            nonce += 1;
            if let Some(t) = n.as_slice().get(2) {
                *targets.entry(t.clone()).or_default() += 1;
            }
        }
        let bucket = match pow(e) {
            0..=7 => "0-7 bits",
            8..=15 => "8-15 bits",
            16..=19 => "16-19 bits",
            20..=23 => "20-23 bits",
            _ => "24+ bits",
        };
        *pow_hist.entry(bucket).or_default() += 1;
        if let Some(cl) = first(e, "client") {
            with_client += 1;
            *clients.entry(cl.to_string()).or_default() += 1;
        }
        if is_thread {
            if has(e, "subject") || has(e, "title") {
                with_subject += 1;
            }
            let ts: Vec<&str> = values(e, "t").collect();
            if !ts.is_empty() {
                with_t += 1;
            }
            if let Some(i) = i
                && ts.iter().any(|t| t.eq_ignore_ascii_case(&i[1..]))
            {
                t_matches += 1;
            }
            if ts.iter().any(|t| t.contains('.')) {
                dotted_t += 1;
            }
        }
    }

    let total = r.events.len();
    println!(
        "- threads (I tag, no E/e): {}; strict NIP-22 replies (I and e, no E): {}; other: {}",
        kinds.0, kinds.1, kinds.2
    );
    println!("- events with more than one `I` tag: {extra_i}");
    println!(
        "- threads with a subject or title tag: {} of {}",
        with_subject, kinds.0
    );
    println!(
        "- threads with `t` tags: {} ({} include the group's own name, {} have a dotted `t`)",
        with_t, t_matches, dotted_t
    );
    println!(
        "- distinct groups: {}; with a dot in the name: {}",
        groups.len(),
        groups.keys().filter(|g| g.contains('.')).count()
    );
    let mut per_author: Vec<usize> = authors.values().copied().collect();
    per_author.sort_unstable();
    let top10: usize = per_author.iter().rev().take(10).sum();
    println!(
        "- distinct authors: {}; median posts per author {}, max {}; the 10 busiest authors wrote {} of the posts",
        authors.len(),
        quantile(&per_author, 0.5),
        per_author.last().copied().unwrap_or(0),
        pct(top10, total)
    );
    println!(
        "- NIP-13: {} of {} carry a nonce tag; leading zero bits: {:?}; committed targets: {:?}",
        nonce,
        total,
        pow_hist,
        top(&targets, 6)
    );
    println!(
        "- NIP-89 client tag: {} of {} ({}); clients: {:?}",
        with_client,
        total,
        pct(with_client, total),
        top(&clients, 8)
    );

    // Replies in the draft's style (E = thread) to threads of the last 30 days.
    let recent: Vec<String> = threads
        .iter()
        .filter(|t| t.2 >= now() - 30 * DAY)
        .take(2000)
        .map(|t| t.0.to_hex())
        .collect();
    let group_of: HashMap<String, String> = threads
        .iter()
        .map(|t| (t.0.to_hex(), t.1.clone()))
        .collect();
    let rr = c
        .fetch_chunked(&json!({"kinds": [1111]}), "#E", &recent, 6)
        .await;
    let mut answered = HashSet::new();
    for e in &rr.events {
        if let Some(root) = first(e, "E")
            && let Some(g) = group_of.get(root)
        {
            answered.insert(root.to_string());
            let stat = groups.get_mut(g).unwrap();
            stat.replies += 1;
            stat.authors.insert(e.pubkey);
            *authors.entry(e.pubkey).or_default() += 1;
        }
    }
    println!(
        "- replies (`#E`) to the {} threads of the last 30 days: {} ({}); threads with at least one reply: {}",
        recent.len(),
        rr.events.len(),
        rr.status(),
        answered.len()
    );

    let mut ranked: Vec<(&String, &GroupStat)> = groups.iter().collect();
    ranked.sort_by(|a, b| {
        (b.1.threads + b.1.strict_replies + b.1.replies)
            .cmp(&(a.1.threads + a.1.strict_replies + a.1.replies))
            .then_with(|| a.0.cmp(b.0))
    });
    println!(
        "\nBusiest groups (threads / strict replies / replies to recent threads / distinct authors):\n"
    );
    for (g, s) in ranked.iter().take(30) {
        println!(
            "    {:<32} {:>5} {:>5} {:>5} {:>5}",
            g,
            s.threads,
            s.strict_replies,
            s.replies,
            s.authors.len()
        );
    }
    let dotted: Vec<&&String> = ranked
        .iter()
        .map(|(g, _)| g)
        .filter(|g| g.contains('.'))
        .take(30)
        .collect();
    println!("\nDotted group names seen: {dotted:?}\n");

    Topical {
        authors,
        top_group: ranked.first().map(|(g, _)| g.to_string()),
    }
}

/// What a Kremvax-style `#t` query returns.
async fn t_queries(c: &mut Conn) {
    println!("### `#t` queries on kind 1111 (Kremvax's \"everything under\" filter)\n");
    for t in [
        "comp",
        "comp.lang",
        "sci",
        "rec",
        "test.kremvax",
        "nostr",
        "linux",
        "bitcoin",
    ] {
        let r = c.fetch(&json!({"kinds": [1111], "#t": [t]}), 4).await;
        let (mut kremvax_style, mut other_root, mut no_root) = (0, 0, 0);
        for e in &r.events {
            match first(e, "I") {
                Some(i) if i.starts_with('#') => {
                    let g = &i[1..];
                    if g == t || g.starts_with(&format!("{t}.")) {
                        kremvax_style += 1;
                    } else {
                        other_root += 1;
                    }
                }
                Some(_) => other_root += 1,
                None => no_root += 1,
            }
        }
        println!(
            "- `{t}`: {}; rooted in `{t}` or below it: {kremvax_style}, rooted elsewhere: {other_root}, no `I` (replies or other scopes): {no_root}",
            r.status()
        );
    }
    println!();
}

struct ListSpec {
    kind: u16,
    label: &'static str,
    pages: usize,
    /// The tag whose values are worth ranking.
    rank_tag: Option<&'static str>,
}

async fn lists(c: &mut Conn) {
    println!("### Lists and related events\n");
    let specs = [
        ListSpec {
            kind: 10073,
            label: "community subscriptions (Damus draft)",
            pages: 10,
            rank_tag: Some("I"),
        },
        ListSpec {
            kind: 10015,
            label: "interests (NIP-51)",
            pages: 6,
            rank_tag: Some("t"),
        },
        ListSpec {
            kind: 30015,
            label: "interest sets (NIP-51)",
            pages: 4,
            rank_tag: Some("t"),
        },
        ListSpec {
            kind: 10000,
            label: "mute lists (NIP-51)",
            pages: 2,
            rank_tag: None,
        },
        ListSpec {
            kind: 30029,
            label: "mute sets (NIP-51)",
            pages: 2,
            rank_tag: None,
        },
        ListSpec {
            kind: 10026,
            label: "subscribed mute sets (NIP-51)",
            pages: 2,
            rank_tag: None,
        },
        ListSpec {
            kind: 10004,
            label: "communities lists (NIP-72)",
            pages: 2,
            rank_tag: None,
        },
        ListSpec {
            kind: 34550,
            label: "community definitions (NIP-72)",
            pages: 4,
            rank_tag: None,
        },
        ListSpec {
            kind: 10009,
            label: "simple groups lists (NIP-29)",
            pages: 2,
            rank_tag: None,
        },
        ListSpec {
            kind: 10040,
            label: "trusted providers (NIP-85)",
            pages: 2,
            rank_tag: None,
        },
    ];
    for s in specs {
        let r = c.fetch(&json!({"kinds": [s.kind]}), s.pages).await;
        let span = r.span();
        let status = r.status();
        let events = newest_per_author(r.events);
        let n = events.len();
        let authors: HashSet<PublicKey> = events.iter().map(|e| e.pubkey).collect();
        let encrypted = events.iter().filter(|e| !e.content.is_empty()).count();
        let nip04 = events.iter().filter(|e| e.content.contains("?iv=")).count();
        let mut tag_names: HashMap<String, usize> = HashMap::new();
        for e in &events {
            let names: HashSet<&str> = e
                .tags
                .iter()
                .filter_map(|t| t.as_slice().first().map(String::as_str))
                .collect();
            for name in names {
                *tag_names.entry(name.to_string()).or_default() += 1;
            }
        }
        println!("- kind {} {}: {} ({})", s.kind, s.label, status, span);
        println!(
            "  - {} current lists from {} authors; non-empty content (private items): {} ({} NIP-04 style); lists having each tag: {:?}",
            n,
            authors.len(),
            pct(encrypted, n),
            nip04,
            top(&tag_names, 8)
        );
        if s.kind == 10000 {
            let mut p: Vec<usize> = events.iter().map(|e| values(e, "p").count()).collect();
            p.sort_unstable();
            println!(
                "  - public `p` entries per list: median {}, p90 {}; lists with no public entries: {}",
                quantile(&p, 0.5),
                quantile(&p, 0.9),
                pct(p.iter().filter(|x| **x == 0).count(), n)
            );
        }
        if let Some(tag) = s.rank_tag {
            let mut counts: HashMap<String, usize> = HashMap::new();
            let mut sizes: Vec<usize> = vec![];
            let mut dotted = 0;
            for e in &events {
                let vals: HashSet<String> = values(e, tag).map(|v| v.to_lowercase()).collect();
                sizes.push(vals.len());
                for v in vals {
                    if v.contains('.') {
                        dotted += 1;
                    }
                    *counts.entry(v).or_default() += 1;
                }
            }
            sizes.sort_unstable();
            println!(
                "  - `{tag}` values per list: median {}, p90 {}; distinct values {}; dotted values {}; top: {:?}",
                quantile(&sizes, 0.5),
                quantile(&sizes, 0.9),
                counts.len(),
                dotted,
                top(&counts, 20)
            );
        }
    }
    // Labels attaching hashtags (NIP-32 `L` = `#t`), and approvals (NIP-72).
    for (label, filter) in [
        (
            "kind 1985 labels with `L` = `#t` (NIP-32)",
            json!({"kinds": [1985], "#L": ["#t"]}),
        ),
        (
            "kind 4550 community approvals (NIP-72), last 90 days",
            json!({"kinds": [4550], "since": now() - 90 * DAY}),
        ),
    ] {
        let r = c.fetch(&filter, 4).await;
        let authors: HashSet<PublicKey> = r.events.iter().map(|e| e.pubkey).collect();
        println!(
            "- {label}: {} ({}); {} authors",
            r.status(),
            r.span(),
            authors.len()
        );
    }
    println!();
}

async fn counts(c: &mut Conn, top_group: Option<&str>) {
    println!("### NIP-45 COUNT\n");
    let mut filters = vec![
        json!({"kinds": [1111], "#K": ["#"]}),
        json!({"kinds": [1111], "#t": ["comp"]}),
        json!({"kinds": [10073]}),
        json!({"kinds": [10015]}),
    ];
    if let Some(g) = top_group {
        filters.push(json!({"kinds": [1111], "#I": [g]}));
        filters.push(json!({"kinds": [1111], "#I": [g], "since": now() - 30 * DAY}));
    }
    for f in filters {
        let answer = c.count(&f).await;
        println!("- `{f}` -> {answer}");
    }
    println!();
}

async fn survey(relay: &str) {
    println!("## {relay}\n");
    let mut c = match Conn::open(relay).await {
        Ok(c) => c,
        Err(e) => {
            println!("could not connect: {e}\n");
            return;
        }
    };
    let started = Instant::now();
    let t = topical(&mut c, 90, 40).await;
    t_queries(&mut c).await;
    lists(&mut c).await;
    counts(&mut c, t.top_group.as_deref()).await;
    println!(
        "Connection: {:.0} s, {:.1} MB received, AUTH challenge sent: {}, EOSE hints (NIP-67): {:?}, notices: {:?}\n",
        started.elapsed().as_secs_f64(),
        c.bytes as f64 / 1e6,
        c.auth_challenge,
        c.eose_hints,
        c.notices.iter().take(5).collect::<Vec<_>>()
    );
}

// --- Web of trust ------------------------------------------------------------------

fn follows(e: &Event) -> HashSet<String> {
    values(e, "p")
        .filter(|p| p.len() == 64)
        .map(str::to_string)
        .collect()
}

async fn wot(seed: &str, profiles: &str, sample: &str) {
    println!("## Follow graph: {sample} authors on {seed}, lists from {profiles}\n");
    let mut s = match Conn::open(seed).await {
        Ok(c) => c,
        Err(e) => return println!("could not connect to {seed}: {e}"),
    };
    let t = if sample == "comments" {
        let r = s
            .fetch(&json!({"kinds": [1111], "since": now() - 7 * DAY}), 10)
            .await;
        println!(
            "- kind 1111 comments of the last 7 days: {} ({})",
            r.status(),
            r.span()
        );
        let mut authors: HashMap<PublicKey, usize> = HashMap::new();
        for e in &r.events {
            *authors.entry(e.pubkey).or_default() += 1;
        }
        Topical {
            authors,
            top_group: None,
        }
    } else {
        topical(&mut s, 90, 40).await
    };
    drop(s);
    let mut c = match Conn::open(profiles).await {
        Ok(c) => c,
        Err(e) => return println!("could not connect to {profiles}: {e}"),
    };
    let authors: Vec<String> = t.authors.keys().map(|p| p.to_hex()).collect();
    let set: HashSet<String> = authors.iter().cloned().collect();
    let set = &set;
    let total_posts: usize = t.authors.values().sum();

    let b0 = c.bytes;
    let k3 = c
        .fetch_chunked(&json!({"kinds": [3]}), "authors", &authors, 2)
        .await;
    let k3_bytes = c.bytes - b0;
    let k3 = newest_per_author(k3.events);
    let k0 = c
        .fetch_chunked(&json!({"kinds": [0]}), "authors", &authors, 2)
        .await;
    let k0 = newest_per_author(k0.events);
    let k10000 = c
        .fetch_chunked(&json!({"kinds": [10000]}), "authors", &authors, 2)
        .await;
    let k10000 = newest_per_author(k10000.events);

    let graph: HashMap<String, HashSet<String>> =
        k3.iter().map(|e| (e.pubkey.to_hex(), follows(e))).collect();
    let with_profile: HashSet<String> = k0.iter().map(|e| e.pubkey.to_hex()).collect();
    let mut sizes: Vec<usize> = graph.values().map(HashSet::len).collect();
    sizes.sort_unstable();
    let followed_in_set: HashSet<&String> = graph
        .iter()
        .flat_map(|(a, f)| f.iter().filter(move |p| *p != a && set.contains(*p)))
        .collect();
    let bare: Vec<&String> = authors
        .iter()
        .filter(|a| !graph.contains_key(*a) && !with_profile.contains(*a))
        .collect();
    let bare_posts: usize = bare
        .iter()
        .map(|a| t.authors[&PublicKey::from_hex(a).unwrap()])
        .sum();

    println!("- authors: {}", authors.len());
    println!(
        "- with a follow list (kind 3): {} ({}); {:.1} MB for all of them",
        graph.len(),
        pct(graph.len(), authors.len()),
        k3_bytes as f64 / 1e6
    );
    println!(
        "- follows per list: median {}, p75 {}, p90 {}, max {}",
        quantile(&sizes, 0.5),
        quantile(&sizes, 0.75),
        quantile(&sizes, 0.9),
        sizes.last().copied().unwrap_or(0)
    );
    println!(
        "- with a profile (kind 0): {}",
        pct(with_profile.len(), authors.len())
    );
    println!(
        "- with a mute list (kind 10000): {}",
        pct(k10000.len(), authors.len())
    );
    println!(
        "- followed by at least one other author in the set: {} ({})",
        followed_in_set.len(),
        pct(followed_in_set.len(), authors.len())
    );
    println!(
        "- with neither a profile nor a follow list: {} ({}), who wrote {} of the posts",
        bare.len(),
        pct(bare.len(), authors.len()),
        pct(bare_posts, total_posts)
    );

    // The cost of a two-hop web of trust from a few typical people.
    let mut by_size: Vec<(&String, usize)> = graph.iter().map(|(a, f)| (a, f.len())).collect();
    by_size.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
    let picks: Vec<(&str, f64)> = vec![("median", 0.5), ("p75", 0.75), ("p90", 0.9)];
    println!("\nTwo-hop web of trust from three of these authors (by size of follow list):\n");
    for (name, q) in picks {
        if by_size.is_empty() {
            break;
        }
        let (who, n) = by_size[((by_size.len() - 1) as f64 * q).round() as usize];
        let first_hop: Vec<String> = graph[who].iter().cloned().collect();
        let b0 = c.bytes;
        let started = Instant::now();
        let r = c
            .fetch_chunked(&json!({"kinds": [3]}), "authors", &first_hop, 2)
            .await;
        let lists = newest_per_author(r.events);
        let mut two_hop: HashSet<String> = first_hop.iter().cloned().collect();
        for l in &lists {
            two_hop.extend(follows(l));
        }
        let one_hop: HashSet<&String> = graph[who].iter().collect();
        let direct = authors.iter().filter(|a| one_hop.contains(*a)).count();
        println!(
            "  - {name}: direct follows admit {} of the authors ({})",
            direct,
            pct(direct, authors.len())
        );
        let admitted: Vec<&String> = authors.iter().filter(|a| two_hop.contains(*a)).collect();
        let admitted_posts: usize = admitted
            .iter()
            .map(|a| t.authors[&PublicKey::from_hex(a).unwrap()])
            .sum();
        println!(
            "- {name} ({n} follows): {} follow lists, {:.1} MB, {:.0} s; two-hop set {} keys; admits {} of the community authors ({}), who wrote {} of the posts",
            lists.len(),
            (c.bytes - b0) as f64 / 1e6,
            started.elapsed().as_secs_f64(),
            two_hop.len(),
            admitted.len(),
            pct(admitted.len(), authors.len()),
            pct(admitted_posts, total_posts)
        );
    }
    println!();
}

/// How long one core takes to mine a typical reply to `bits` of NIP-13
/// proof of work. Each run mines different content, since mining time
/// varies a lot from one event to the next. Nothing is signed or sent.
async fn pow_timing(bits: u8) {
    let keys = Keys::generate();
    let runs = if bits >= 20 { 8 } else { 20 };
    let mut times = vec![];
    for run in 0..runs {
        let body = format!(
            "Functions first. I only reach for a macro when evaluation order matters, \
             or when I need to introduce new binding forms. (run {run}) "
        )
        .repeat(3);
        let tags = vec![
            Tag::parse(["E", &"a".repeat(64), "", &"b".repeat(64)]).unwrap(),
            Tag::parse(["K", "1111"]).unwrap(),
            Tag::parse(["e", &"c".repeat(64), "", &"d".repeat(64)]).unwrap(),
            Tag::parse(["k", "1111"]).unwrap(),
            Tag::parse(["subject", "Macros vs. functions for DSLs"]).unwrap(),
            Tag::parse(["t", "comp"]).unwrap(),
            Tag::parse(["t", "comp.lang"]).unwrap(),
            Tag::parse(["t", "comp.lang.lisp"]).unwrap(),
        ];
        let unsigned = UnsignedEvent::new(
            keys.public_key(),
            Timestamp::now(),
            Kind::Custom(1111),
            tags,
            body,
        );
        let started = Instant::now();
        let mined = unsigned
            .mine(&SingleThreadPow, std::num::NonZeroU8::new(bits).unwrap())
            .unwrap();
        times.push(started.elapsed().as_secs_f64());
        assert!(mined.id.is_some());
    }
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "- {bits} bits: mean {:.2} s, median {:.2} s, max {:.2} s over {runs} runs on one core; about {:.0} thousand hashes a second",
        mean,
        times[times.len() / 2],
        times[times.len() - 1],
        (1u64 << bits) as f64 / mean / 1000.0
    );
}

#[tokio::main]
async fn main() {
    #[allow(deprecated)]
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("crypto provider");
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("survey") if args.len() > 1 => {
            println!("# Discovery survey, {} UTC (unix {})\n", now() / DAY, now());
            for relay in &args[1..] {
                survey(relay).await;
            }
        }
        Some("wot") if args.len() == 4 => wot(&args[1], &args[2], &args[3]).await,
        Some("count") if args.len() == 3 => {
            let filter: Value = serde_json::from_str(&args[2]).expect("filter JSON");
            match Conn::open(&args[1]).await {
                Ok(mut c) => println!("{} {} -> {}", args[1], filter, c.count(&filter).await),
                Err(e) => println!("{}: could not connect: {e}", args[1]),
            }
        }
        Some("pow") if args.len() > 1 => {
            for bits in &args[1..] {
                pow_timing(bits.parse().expect("bits")).await;
            }
        }
        _ => eprintln!(
            "usage: discovery-spike survey RELAY... | wot SEED PROFILES hashtag|comments | pow BITS... | count RELAY FILTER"
        ),
    }
}
