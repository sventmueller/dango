//! The list of workspaces the server owns (docs/phase-25.md, E378–E382, E388): reading and migrating its file,
//! making, taking off, naming, ordering and trusting workspaces, each change at a revision clients can name.

use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use ide_core::LockIgnoringPoison;
use ide_core::LockRepairing;
use ide_core::explain::Explained;

use super::KEPT_LOCK;
use ide_wire::{NewWorkspace, WorkspaceEntry, WorkspaceList};

use super::{Kept, Tabs, Workspace, folder_name};

/// The version of `server-state.json` whose workspaces have ids.
pub(crate) const VERSION: u32 = 2;

/// Where trust is kept: `trust.json`, which the server alone writes (E382), or a stand-in in tests.
pub(crate) trait Trust: Send + Sync {
    fn is_trusted(&self, folder: &Path) -> bool;
    fn trust(&self, folder: &Path) -> Result<(), Explained>;
    fn revoke(&self, folder: &Path) -> Result<(), Explained>;
}

/// The trust file in the data folder.
pub(crate) struct OnDisk;

impl Trust for OnDisk {
    fn is_trusted(&self, folder: &Path) -> bool {
        ide_project::TrustStore::open().is_trusted(folder)
    }

    fn trust(&self, folder: &Path) -> Result<(), Explained> {
        ide_project::TrustStore::open()
            .trust(folder)
            .map_err(|error| Explained::of(&error))
    }

    fn revoke(&self, folder: &Path) -> Result<(), Explained> {
        (ide_project::TrustStore::open().revoke(folder))
            .map(|_| ())
            .map_err(|error| Explained::of(&error))
    }
}

/// Why a change of the list was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// No workspace of the list has the id.
    Unknown,
    /// The list moved past the revision the client saw; it is at this one.
    Stale(u64),
    /// Refused, with why in the user's words.
    Refused(String),
}

/// What identifies the list as clients see it, so a change of anything else does not raise the revision.
pub(super) fn listed(kept: &Kept) -> Vec<(&str, &Path, &str, bool, bool)> {
    (kept.workspaces.iter())
        .filter(|w| w.owned())
        .map(|w| {
            (
                w.id.as_str(),
                w.folder.as_path(),
                w.name.as_str(),
                w.trusted,
                w.trusted_on_phone,
            )
        })
        .collect()
}

/// A new id: 128 random bits in hex.
fn new_id() -> String {
    let mut bytes = [0_u8; 16];
    if let Err(error) = getrandom::fill(&mut bytes) {
        ide_core::diag::report("server", format!("no random bytes for a workspace id: {error}"));
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        bytes = nanos.to_le_bytes();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `folder` resolved on disk, `folder` itself where it does not resolve.
fn resolved(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// Reads the server's file: a damaged one is put aside and the last good copy taken; one of an older version gets ids
/// for the workspaces of this machine, which become the list (E388).
pub(super) fn read(file: &Path) -> Kept {
    let backup = file.with_extension("json.bak");
    let mut kept = match std::fs::read(file) {
        Ok(bytes) => match serde_json::from_slice::<Kept>(&bytes) {
            Ok(kept) => {
                if let Err(error) = std::fs::write(&backup, &bytes) {
                    ide_core::diag::report("server", format!("the workspaces have no backup: {error}"));
                }
                kept
            }
            Err(error) => {
                let aside = file.with_extension(format!("damaged-{}.json", now()));
                ide_core::diag::report(
                    "server",
                    format!("server-state.json was damaged ({error}), kept as {}", aside.display()),
                );
                if let Err(error) = std::fs::rename(file, &aside) {
                    ide_core::diag::report("server", format!("the damaged state was not put aside: {error}"));
                }
                std::fs::read(&backup)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default()
            }
        },
        Err(_) => Kept::default(),
    };
    if kept.version < VERSION {
        if file.exists()
            && let Err(error) = std::fs::copy(file, file.with_extension(format!("v{}.json", kept.version)))
        {
            ide_core::diag::report("server", format!("the older state was not kept: {error}"));
        }
        migrate(&mut kept);
    }
    kept
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Gives every workspace of this machine an id, once per folder; remote workspaces a Mac showed from other servers stay
/// passing entries.
fn migrate(kept: &mut Kept) {
    let mut folders: Vec<PathBuf> = Vec::new();
    for workspace in kept.workspaces.iter_mut().filter(|w| w.remote.is_none() && !w.owned()) {
        let folder = resolved(&workspace.folder);
        if folders.contains(&folder) {
            continue;
        }
        folders.push(folder.clone());
        workspace.folder = folder;
        workspace.id = new_id();
        if workspace.name.is_empty() {
            workspace.name = folder_name(&workspace.folder);
        }
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    kept.workspaces.retain(|w| {
        if !w.owned() {
            return true;
        }
        let first = !seen.contains(&w.folder);
        seen.push(w.folder.clone());
        first
    });
    kept.version = VERSION;
    kept.revision += 1;
}

fn entry(workspace: &Workspace) -> WorkspaceEntry {
    WorkspaceEntry {
        id: workspace.id.clone(),
        folder: workspace.folder.clone(),
        name: workspace.name.clone(),
        shown: workspace.path.clone(),
        trusted: workspace.trusted,
        trusted_on_phone: workspace.trusted && workspace.trusted_on_phone,
    }
}

impl Tabs {
    /// Keeps the workspaces in `file` from now on, starting with what it holds.
    pub(crate) fn keep_in(&self, file: PathBuf) {
        let read = read(&file);
        let migrated = read.version != self.kept.lock_repairing(KEPT_LOCK, |_| {}).version || !file.exists();
        *self.kept.lock_repairing(KEPT_LOCK, |_| {}) = read;
        *self.file.lock_repairing(KEPT_LOCK, |_| {}) = Some(file);
        if migrated {
            let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {}).clone();
            self.save(&kept);
        }
    }

    /// Answers trust questions from `trust` from now on, for tests.
    #[cfg(test)]
    pub(crate) fn use_trust(&self, trust: Arc<dyn Trust>) {
        *self.trust.lock_repairing(KEPT_LOCK, |_| {}) = trust;
    }

    /// The list as clients read it.
    pub(crate) fn list(&self) -> WorkspaceList {
        let kept = self.kept();
        WorkspaceList {
            revision: kept.revision,
            workspaces: kept.workspaces.iter().filter(|w| w.owned()).map(entry).collect(),
        }
    }

    /// The workspace of the list with `id`.
    pub(crate) fn find(&self, id: &str) -> Option<Workspace> {
        self.kept().workspaces.into_iter().find(|w| w.owned() && w.id == id)
    }

    /// Makes the workspace `new` asks for, relative folders below `home`, or gives the one of the same folder; trusts
    /// it when asked, and says why where it cannot.
    pub(crate) fn create(
        &self,
        new: NewWorkspace,
        home: &Path,
        from: Asker,
    ) -> Result<(WorkspaceEntry, Option<String>), Refusal> {
        let folder = if new.folder.is_absolute() {
            new.folder.clone()
        } else {
            home.join(&new.folder)
        };
        if new.make_folder && !folder.exists() {
            std::fs::create_dir(&folder).map_err(|error| Refusal::Refused(error.to_string()))?;
        }
        let folder = std::fs::canonicalize(&folder).map_err(|error| Refusal::Refused(error.to_string()))?;
        if !folder.is_dir() {
            return Err(Refusal::Refused(format!("{} is not a folder", folder.display())));
        }
        let trust = self.trust();
        let untrusted = (new.trust && !trust.is_trusted(&folder))
            .then(|| trust.trust(&folder).err().map(|error| error.0))
            .flatten();
        let name = (new.name.as_deref().map(str::trim))
            .filter(|name| !name.is_empty())
            .map_or_else(|| folder_name(&folder), str::to_owned);
        let entry = self.change(|kept| {
            let found = (kept.workspaces.iter_mut())
                .filter(|w| w.owned())
                .find(|w| resolved(&w.folder) == folder);
            if let Some(found) = found {
                if new.trust {
                    found.trusted_on_phone = from == Asker::Phone;
                }
                return entry(found);
            }
            let passing = kept.workspaces.iter().position(|w| !w.owned() && w.folder == folder);
            let workspace = Workspace {
                id: new_id(),
                name,
                path: crate::cloud::state::shown(&folder),
                orders: true,
                trusted_on_phone: new.trust && from == Asker::Phone,
                folder,
                ..Workspace::default()
            };
            let made = entry(&workspace);
            match passing.and_then(|at| kept.workspaces.get_mut(at)) {
                Some(entry) => {
                    entry.id = workspace.id;
                    entry.name = workspace.name;
                    entry.path = workspace.path;
                    entry.orders = true;
                    entry.trusted_on_phone = workspace.trusted_on_phone;
                    entry.remote = None;
                }
                None => kept.workspaces.push(workspace),
            }
            made
        });
        let found = self.find(&entry.id).map_or(entry, |workspace| self::entry(&workspace));
        Ok((found, untrusted))
    }

    /// Takes the workspace `id` off the list and gives what it was; its folder stays as it is (E381).
    pub(crate) fn remove(&self, id: &str) -> Result<Workspace, Refusal> {
        self.change(|kept| {
            let at = (kept.workspaces.iter())
                .position(|w| w.owned() && w.id == id)
                .ok_or(Refusal::Unknown)?;
            let mut removed = kept.workspaces.remove(at);
            removed.id.clear();
            let gone = removed.clone();
            removed.tabs.retain(|tab| tab.client.is_some());
            if removed.live.is_some() {
                kept.workspaces.push(removed);
            }
            Ok(gone)
        })
    }

    /// Names the workspace `id` anew, as long as the list is still at `revision`.
    pub(crate) fn rename(&self, id: &str, name: &str, revision: u64) -> Result<(), Refusal> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Refusal::Refused("a workspace needs a name".into()));
        }
        self.change(|kept| {
            if kept.revision != revision {
                return Err(Refusal::Stale(kept.revision));
            }
            let workspace = (kept.workspaces.iter_mut())
                .find(|w| w.owned() && w.id == id)
                .ok_or(Refusal::Unknown)?;
            workspace.name = name.to_owned();
            Ok(())
        })
    }

    /// Puts the workspace `id` at place `to` among the workspaces of the list, as long as it is still at `revision`.
    pub(crate) fn move_to(&self, id: &str, to: usize, revision: u64) -> Result<(), Refusal> {
        self.change(|kept| {
            if kept.revision != revision {
                return Err(Refusal::Stale(kept.revision));
            }
            let from = (kept.workspaces.iter())
                .position(|w| w.owned() && w.id == id)
                .ok_or(Refusal::Unknown)?;
            let moving = kept.workspaces.remove(from);
            let owned: Vec<usize> = (kept.workspaces.iter().enumerate())
                .filter(|(_, w)| w.owned())
                .map(|(at, _)| at)
                .collect();
            let at = owned.get(to).copied().unwrap_or(kept.workspaces.len());
            kept.workspaces.insert(at, moving);
            Ok(())
        })
    }

    /// Trusts the folder of workspace `id` or takes the trust back, and gives its folder.
    pub(crate) fn set_trusted(&self, id: &str, trusted: bool, from: Asker) -> Result<PathBuf, Refusal> {
        let workspace = self.find(id).ok_or(Refusal::Unknown)?;
        let trust = self.trust();
        let done = if trusted {
            trust.trust(&workspace.folder)
        } else {
            trust.revoke(&workspace.folder)
        };
        done.map_err(|error| Refusal::Refused(error.0))?;
        self.change(|kept| {
            if let Some(workspace) = kept.workspaces.iter_mut().find(|w| w.owned() && w.id == id) {
                workspace.trusted_on_phone = trusted && from == Asker::Phone;
            }
        });
        Ok(workspace.folder)
    }
}

/// Who asks for a change of the list: a client such as the Mac or the command line, or the iPhone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asker {
    Client,
    Phone,
}

/// Trust kept in memory for tests: a folder is trusted when it or one above it was.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Remembered(std::sync::Mutex<Vec<PathBuf>>);

#[cfg(test)]
impl Trust for Remembered {
    fn is_trusted(&self, folder: &Path) -> bool {
        self.0
            .lock_ignoring_poison()
            .iter()
            .any(|root| folder.starts_with(root))
    }

    fn trust(&self, folder: &Path) -> Result<(), Explained> {
        self.0.lock_ignoring_poison().push(folder.to_path_buf());
        Ok(())
    }

    fn revoke(&self, folder: &Path) -> Result<(), Explained> {
        self.0.lock_ignoring_poison().retain(|root| root != folder);
        Ok(())
    }
}

#[cfg(test)]
impl Tabs {
    /// Puts `folder` on the list as it is, trusted or not in a trust kept in memory, for tests of what the server does
    /// with a workspace.
    pub(crate) fn list_for_test(&self, folder: &Path, trusted: bool) -> String {
        let trust = Arc::new(Remembered::default());
        if trusted {
            let _ = trust.trust(folder);
        }
        self.use_trust(trust);
        let id = new_id();
        self.change(|kept| {
            kept.workspaces.push(Workspace {
                id: id.clone(),
                name: folder_name(folder),
                path: folder.display().to_string(),
                orders: true,
                folder: folder.to_path_buf(),
                ..Workspace::default()
            });
        });
        id
    }
}

#[cfg(test)]
mod tests;
