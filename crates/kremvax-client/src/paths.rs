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
    /// Where [`Paths::standard`] keeps the files, written for help text.
    #[cfg(target_os = "macos")]
    pub const STANDARD_PLACES: &str = "~/Library/Application Support/kremvax";
    /// Where [`Paths::standard`] keeps the files, written for help text.
    #[cfg(windows)]
    pub const STANDARD_PLACES: &str = r"%APPDATA%\kremvax";
    /// Where [`Paths::standard`] keeps the files, written for help text.
    #[cfg(not(any(target_os = "macos", windows)))]
    pub const STANDARD_PLACES: &str = "~/.config/kremvax and ~/.local/share/kremvax";

    /// The usual per-user places. On Linux these are
    /// `~/.config/kremvax/config.toml` and `~/.local/share/kremvax/`,
    /// following `XDG_CONFIG_HOME` and `XDG_DATA_HOME` when set. On macOS
    /// both are in `~/Library/Application Support/kremvax/`, and on Windows
    /// in `%APPDATA%\kremvax\`.
    pub fn standard() -> Option<Self> {
        Some(Self {
            config_file: dirs::config_dir()?.join("kremvax").join("config.toml"),
            data_dir: dirs::data_dir()?.join("kremvax"),
        })
    }

    /// The paths a program should use: everything under `home` if given,
    /// otherwise under `$KREMVAX_HOME` if set, otherwise
    /// [`Paths::standard`]. `None` if there is no home directory to use.
    pub fn resolve(home: Option<&Path>) -> Option<Self> {
        if let Some(dir) = home {
            return Some(Self::in_dir(dir));
        }
        match std::env::var_os("KREMVAX_HOME") {
            Some(dir) if !dir.is_empty() => Some(Self::in_dir(dir)),
            _ => Self::standard(),
        }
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

    /// Whether an identity has been created here.
    pub fn has_identity(&self) -> bool {
        self.secret_key_file().exists()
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
