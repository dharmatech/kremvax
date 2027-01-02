//! The config file (TOML).

use std::fs;
use std::path::Path;

use nostr_sdk::prelude::RelayUrl;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::reading::ReadingMode;
use crate::trust::MAX_TRUST_DEPTH;

const HEADER: &str = "\
# Kremvax configuration.
#
# relays: the relays Kremvax posts to and reads from, as wss:// URLs.
# auto_sync: whether the graphical client syncs on its own every few
#   minutes (default true).
# trust_depth: how far trust spreads through trust lists: 1 is only the
#   people you trust, 2 (the default) adds the people they trust, and 3,
#   the most, the people those trust.
# reading_mode: how posts from people you don't know are shown:
#   everyone (the default) shows them, collapse folds each run of them
#   into one line, and trusted leaves them out. People you trust, and the
#   people they reply to, are always shown.
# thread_layout: how the graphical client shows a thread: all (the
#   default) shows every post in full, and tree shows one line for each,
#   over one post to read.
# include_mine: whether Latest posts in the graphical client lists your
#   own posts among the others (default false).
";

/// How a graphical client shows a thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadLayout {
    /// Every post in full, one after another.
    #[default]
    All,
    /// A line for each post, over the one being read.
    Tree,
}

/// Settings read from `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub relays: Vec<String>,
    /// Whether the graphical client syncs on its own. `None` means yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_sync: Option<bool>,
    /// How many hops trust spreads (Phase 3 design, section 8.2), from 1
    /// to [`MAX_TRUST_DEPTH`]. `None` means the default, 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust_depth: Option<u8>,
    /// How posts by people the user doesn't know are shown (Phase 3
    /// design, section 8, step 4). `None` means show everyone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading_mode: Option<ReadingMode>,
    /// How a graphical client shows a thread. `None` means all its posts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_layout: Option<ThreadLayout>,
    /// Whether a graphical client's list of the latest posts has the user's
    /// own among them. `None` means no.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_mine: Option<bool>,
}

impl Config {
    /// Read the config file. A missing file gives the default config.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let config: Self =
            toml::from_str(&text).map_err(|e| Error::Config(format!("{}: {e}", path.display())))?;
        config.relay_urls()?;
        if let Some(depth) = config.trust_depth {
            check_trust_depth(depth)
                .map_err(|e| Error::Config(format!("{}: {e}", path.display())))?;
        }
        Ok(config)
    }

    /// Write the config file, creating its directory if needed.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let body = toml::to_string(self).map_err(|e| Error::Config(e.to_string()))?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, format!("{HEADER}\n{body}"))?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// The relays, parsed.
    pub fn relay_urls(&self) -> Result<Vec<RelayUrl>> {
        self.relays.iter().map(|r| parse_relay_url(r)).collect()
    }
}

/// Refuse a trust depth outside 1 to [`MAX_TRUST_DEPTH`].
pub fn check_trust_depth(depth: u8) -> Result<u8> {
    if (1..=MAX_TRUST_DEPTH).contains(&depth) {
        Ok(depth)
    } else {
        Err(Error::TrustDepth(depth))
    }
}

/// Parse a relay URL such as `wss://relay.example`.
pub fn parse_relay_url(input: &str) -> Result<RelayUrl> {
    RelayUrl::parse(input.trim()).map_err(|_| Error::BadRelayUrl(input.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_validates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("config.toml");
        assert_eq!(Config::load(&path).unwrap(), Config::default());

        let mut config = Config {
            relays: vec!["wss://relay.example".into(), "ws://127.0.0.1:7777".into()],
            auto_sync: None,
            trust_depth: None,
            reading_mode: None,
            thread_layout: None,
            include_mine: None,
        };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        config.auto_sync = Some(false);
        config.trust_depth = Some(3);
        config.reading_mode = Some(ReadingMode::Collapse);
        config.thread_layout = Some(ThreadLayout::Tree);
        config.include_mine = Some(true);
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("thread_layout = \"tree\"")
        );
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("reading_mode = \"collapse\"")
        );
        assert!(fs::read_to_string(&path).unwrap().starts_with("# Kremvax"));

        fs::write(&path, "relays = [\"not a url\"]\n").unwrap();
        assert!(matches!(Config::load(&path), Err(Error::BadRelayUrl(_))));
        fs::write(&path, "relays = 3\n").unwrap();
        assert!(matches!(Config::load(&path), Err(Error::Config(_))));
        for depth in ["0", "4", "-1", "300"] {
            fs::write(&path, format!("trust_depth = {depth}\n")).unwrap();
            assert!(
                matches!(Config::load(&path), Err(Error::Config(_))),
                "{depth}"
            );
        }
        for mode in ["\"strangers\"", "\"Collapse\"", "2"] {
            fs::write(&path, format!("reading_mode = {mode}\n")).unwrap();
            assert!(
                matches!(Config::load(&path), Err(Error::Config(_))),
                "{mode}"
            );
        }
    }
}
