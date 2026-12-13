//! Where Kremvax keeps its files.

use std::path::{Path, PathBuf};

/// The config file and the data directory of one identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The relay list and other settings (TOML).
    pub config_file: PathBuf,
    /// The secret key and the two SQLite files.
    pub data_dir: PathBuf,
}

impl Paths {
    /// The usual per-user places. On Linux these are
    /// `~/.config/kremvax/config.toml` and `~/.local/share/kremvax/`,
    /// following `XDG_CONFIG_HOME` and `XDG_DATA_HOME` when set.
    pub fn standard() -> Option<Self> {
        Some(Self {
            config_file: dirs::config_dir()?.join("kremvax").join("config.toml"),
            data_dir: dirs::data_dir()?.join("kremvax"),
        })
    }

    /// Everything under one directory: `DIR/config.toml` and `DIR/data/`.
    /// Useful for tests and for keeping several identities apart.
    pub fn in_dir(dir: impl AsRef<Path>) -> Self {
        let dir = dir.as_ref();
        Self {
            config_file: dir.join("config.toml"),
            data_dir: dir.join("data"),
        }
    }

    /// The secret key, readable only by its owner.
    pub fn secret_key_file(&self) -> PathBuf {
        self.data_dir.join("secret.key")
    }

    /// Nostr events, in rust-nostr's `nostr-sqlite` format.
    pub fn events_db(&self) -> PathBuf {
        self.data_dir.join("events.db")
    }

    /// Kremvax's own state: subscriptions, read marks, outbox, sync positions.
    pub fn state_db(&self) -> PathBuf {
        self.data_dir.join("state.db")
    }

    /// Drafts being written in an editor.
    pub fn drafts_dir(&self) -> PathBuf {
        self.data_dir.join("drafts")
    }
}
