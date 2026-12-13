//! The secret key file (spec section 8).
//!
//! The key is stored as one `nsec1...` line in a file that only its owner
//! can read (mode 0600), inside a directory only its owner can enter
//! (mode 0700).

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
    if path.exists() {
        return Err(Error::AlreadyInitialized(path.to_path_buf()));
    }
    if let Some(dir) = path.parent() {
        create_private_dir(dir)?;
    }
    let keys = Keys::generate();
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
    Ok(keys)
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
