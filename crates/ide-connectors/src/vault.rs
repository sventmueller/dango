//! Secrets in files, for a machine without a keychain (docs/phase-42.md, E608): one file per account that nobody but
//! the user reads. Every program of the same user reads them too, which the plan names as what remains (R238).

use std::fmt::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use ide_core::atomic_write;
use ide_secrets::{SecretError, SecretStore, Turn, Turns};
use sha2::{Digest, Sha256};

pub struct Vault {
    folder: PathBuf,
    turns: Turns,
}

impl Vault {
    /// The secrets in `folder`, which is made with the first one.
    pub fn new(folder: PathBuf) -> Vault {
        Vault {
            folder,
            turns: Turns::default(),
        }
    }

    /// An account's file; its name may hold what no file's can.
    fn file(&self, account: &str) -> PathBuf {
        let digest = Sha256::digest(account.as_bytes());
        let name = digest.iter().fold(String::new(), |mut name, byte| {
            let _ = write!(name, "{byte:02x}");
            name
        });
        self.folder.join(name)
    }

    fn made(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        std::fs::set_permissions(&self.folder, std::fs::Permissions::from_mode(0o700))
    }
}

fn refused(error: &std::io::Error) -> SecretError {
    SecretError::other(error.to_string())
}

impl SecretStore for Vault {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        let bytes = atomic_write::read(&self.file(account)).map_err(|error| refused(&error))?;
        bytes
            .map(|bytes| String::from_utf8(bytes).map_err(|_| SecretError::other("the secret is damaged".into())))
            .transpose()
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        (self.made())
            .and_then(|()| atomic_write::write_private(&self.file(account), secret.as_bytes()))
            .map_err(|error| refused(&error))
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        atomic_write::remove(&self.file(account)).map_err(|error| refused(&error))
    }

    fn turn(&self, account: &str) -> Turn<'_> {
        self.turns.take(account)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_the_users_alone_and_gone_once_deleted() {
        let folder = ide_core::testing::scratch("vault");
        let vault = Vault::new(folder.path().join("secrets"));
        assert_eq!(vault.get("a/../b").unwrap(), None);
        vault.set("a/../b", "hush").unwrap();
        assert_eq!(vault.get("a/../b").unwrap().as_deref(), Some("hush"));
        let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&vault.folder), 0o700);
        assert_eq!(mode(&vault.file("a/../b")), 0o600);
        vault.delete("a/../b").unwrap();
        vault.delete("a/../b").unwrap();
        assert_eq!(vault.get("a/../b").unwrap(), None);
    }
}
