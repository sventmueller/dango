//! The list of workspaces the server owns (docs/phase-25.md, E378–E382, E388): reading and migrating its file,
//! making, taking off, naming, ordering and trusting workspaces, each change at a revision clients can name.

use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use ide_core::LockIgnoringPoison;
use ide_core::LockRepairing;
use ide_core::actor::{self, Actor};
use ide_core::explain::Explained;

use super::KEPT_LOCK;
use ide_wire::{NewWorkspace, WorkspaceEntry, WorkspaceList};

use super::{Kept, Tabs, Workspace, folder_name};

/// The version of `server-state.json` whose workspaces have ids (2) and whose agent and terminal tabs the server keeps
/// have ids as well (3, docs/phase-30.md, E436).
pub(crate) const VERSION: u32 = 3;

/// Where trust is kept: `trust.json`, which the server alone writes (E382), or a stand-in in tests.
pub(crate) trait Trust: Send + Sync {
    fn is_trusted(&self, folder: &Path) -> bool;
    fn trust(&self, folder: &Path) -> Result<(), Explained>;
    fn revoke(&self, folder: &Path) -> Result<(), Explained>;
    /// Whether `folder` holds far more than a project, such as a home folder, so it is never trusted as a whole.
    fn too_broad(&self, folder: &Path) -> bool {
        ide_project::trust::too_broad(&resolved(folder), &resolved(&ide_core::paths::home()))
    }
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
pub(super) fn listed(kept: &Kept) -> Vec<(WorkspaceEntry, bool)> {
    (kept.workspaces.iter())
        .filter(|w| w.owned())
        .map(|w| (entry(w), w.runs_untrusted))
        .collect()
}

/// A new id: 128 random bits in hex.
pub(super) fn new_id() -> String {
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
pub(crate) fn resolved(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// Brings a file of an older version up to [`VERSION`].
pub(super) fn migrate(kept: &mut Kept) {
    if kept.version < 2 {
        give_ids(kept);
    }
    keep_pending_tabs(kept);
    kept.version = VERSION;
    kept.revision += 1;
}

/// Makes the tabs an older server opened for the iPhone its own; one whose agent never named its session cannot be
/// resumed and goes.
fn keep_pending_tabs(kept: &mut Kept) {
    for workspace in &mut kept.workspaces {
        workspace
            .tabs
            .retain(|tab| tab.kept() || !(tab.pending && tab.backing == ide_companion::Backing::Agent(String::new())));
        for tab in workspace.tabs.iter_mut().filter(|tab| tab.pending && !tab.kept()) {
            tab.id = new_id();
        }
    }
}

/// Gives every workspace of this machine an id, once per folder; remote workspaces a Mac showed from other servers stay
/// passing entries.
fn give_ids(kept: &mut Kept) {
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
}

fn entry(workspace: &Workspace) -> WorkspaceEntry {
    WorkspaceEntry {
        id: workspace.id.clone(),
        folder: workspace.folder.clone(),
        name: workspace.name.clone(),
        shown: workspace.path.clone(),
        trusted: workspace.trusted,
        trusted_by: trusted_by(workspace),
    }
}

/// Who trusted `workspace`: a server of 1.0.48 kept only that it was done on the phone.
fn trusted_by(workspace: &Workspace) -> Option<Actor> {
    let phone = || workspace.trusted_on_phone.then(|| Actor::of(actor::PHONE));
    (workspace.trusted_by.clone().or_else(phone)).filter(|_| workspace.trusted)
}

impl Tabs {
    /// Keeps the workspaces in `file` from now on, starting with what it holds; a file that exists but cannot be read
    /// is left alone, and this run keeps nothing.
    pub(crate) fn keep_in(&self, file: PathBuf) {
        let loaded = super::stored::read(&file);
        let mut read = loaded.kept;
        super::after_restart(&mut read);
        *self.kept.lock_repairing(KEPT_LOCK, |_| {}) = read;
        *self.file.lock_repairing(KEPT_LOCK, |_| {}) = loaded.writable.then_some(file);
        let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {}).clone();
        if let Err(error) = self.save(&kept) {
            ide_core::diag::report("server", format!("the workspaces were not kept: {error}"));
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
    /// it when asked as [`Tabs::set_trusted`] does, and says why where it cannot.
    pub(crate) fn create(
        &self,
        new: NewWorkspace,
        home: &Path,
        from: &Asker,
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
        let allowed = new.trust && trust.too_broad(&folder);
        let untrusted = (new.trust && !allowed && !trust.is_trusted(&folder))
            .then(|| trust.trust(&folder).err().map(|error| error.0))
            .flatten();
        let name = (new.name.as_deref().map(str::trim))
            .filter(|name| !name.is_empty())
            .map_or_else(|| folder_name(&folder), str::to_owned);
        let entry = self.commit(|kept| {
            let found = (kept.workspaces.iter_mut())
                .filter(|w| w.owned())
                .find(|w| resolved(&w.folder) == folder);
            if let Some(found) = found {
                if new.trust {
                    from.trusts(found);
                    found.runs_untrusted |= allowed;
                }
                return Ok(entry(found));
            }
            let passing = kept.workspaces.iter().position(|w| !w.owned() && w.folder == folder);
            let mut workspace = Workspace {
                id: new_id(),
                name,
                path: crate::cloud::state::shown(&folder),
                orders: true,
                runs_untrusted: allowed,
                folder,
                ..Workspace::default()
            };
            if new.trust {
                from.trusts(&mut workspace);
            }
            let made = entry(&workspace);
            match passing.and_then(|at| kept.workspaces.get_mut(at)) {
                Some(entry) => {
                    entry.id = workspace.id;
                    entry.name = workspace.name;
                    entry.path = workspace.path;
                    entry.orders = true;
                    entry.trusted_on_phone = workspace.trusted_on_phone;
                    entry.trusted_by = workspace.trusted_by;
                    entry.runs_untrusted |= allowed;
                    entry.remote = None;
                }
                None => kept.workspaces.push(workspace),
            }
            Ok(made)
        })?;
        let found = self.find(&entry.id).map_or(entry, |workspace| self::entry(&workspace));
        Ok((found, untrusted))
    }

    /// Takes the workspace `id` off the list and gives what it was; its folder stays as it is (E381).
    pub(crate) fn remove(&self, id: &str) -> Result<Workspace, Refusal> {
        self.commit(|kept| {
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
        self.commit(|kept| {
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
        self.commit(|kept| {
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

    /// Trusts the folder of workspace `id` or takes the trust back, and gives its folder. A folder too broad to trust
    /// as a whole only lets new work run from then on, untrusted (E478): its hooks and settings stay without trust.
    pub(crate) fn set_trusted(&self, id: &str, trusted: bool, from: &Asker) -> Result<PathBuf, Refusal> {
        let workspace = self.find(id).ok_or(Refusal::Unknown)?;
        let trust = self.trust();
        let allowed = trusted && trust.too_broad(&workspace.folder);
        let done = if allowed {
            Ok(())
        } else if trusted {
            trust.trust(&workspace.folder)
        } else {
            trust.revoke(&workspace.folder)
        };
        done.map_err(|error| Refusal::Refused(error.0))?;
        self.commit(|kept| {
            if let Some(workspace) = kept.workspaces.iter_mut().find(|w| w.owned() && w.id == id) {
                workspace.trusted_on_phone = false;
                workspace.trusted_by = None;
                if trusted {
                    from.trusts(workspace);
                }
                workspace.runs_untrusted = allowed || (trusted && workspace.runs_untrusted);
            }
            Ok(())
        })?;
        Ok(workspace.folder)
    }
}

/// Who asks for a change of the list, as the server tells from the connection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Asker {
    pub(crate) actor: Actor,
    /// It is no client at a Mac or at the server's own machine, so the Mac shows where the trust came from.
    pub(crate) on_phone: bool,
}

impl Asker {
    /// `actor` on an iPhone.
    pub(crate) fn phone(actor: Actor) -> Asker {
        Asker { actor, on_phone: true }
    }

    /// A client at the server's own machine, for tests.
    #[cfg(test)]
    pub(crate) fn client() -> Asker {
        crate::origin::Origin::Local.asker()
    }

    /// Notes in `workspace` that it gave the trust.
    fn trusts(&self, workspace: &mut Workspace) {
        workspace.trusted_on_phone = self.on_phone;
        workspace.trusted_by = Some(self.actor.clone());
    }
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

    /// Lets new work run in the listed `folder` without trusting it, for tests.
    pub(crate) fn let_run_for_test(&self, folder: &Path) {
        self.change(|kept| {
            for workspace in kept.workspaces.iter_mut().filter(|w| w.folder == folder) {
                workspace.runs_untrusted = true;
            }
        });
    }
}

#[cfg(test)]
mod tests;
