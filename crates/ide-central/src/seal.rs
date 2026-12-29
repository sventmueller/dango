//! Files only the server can read (docs/phase-43.md, E649): each is sealed with a key that lies in the keychain, so a
//! program of the same user finds neither its content nor a way to change it unnoticed.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use ide_core::atomic_write;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// What a sealed file begins with, whose last byte is the version of its form.
const MAGIC: &[u8] = b"sealed\x01";
const EXTENSION: &str = "sealed";
const KEY_LEN: usize = 32;

fn other(why: &'static str) -> io::Error {
    io::Error::other(why)
}

/// A new key as text, for a secret store.
pub fn new_key() -> io::Result<String> {
    random::<KEY_LEN>()
}

fn random_bytes<const LEN: usize>() -> io::Result<[u8; LEN]> {
    let mut bytes = [0; LEN];
    (SystemRandom::new().fill(&mut bytes)).map_err(|_| other("the system gave no random bytes"))?;
    Ok(bytes)
}

/// `LEN` random bytes as text.
pub(crate) fn random<const LEN: usize>() -> io::Result<String> {
    Ok(hex(&random_bytes::<LEN>()?))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn read_key(text: &str) -> Option<LessSafeKey> {
    let digits = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    let bytes: Vec<u8> = text.as_bytes().chunks(2).map(digits).collect::<Option<_>>()?;
    (bytes.len() == KEY_LEN).then_some(())?;
    Some(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &bytes).ok()?))
}

/// A folder of sealed files, each known by its name.
pub struct Vault {
    folder: PathBuf,
    key: LessSafeKey,
    is_frozen: AtomicBool,
}

impl Vault {
    /// The files in `folder`, sealed with the `key` that [`new_key`] gave.
    pub fn open(folder: PathBuf, key: &str) -> io::Result<Vault> {
        let key = read_key(key).ok_or_else(|| other("the kept key is damaged"))?;
        std::fs::create_dir_all(&folder)?;
        Ok(Vault {
            folder,
            key,
            is_frozen: AtomicBool::new(false),
        })
    }

    /// Lets nothing in here change any more as long as this is open.
    pub fn freeze(&self) {
        self.is_frozen.store(true, Ordering::SeqCst);
    }

    fn may_change(&self) -> io::Result<()> {
        let is_frozen = self.is_frozen.load(Ordering::SeqCst);
        (!is_frozen)
            .then_some(())
            .ok_or_else(|| other("the central workspace is moving"))
    }

    /// How many bytes the file `name` has, sealed.
    pub fn size(&self, name: &str) -> io::Result<u64> {
        Ok(std::fs::metadata(self.file(name))?.len())
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.{EXTENSION}"))
    }

    /// The value `name` keeps; an error where its file is damaged or was not sealed here under this name.
    pub fn read<T: DeserializeOwned>(&self, name: &str) -> io::Result<Option<T>> {
        let plain = self.read_bytes(name)?;
        Ok(plain.map(|plain| serde_json::from_slice(&plain)).transpose()?)
    }

    /// The bytes `name` keeps, as [`Vault::read`] gives a value.
    pub fn read_bytes(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let Some(mut bytes) = atomic_write::read(&self.file(name))? else {
            return Ok(None);
        };
        let damaged = || other("a file of the central workspace is damaged or not its own");
        let sealed = bytes.get_mut(MAGIC.len()..).ok_or_else(damaged)?;
        let (nonce, content) = sealed.split_at_mut_checked(NONCE_LEN).ok_or_else(damaged)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| damaged())?;
        let opened = self.key.open_in_place(nonce, Aad::from(name.as_bytes()), content);
        let plain = opened.map_err(|_| damaged())?;
        Ok(Some(plain.to_vec()))
    }

    pub fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        self.write_bytes(name, serde_json::to_vec(value)?)
    }

    pub fn write_bytes(&self, name: &str, mut content: Vec<u8>) -> io::Result<()> {
        self.may_change()?;
        let nonce = random_bytes::<NONCE_LEN>()?;
        let sealing = Nonce::assume_unique_for_key(nonce);
        (self.key)
            .seal_in_place_append_tag(sealing, Aad::from(name.as_bytes()), &mut content)
            .map_err(|_| other("the content could not be sealed"))?;
        let bytes = [MAGIC, &nonce, &content].concat();
        atomic_write::write_private(&self.file(name), &bytes)
    }

    pub fn remove(&self, name: &str) -> io::Result<()> {
        self.may_change()?;
        atomic_write::remove(&self.file(name))
    }

    /// The names of what is kept.
    pub fn names(&self) -> io::Result<Vec<String>> {
        names(&self.folder)
    }
}

/// The names of what is sealed in `folder`, which nobody can open without its key.
pub fn names(folder: &std::path::Path) -> io::Result<Vec<String>> {
    let files = atomic_write::entries(folder)?.into_iter();
    let sealed = files.filter(|file| file.extension().is_some_and(|extension| extension == EXTENSION));
    Ok(sealed
        .filter_map(|file| Some(file.file_stem()?.to_str()?.to_owned()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_file_opens_with_its_key_and_under_its_name_alone() {
        let folder = ide_core::testing::scratch("central-vault");
        let key = new_key().unwrap();
        let vault = Vault::open(folder.path().to_path_buf(), &key).unwrap();
        vault.write("notes", &"a private matter").unwrap();
        assert_eq!(vault.read::<String>("notes").unwrap().unwrap(), "a private matter");
        assert_eq!(vault.names().unwrap(), ["notes"]);
        assert!(vault.read::<String>("other").unwrap().is_none());

        let file = folder.path().join("notes.sealed");
        let bytes = std::fs::read(&file).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("private"));
        let stranger = Vault::open(folder.path().to_path_buf(), &new_key().unwrap()).unwrap();
        assert!(stranger.read::<String>("notes").is_err());
        std::fs::copy(&file, folder.path().join("instructions.sealed")).unwrap();
        assert!(vault.read::<String>("instructions").is_err(), "under another name");
        for changed in [
            &bytes[..5],
            b"plain text, much longer than a nonce",
            &bytes[..bytes.len() - 1],
        ] {
            std::fs::write(&file, changed).unwrap();
            assert!(vault.read::<String>("notes").is_err());
        }
        assert!(Vault::open(folder.path().to_path_buf(), "short").is_err());
    }
}
