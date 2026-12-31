//! How the content of the central workspace goes to another server (docs/phase-44.md, E639): file by file in one fixed
//! order, each in the form it may arrive in. What is open lapses, a draft on its way counts as unclear, and what names a
//! connection, a folder, a model or an agreement of the old server is left out, as the user allows that anew.

use std::io;

use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};

use crate::seal::{Vault, hex};
use crate::wire::QuietHours;
use crate::{drafts, history, memory, plans, sources};

/// The version of the forms here; a server takes none but its own, so nothing it does not know gets lost unnoticed.
pub const FORM: u64 = 1;
/// The most files, the most bytes of one, and the most of all.
pub const FILES: u64 = 20_000;
pub const LARGEST: u64 = 64 * 1024 * 1024;
pub const BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The settings the new server keeps in its own book.
const SETTINGS: &str = "settings";
/// What came here so far.
const ARRIVAL: &str = "arrival";

/// What is kept beside the sealed files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub central: String,
    pub on: bool,
    pub quiet: Option<QuietHours>,
}

/// Why something does not go to another server, or is not taken from one.
#[derive(Debug)]
pub enum Refused {
    /// There is a file under a name nobody knows.
    Strange,
    /// It is more than a move may bring.
    TooMuch,
    /// A file is not what was announced.
    Other,
    Kept(io::Error),
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Refused {
        Refused::Kept(error)
    }
}

/// The names of what goes, in their order.
fn names(vault: &Vault) -> Result<Vec<String>, Refused> {
    let attached = drafts::attached(vault)?;
    let mut names = Vec::new();
    for name in vault.names()? {
        match name.as_str() {
            SETTINGS | ARRIVAL => {}
            // Left over where the server ended between a file and its draft.
            name if name.starts_with(drafts::ATTACHED) && !attached.iter().any(|known| known == name) => {}
            known if is_known(known) => names.push(name),
            _ => return Err(Refused::Strange),
        }
    }
    names.sort();
    Ok(names)
}

fn is_known(name: &str) -> bool {
    let is_id = |id: &str| (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric());
    let attached = || {
        let (draft, file) = name.strip_prefix(drafts::ATTACHED)?.rsplit_once('-')?;
        Some(draft.split('-').all(is_id) && draft.len() <= 64 && is_id(file))
    };
    matches!(
        name,
        memory::FILE | sources::FILE | drafts::FILE | plans::FILE | plans::SEEN
    ) || history::is_part(name)
        || history::is_attached(name)
        || attached().unwrap_or_default()
}

/// The `content` of the file `name` as it may arrive; the same again for what already is in that form.
fn form(name: &str, content: Vec<u8>) -> Result<Vec<u8>, Refused> {
    let done = match name {
        SETTINGS => serde_json::from_slice::<Settings>(&content).and_then(|settings| serde_json::to_vec(&settings)),
        memory::FILE => memory::carried(&content),
        sources::FILE => sources::carried(&content),
        drafts::FILE => drafts::carried(&content),
        plans::FILE => plans::carried(&content),
        plans::SEEN => plans::carried_seen(&content),
        name if history::is_part(name) => history::carried(name, &content),
        name if is_known(name) && size(&content) <= drafts::BYTES => return Ok(content),
        _ => return Err(Refused::Strange),
    };
    done.map_err(|error| Refused::Kept(error.into()))
}

fn size(content: &[u8]) -> u64 {
    u64::try_from(content.len()).unwrap_or(u64::MAX)
}

/// The mark of one file's content.
pub fn hash(content: &[u8]) -> String {
    hex(digest(&SHA256, content).as_ref())
}

/// What stands for all files so far, each with its name, its size and its content.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sum {
    pub files: u64,
    pub bytes: u64,
    pub digest: String,
}

impl Sum {
    fn add(&mut self, name: &str, content: &[u8]) -> Result<(), Refused> {
        self.files += 1;
        self.bytes = self.bytes.saturating_add(size(content));
        let line = format!("{}\n{name}\n{}\n{}", self.digest, content.len(), hash(content));
        self.digest = hash(line.as_bytes());
        let fits = self.files <= FILES && self.bytes <= BYTES && size(content) <= LARGEST;
        fits.then_some(()).ok_or(Refused::TooMuch)
    }
}

/// Whether all in `vault` may go, by what lies on the disk, before anything stops for it.
pub fn check(vault: &Vault) -> Result<u64, Refused> {
    let (mut files, mut bytes) = (1, 0_u64);
    for name in names(vault)? {
        let size = vault.size(&name)?;
        files += 1;
        bytes = bytes.saturating_add(size);
        if size > LARGEST {
            return Err(Refused::TooMuch);
        }
    }
    (files <= FILES && bytes <= BYTES)
        .then_some(bytes)
        .ok_or(Refused::TooMuch)
}

/// All that goes from a vault nothing changes any more.
pub struct Load<'a> {
    vault: &'a Vault,
    settings: Vec<u8>,
    names: Vec<String>,
    pub sum: Sum,
}

impl Load<'_> {
    /// Reads all of `vault` once to say what it comes to; `goes_on` is asked before each file.
    pub fn of<'a>(vault: &'a Vault, settings: &Settings, goes_on: impl Fn() -> bool) -> Result<Load<'a>, Refused> {
        let settings = serde_json::to_vec(settings).map_err(io::Error::from)?;
        let mut load = Load {
            vault,
            settings,
            names: std::iter::once(SETTINGS.to_owned()).chain(names(vault)?).collect(),
            sum: Sum::default(),
        };
        let mut sum = Sum::default();
        for at in 0..load.names.len() {
            if !goes_on() {
                return Err(Refused::Other);
            }
            if let Some((name, content)) = load.file(at)? {
                sum.add(&name, &content)?;
            }
        }
        load.sum = sum;
        Ok(load)
    }

    /// The name and the content of the file at `at`; none after the last.
    pub fn file(&self, at: usize) -> Result<Option<(String, Vec<u8>)>, Refused> {
        let Some(name) = self.names.get(at) else {
            return Ok(None);
        };
        let content = if name == SETTINGS {
            self.settings.clone()
        } else {
            let gone = || Refused::Kept(io::ErrorKind::NotFound.into());
            self.vault.read_bytes(name)?.ok_or_else(gone)?
        };
        Ok(Some((name.clone(), form(name, content)?)))
    }
}

/// What came here so far, sealed anew in a vault of its own.
pub struct Arrived {
    vault: Vault,
    sum: Sum,
}

impl Arrived {
    /// Goes on with what `vault` holds, or begins `anew`.
    pub fn open(vault: Vault, anew: bool) -> Result<Arrived, Refused> {
        if anew {
            for name in vault.names()? {
                vault.remove(&name)?;
            }
        }
        let sum = vault.read(ARRIVAL)?.unwrap_or_default();
        Ok(Arrived { vault, sum })
    }

    pub fn sum(&self) -> &Sum {
        &self.sum
    }

    /// Takes the next file, which has to have the mark `is`.
    pub fn add(&mut self, name: &str, content: Vec<u8>, is: &str) -> Result<(), Refused> {
        if hash(&content) != is {
            return Err(Refused::Other);
        }
        let mut sum = self.sum.clone();
        sum.add(name, &content)?;
        let content = form(name, content)?;
        self.vault.write_bytes(name, content.clone())?;
        if self.vault.read_bytes(name)?.as_ref() != Some(&content) {
            return Err(Refused::Other);
        }
        self.vault.write(ARRIVAL, &sum)?;
        self.sum = sum;
        Ok(())
    }

    /// Whether just what was announced as `load` is here, and all that belongs to it can be read.
    pub fn is_whole(&self, load: &Sum) -> Result<bool, Refused> {
        if self.sum != *load || settings(&self.vault)?.is_none() {
            return Ok(false);
        }
        let mut files = 0;
        for name in self.vault.names()? {
            if name != ARRIVAL {
                self.vault.read_bytes(&name)?;
                files += 1;
            }
        }
        Ok(files == load.files)
    }
}

/// The settings that came along; none once [`settled`] was called.
pub fn settings(vault: &Vault) -> io::Result<Option<Settings>> {
    vault.read(SETTINGS)
}

/// The settings that came along are in the server's book.
pub fn settled(vault: &Vault) -> io::Result<()> {
    vault.remove(ARRIVAL)?;
    vault.remove(SETTINGS)
}

#[cfg(test)]
mod tests;
