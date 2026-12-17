//! The secret key file (spec section 8).
//!
//! The key is stored as one `nsec1...` line in a file that only its owner
//! can read (mode 0600), inside a directory only its owner can enter
//! (mode 0700). The key is either made here ([`create`]) or one the user
//! already has, from another Nostr client ([`parse_secret_key`], then
//! [`save`]).

use std::fs;
use std::io::Write;
use std::path::Path;

use nostr_sdk::prelude::*;

use crate::error::{Error, Result};

/// Create a directory (and its parents) that only its owner can use.
pub fn create_private_dir(dir: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    Ok(())
}

/// Generate a new keypair and write its secret key to `path`.
/// Fails if the file already exists.
pub fn create(path: &Path) -> Result<Keys> {
    let keys = Keys::generate();
    save(path, &keys)?;
    Ok(keys)
}

/// Read a secret key the user pasted or loaded from a file: `nsec1...`
/// (NIP-19) or 64 hex digits, with spaces, line breaks and a `nostr:`
/// prefix ignored. A public key or an encrypted key gets its own error.
/// No error repeats what was given, since it may be a secret.
pub fn parse_secret_key(text: &str) -> Result<Keys> {
    let text = text.trim();
    let text = text.strip_prefix("nostr:").unwrap_or(text);
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("npub1") {
        return Err(Error::PublicKeyGiven);
    }
    if lower.starts_with("ncryptsec1") {
        return Err(Error::EncryptedKeyGiven);
    }
    match SecretKey::parse(text) {
        Ok(secret) => Ok(Keys::new(secret)),
        Err(_) => Err(Error::NotASecretKey),
    }
}

/// Write the secret key of `keys` to `path`, in a new file only its owner
/// can read. Fails if the file already exists: a key is never replaced.
pub fn save(path: &Path, keys: &Keys) -> Result<()> {
    if path.exists() {
        return Err(Error::AlreadyInitialized(path.to_path_buf()));
    }
    if let Some(dir) = path.parent() {
        create_private_dir(dir)?;
    }
    let Ok(nsec) = keys.secret_key().to_bech32();

    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    writeln!(file, "{nsec}")?;
    file.sync_all()?;
    Ok(())
}

/// Read the secret key from `path`. Refuses a file other users can read.
pub fn load(path: &Path) -> Result<Keys> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::NotInitialized(path.to_path_buf()));
        }
        Err(e) => return Err(e.into()),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(Error::KeyFileTooOpen(path.to_path_buf()));
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    let text = fs::read_to_string(path)?;
    Keys::parse(text.trim()).map_err(|_| Error::BadKeyFile(path.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_private_key_file_and_loads_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data").join("secret.key");
        let keys = create(&path).unwrap();
        assert_eq!(load(&path).unwrap().public_key(), keys.public_key());
        assert!(matches!(create(&path), Err(Error::AlreadyInitialized(_))));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&path), 0o600);
            assert_eq!(mode(path.parent().unwrap()), 0o700);

            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(matches!(load(&path), Err(Error::KeyFileTooOpen(_))));
        }
    }

    #[test]
    fn reads_a_pasted_secret_key() {
        let keys = Keys::generate();
        let Ok(nsec) = keys.secret_key().to_bech32();
        let hex = keys.secret_key().to_secret_hex();
        for text in [
            nsec.clone(),
            format!("  {nsec}\n"),
            format!("nostr:{nsec}"),
            hex.clone(),
            hex.to_uppercase(),
            format!("{hex}\r\n"),
        ] {
            assert_eq!(
                parse_secret_key(&text).unwrap().public_key(),
                keys.public_key(),
                "{text:?}"
            );
        }
    }

    #[test]
    fn refuses_what_is_not_a_secret_key_without_repeating_it() {
        let keys = Keys::generate();
        let npub = keys.public_key().to_bech32().unwrap();
        assert!(matches!(
            parse_secret_key(&npub),
            Err(Error::PublicKeyGiven)
        ));
        assert!(matches!(
            parse_secret_key(&format!("nostr:{npub}")),
            Err(Error::PublicKeyGiven)
        ));
        let encrypted = "ncryptsec1qgg9947rlpvqu76pj5ecreduf9jxhselq2nae2kghhvd5g7dgjtcxfqtd67p9m0w57lspw8gsq6yphnm8623nsl8xn9j4jdzz84zm3frztj3z7s35vpzmqf6ksu8r89qk5z2zxfmu5gv8th8wclt0h4p";
        assert!(matches!(
            parse_secret_key(encrypted),
            Err(Error::EncryptedKeyGiven)
        ));
        let secret = keys.secret_key().to_secret_hex();
        for text in ["", "nonsense", &secret[..63], &format!("{secret}0")] {
            let err = parse_secret_key(text).unwrap_err();
            assert!(matches!(err, Error::NotASecretKey), "{text:?}");
            assert!(!err.to_string().contains(&secret[..16]));
        }
    }

    #[test]
    fn saves_a_given_key_and_never_replaces_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data").join("secret.key");
        let keys = Keys::generate();
        save(&path, &keys).unwrap();
        assert_eq!(load(&path).unwrap().public_key(), keys.public_key());
        let other = Keys::generate();
        assert!(matches!(
            save(&path, &other),
            Err(Error::AlreadyInitialized(_))
        ));
        assert_eq!(load(&path).unwrap().public_key(), keys.public_key());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&path), 0o600);
            assert_eq!(mode(path.parent().unwrap()), 0o700);
        }
    }

    #[test]
    fn missing_or_bad_key_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret.key");
        assert!(matches!(load(&path), Err(Error::NotInitialized(_))));
        fs::write(&path, "nonsense\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(matches!(load(&path), Err(Error::BadKeyFile(_))));
    }
}
