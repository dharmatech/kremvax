//! Errors, worded so they can be shown to people as they are.

use std::fmt;
use std::path::PathBuf;

use kremvax_core::GroupNameError;

use crate::compose::DraftError;

/// Anything that can go wrong in the client library.
#[derive(Debug)]
pub enum Error {
    /// `init` found an identity already there.
    AlreadyInitialized(PathBuf),
    /// No identity yet: `init` has not been run.
    NotInitialized(PathBuf),
    /// The secret key file can be read by other users.
    KeyFileTooOpen(PathBuf),
    /// The secret key file does not hold a valid key.
    BadKeyFile(PathBuf),
    /// A public key (`npub1...`) given where the secret key is needed.
    PublicKeyGiven,
    /// An encrypted secret key (NIP-49, `ncryptsec1...`), which Kremvax
    /// can't read yet.
    EncryptedKeyGiven,
    /// Text given as a secret key that is not one.
    NotASecretKey,
    /// A change to the user's profile or trust list, which replaces the
    /// whole event, before Kremvax has fetched the version already on
    /// their relays. Happens only after a key was imported.
    OwnEventsNotFetched,
    /// The config file could not be read or is invalid.
    Config(String),
    /// A relay URL that does not parse.
    BadRelayUrl(String),
    /// `sync` was asked to run with no relays configured.
    NoRelays,
    /// A group name that does not follow the rules.
    Group(GroupNameError),
    /// A post id that is not in the local store.
    NotFound(String),
    /// A short id that matches more than one post.
    Ambiguous(String, usize),
    /// The event is not a Kremvax thread or reply.
    NotAPost(String),
    /// A reply whose thread is not in the local store.
    ThreadMissing(String),
    /// Only the author of a post can delete it.
    NotYourPost,
    /// The user tried to like their own post.
    LikeOwnPost,
    /// Its author deleted the post the user wants to like, or to see as an
    /// event.
    Deleted(String),
    /// Neither a key, a post whose author could be named, nor a name in
    /// a stored profile.
    NotAPerson(String),
    /// More than one person's profile has this name: the name and their
    /// keys (`npub1…`).
    SeveralPeople(String, Vec<String>),
    /// The user tried to mute themselves.
    MuteSelf,
    /// The user tried to trust themselves.
    TrustSelf,
    /// The user tried to mark themselves as not trusted.
    DistrustSelf,
    /// A trust depth outside 1 to [`crate::trust::MAX_TRUST_DEPTH`].
    TrustDepth(u8),
    /// Not the name of a reading mode.
    ReadingMode(String),
    /// A draft that cannot be posted.
    Draft(DraftError),
    /// An archive was to be saved over something that isn't one: a file, or
    /// a folder with something else in it, named as it is from there.
    NotAnArchive {
        path: PathBuf,
        found: Option<PathBuf>,
    },
    /// Reading or writing this file or folder failed.
    File(PathBuf, std::io::Error),
    /// Reading or writing a file failed.
    Io(std::io::Error),
    /// The local state database failed.
    State(rusqlite::Error),
    /// The local event store failed.
    Store(String),
    /// Building, signing or parsing a Nostr event failed.
    Nostr(String),
    /// Talking to relays failed.
    Relay(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyInitialized(p) => {
                write!(f, "an identity already exists at {}", p.display())
            }
            Self::NotInitialized(p) => write!(
                f,
                "no identity found at {}; run `kremvax init` first",
                p.display()
            ),
            Self::KeyFileTooOpen(p) => write!(
                f,
                "{} can be read by other users; make it private with `chmod 600 {}`",
                p.display(),
                p.display()
            ),
            Self::BadKeyFile(p) => write!(f, "{} does not hold a valid secret key", p.display()),
            Self::PublicKeyGiven => write!(
                f,
                "that is a public key (npub1...); Kremvax needs the secret key \
                 (nsec1...) that goes with it"
            ),
            Self::EncryptedKeyGiven => write!(
                f,
                "Kremvax can't read an encrypted key (ncryptsec1...) yet; \
                 give the key as nsec1... instead"
            ),
            Self::NotASecretKey => write!(
                f,
                "that is not a secret key; give an nsec1... key or 64 hex digits"
            ),
            Self::OwnEventsNotFetched => write!(
                f,
                "Kremvax hasn't fetched your profile and trust list from your relays yet, \
                 and changing them now would replace the versions there; sync first"
            ),
            Self::Config(msg) => write!(f, "config: {msg}"),
            Self::BadRelayUrl(url) => write!(f, "{url:?} is not a relay URL (wss://...)"),
            Self::NoRelays => write!(
                f,
                "no relays are configured; add one with `kremvax relay add wss://...`"
            ),
            Self::Group(e) => write!(f, "{e}"),
            Self::NotFound(id) => write!(f, "no post {id} in the local store"),
            Self::Ambiguous(id, n) => {
                write!(f, "{id} matches {n} posts; give more of the id")
            }
            Self::NotAPost(id) => write!(f, "{id} is not a Kremvax thread or reply"),
            Self::ThreadMissing(id) => write!(
                f,
                "the thread that {id} belongs to is not in the local store yet; try `kremvax sync`"
            ),
            Self::NotYourPost => write!(f, "you can only delete your own posts"),
            Self::LikeOwnPost => write!(f, "you can't like your own post"),
            Self::Deleted(id) => write!(f, "the author of {id} deleted it"),
            Self::NotAPerson(input) => write!(
                f,
                "{input} is not a public key (npub1...), a post in the local store, or the \
                 name of anyone whose profile is stored here"
            ),
            Self::SeveralPeople(name, npubs) => write!(
                f,
                "{} people are called {name}: {}. Anyone can copy a name, so name the \
                 one you mean by their public key",
                npubs.len(),
                npubs.join(", ")
            ),
            Self::MuteSelf => write!(f, "you can't mute yourself"),
            Self::TrustSelf => write!(f, "you can't trust yourself"),
            Self::DistrustSelf => write!(f, "you can't mark yourself as not trusted"),
            Self::TrustDepth(depth) => write!(
                f,
                "the trust depth goes from 1 to {}, not {depth}",
                crate::trust::MAX_TRUST_DEPTH
            ),
            Self::ReadingMode(name) => write!(
                f,
                "{name:?} is not a reading mode; the modes are everyone, collapse and trusted"
            ),
            Self::Draft(e) => write!(f, "{e}"),
            Self::NotAnArchive { path, found: None } => write!(
                f,
                "{} is not an archive, so it was left as it is; give another name",
                path.display()
            ),
            Self::NotAnArchive {
                path,
                found: Some(found),
            } => write!(
                f,
                "{} has something in it that is not from an export: {}. Nothing was changed; \
                 give a new folder, an empty one, or an archive",
                path.display(),
                found.display()
            ),
            Self::File(path, e) => write!(f, "{}: {e}", path.display()),
            Self::Io(e) => write!(f, "{e}"),
            Self::State(e) => write!(f, "state database: {e}"),
            Self::Store(e) => write!(f, "event store: {e}"),
            Self::Nostr(e) => write!(f, "{e}"),
            Self::Relay(e) => write!(f, "relay: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self::State(e)
    }
}

impl From<GroupNameError> for Error {
    fn from(e: GroupNameError) -> Self {
        Self::Group(e)
    }
}

impl From<DraftError> for Error {
    fn from(e: DraftError) -> Self {
        Self::Draft(e)
    }
}

impl From<nostr::error::Error> for Error {
    fn from(e: nostr::error::Error) -> Self {
        Self::Nostr(e.to_string())
    }
}

impl From<nostr_database::error::Error> for Error {
    fn from(e: nostr_database::error::Error) -> Self {
        Self::Store(e.to_string())
    }
}

impl From<nostr_sdk::error::Error> for Error {
    fn from(e: nostr_sdk::error::Error) -> Self {
        Self::Relay(e.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
