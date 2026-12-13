//! The config file (TOML).

use std::fs;
use std::path::Path;

use nostr_sdk::prelude::RelayUrl;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const HEADER: &str = "\
# Kremvax configuration.
#
# relays: the relays Kremvax posts to and reads from, as wss:// URLs.
# auto_sync: whether the graphical client syncs on its own every few
#   minutes (default true).
";

/// Settings read from `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub relays: Vec<String>,
    /// Whether the graphical client syncs on its own. `None` means yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_sync: Option<bool>,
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
        };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        config.auto_sync = Some(false);
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        assert!(fs::read_to_string(&path).unwrap().starts_with("# Kremvax"));

        fs::write(&path, "relays = [\"not a url\"]\n").unwrap();
        assert!(matches!(Config::load(&path), Err(Error::BadRelayUrl(_))));
        fs::write(&path, "relays = 3\n").unwrap();
        assert!(matches!(Config::load(&path), Err(Error::Config(_))));
    }
}
