//! What earlier checks found and what was sent, in a file of its own: Kremvax's own files
//! are never written to.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use nostr_sdk::prelude::*;
use serde::{Deserialize, Serialize};

use crate::ask::{Failure, How, Negentropy, Outcome};
use crate::local::Result;

/// Every relay checked so far, by URL.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Results {
    /// Relays that Kremvax itself doesn't use, in the order added.
    #[serde(default)]
    pub backups: Vec<String>,
    #[serde(default)]
    pub relays: BTreeMap<String, Checked>,
}

/// What is known about one relay.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    /// The last check that got an answer.
    #[serde(default)]
    pub answer: Option<Known>,
    /// The last check that didn't, unless there was an answer since.
    #[serde(default)]
    pub failure: Option<Failed>,
    /// Whether the relay offers negentropy, once a check found out.
    #[serde(default)]
    pub negentropy: Option<bool>,
    /// When it last gave no answer at all to negentropy, in Unix time.
    #[serde(default)]
    pub silent_at: Option<u64>,
    /// The posts sent to it that it took, with the Unix time.
    #[serde(default)]
    pub sent: BTreeMap<String, u64>,
    /// Why sending last stopped, until it takes a post again.
    #[serde(default)]
    pub stopped: Option<Failed>,
    /// See [`crate::send::Pace`]. Unix time in milliseconds.
    #[serde(default)]
    pub rested_at: u64,
}

/// An answer, by the ids asked about, since what we hold changes. A check
/// of one group adds to what is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    /// Unix time: of the oldest check some of this rests on.
    pub at: u64,
    pub by_id: bool,
    pub has: BTreeSet<String>,
    pub lacks: BTreeSet<String>,
    /// How many posts it has and we lacked, if the check could tell.
    pub extra: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failed {
    /// Unix time.
    pub at: u64,
    /// In words, such as `not reached: timeout`.
    pub why: String,
}

impl Results {
    /// Where the results go: under `home` if given, or `$KREMVAX_HOME`, as
    /// for Kremvax itself, otherwise in a folder of this program's own.
    pub fn path(home: Option<&Path>) -> Option<PathBuf> {
        let home = home.map(Path::to_path_buf).or_else(|| {
            std::env::var_os("KREMVAX_HOME")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
        });
        match home {
            Some(dir) => Some(dir.join("relay-checks.json")),
            None => Some(dirs::data_dir()?.join("kremvax-relays").join("checks.json")),
        }
    }

    /// Read the file. A missing one means nothing was checked yet.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => {
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()).into())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display()).into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn relay(&self, url: &RelayUrl) -> Checked {
        self.relays.get(key(url)).cloned().unwrap_or_default()
    }

    /// The backup relays, parsed.
    pub fn backup_urls(&self) -> Vec<RelayUrl> {
        self.backups
            .iter()
            .filter_map(|url| RelayUrl::parse(url).ok())
            .collect()
    }

    /// Returns false if it is one already.
    pub fn add_backup(&mut self, url: &RelayUrl) -> bool {
        let new = !self.backup_urls().contains(url);
        if new {
            self.backups.push(key(url).to_string());
        }
        new
    }

    /// Forgets what is known about it, too, but for how fast posts may be
    /// sent. Returns false if it isn't a backup relay.
    pub fn remove_backup(&mut self, url: &RelayUrl) -> bool {
        let before = self.backups.len();
        self.backups
            .retain(|b| RelayUrl::parse(b).ok().as_ref() != Some(url));
        if self.backups.len() == before {
            return false;
        }
        if let Some(checked) = self.relays.get_mut(key(url)) {
            *checked = Checked {
                rested_at: checked.rested_at,
                ..Checked::default()
            };
        }
        true
    }

    /// Take in what a check found. A failure leaves the last answer alone.
    /// A check of everything replaces it, and one of a few posts adds to it.
    pub fn record(
        &mut self,
        url: &RelayUrl,
        asked: &[EventId],
        everything: bool,
        outcome: &Outcome,
        at: Timestamp,
    ) {
        let checked = self.relay_mut(url);
        match outcome.negentropy {
            Some(Negentropy::Silent) => {
                checked.silent_at = Some(at.as_secs());
                // Silence says less than an earlier success, and more than
                // an earlier no.
                checked.negentropy = checked.negentropy.filter(|works| *works);
            }
            Some(said) => {
                checked.silent_at = None;
                checked.negentropy = Some(said == Negentropy::Works);
            }
            None => {}
        }
        let answer = match &outcome.result {
            Ok(answer) => answer,
            Err(failure) => {
                checked.failure = Some(Failed::new(failure, at));
                return;
            }
        };
        checked.failure = None;
        let known = match &mut checked.answer {
            Some(known) if !everything => known,
            known => known.insert(Known {
                at: at.as_secs(),
                by_id: answer.how == How::ById,
                has: BTreeSet::new(),
                lacks: BTreeSet::new(),
                extra: match everything {
                    true => answer.extra.as_ref().map(|e| e.len()),
                    false => None,
                },
            }),
        };
        for id in asked {
            known.set(id, !answer.lacks.contains(id));
        }
    }

    /// Sending posts to a relay stopped.
    pub fn stopped(&mut self, url: &RelayUrl, failure: &Failure, at: Timestamp) {
        self.relay_mut(url).stopped = Some(Failed::new(failure, at));
    }

    /// A relay took a post, or had it already.
    pub fn taken(&mut self, url: &RelayUrl, id: &EventId, new: bool, at: Timestamp) {
        let checked = self.relay_mut(url);
        checked.stopped = None;
        if let Some(known) = &mut checked.answer {
            known.set(id, true);
        }
        if new {
            checked.sent.insert(id.to_hex(), at.as_secs());
        }
    }

    pub fn relay_mut(&mut self, url: &RelayUrl) -> &mut Checked {
        self.relays.entry(key(url).to_string()).or_default()
    }
}

impl Failed {
    fn new(failure: &Failure, at: Timestamp) -> Self {
        Self {
            at: at.as_secs(),
            why: failure.to_string(),
        }
    }
}

/// `wss://relay.example` and `wss://relay.example/` are one relay.
fn key(url: &RelayUrl) -> &str {
    url.as_str_without_trailing_slash()
}

impl Checked {
    /// Whether to try negentropy: unless the relay doesn't offer it, or
    /// was silent less than a day ago.
    pub fn try_negentropy(&self, now: Timestamp) -> bool {
        let lately = |at: u64| now.as_secs().saturating_sub(at) < 24 * 60 * 60;
        self.negentropy != Some(false) && !self.silent_at.is_some_and(lately)
    }
}

impl Known {
    fn set(&mut self, id: &EventId, has: bool) {
        let (to, from) = match has {
            true => (&mut self.has, &mut self.lacks),
            false => (&mut self.lacks, &mut self.has),
        };
        from.remove(&id.to_hex());
        to.insert(id.to_hex());
    }
}
