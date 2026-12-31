//! Where Kremvax keeps its files.

use std::path::{Path, PathBuf};

/// The config file and the data directory of one identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The relay list and other settings (TOML).
    pub config_file: PathBuf,
    /// The secret key and the SQLite files.
    pub data_dir: PathBuf,
}

impl Paths {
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

    /// Where [`Paths::standard`] keeps the files, written for help text. It
    /// follows `XDG_CONFIG_HOME` and `XDG_DATA_HOME` too, which a Flatpak
    /// sets to folders of its own.
    pub fn standard_places() -> String {
        match Self::standard() {
            Some(paths) => paths.places(dirs::home_dir().as_deref()),
            None => "your home directory".into(),
        }
    }

    /// The folders of the config file and the data, `home` written as `~`.
    fn places(&self, home: Option<&Path>) -> String {
        let show = |dir: &Path| match home.and_then(|h| dir.strip_prefix(h).ok()) {
            Some(rest) => Path::new("~").join(rest).display().to_string(),
            None => dir.display().to_string(),
        };
        let data = show(&self.data_dir);
        match self.config_file.parent().map(show) {
            Some(config) if config != data => format!("{config} and {data}"),
            _ => data,
        }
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

    /// Traffic statistics ([`crate::traffic`]). Made when they are first
    /// asked for.
    pub fn traffic_db(&self) -> PathBuf {
        self.data_dir.join("traffic.db")
    }

    /// Drafts being written in an editor.
    pub fn drafts_dir(&self) -> PathBuf {
        self.data_dir.join("drafts")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(config_dir: &str, data_dir: &str) -> String {
        Paths {
            config_file: Path::new(config_dir).join("config.toml"),
            data_dir: data_dir.into(),
        }
        .places(Some(Path::new("/home/ken")))
    }

    #[test]
    fn places_are_named_from_the_home_directory() {
        assert_eq!(
            places(
                "/home/ken/.config/kremvax",
                "/home/ken/.local/share/kremvax"
            ),
            "~/.config/kremvax and ~/.local/share/kremvax"
        );
        // In a Flatpak.
        assert_eq!(
            places(
                "/home/ken/.var/app/org.example/config/kremvax",
                "/home/ken/.var/app/org.example/data/kremvax"
            ),
            "~/.var/app/org.example/config/kremvax and ~/.var/app/org.example/data/kremvax"
        );
        // One folder for both, as on a Mac, and one outside the home.
        assert_eq!(places("/home/ken/k", "/home/ken/k"), "~/k");
        assert_eq!(places("/srv/k", "/srv/k"), "/srv/k");
    }
}
