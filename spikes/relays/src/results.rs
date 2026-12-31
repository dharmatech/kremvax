//! What earlier checks found, in a file of its own: Kremvax's own files
//! are never written to.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use nostr_sdk::prelude::*;
use serde::{Deserialize, Serialize};

use crate::ask::{Failure, How, Outcome};
use crate::local::{Local, Result};

/// Every relay checked so far, by URL.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Results {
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
}

/// An answer, by the ids asked about, since what we hold changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    /// Unix time.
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
        self.relays.get(url.as_str()).cloned().unwrap_or_default()
    }

    /// Take in what a check found. A failure leaves the last answer alone.
    pub fn record(&mut self, url: &RelayUrl, local: &Local, outcome: &Outcome, at: Timestamp) {
        let checked = self.relays.entry(url.as_str().to_string()).or_default();
        checked.negentropy = outcome.negentropy.or(checked.negentropy);
        match &outcome.result {
            Ok(answer) => {
                let (lacks, has) = local
                    .posts
                    .iter()
                    .map(|e| e.id)
                    .partition::<Vec<_>, _>(|id| answer.lacks.contains(id));
                let hex = |ids: Vec<EventId>| ids.iter().map(EventId::to_hex).collect();
                checked.answer = Some(Known {
                    at: at.as_secs(),
                    by_id: answer.how == How::ById,
                    has: hex(has),
                    lacks: hex(lacks),
                    extra: answer.extra.as_ref().map(|e| e.len()),
                });
                checked.failure = None;
            }
            Err(failure) => {
                let why = match failure {
                    Failure::NotReached(why) => format!("not reached: {why}"),
                    Failure::Refused(why) => format!("refused: {why}"),
                    Failure::Unfinished(why) => format!("no answer: {why}"),
                };
                checked.failure = Some(Failed {
                    at: at.as_secs(),
                    why,
                });
            }
        }
    }
}
