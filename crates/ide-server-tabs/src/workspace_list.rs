//! The list of workspaces the server owns (docs/phase-25.md, E378–E382, E388): reading and migrating its file,
//! making, taking off, naming, ordering and trusting workspaces, each change at a revision clients can name.

use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "testing"))]
use std::sync::Arc;

pub use ide_server_common::origin::Asker;
use ide_wire::{NewWorkspace, WorkspaceEntry, WorkspaceList};

use crate::apart::set_apart;
use crate::entries::workspace_entry as entry;
pub use crate::kept::{VERSION, resolved};
use crate::kept::{Workspace, folder_name, new_id};
pub use crate::store::Refusal;
use crate::store::Tabs;
#[cfg(any(test, feature = "testing"))]
pub use crate::trust::Remembered;
pub use crate::trust::{OnDisk, Trust};

impl Tabs {
    pub fn list(&self) -> WorkspaceList {
        let kept = self.kept();
        WorkspaceList {
            revision: kept.revision,
            workspaces: kept.workspaces.iter().filter(|w| w.owned()).map(entry).collect(),
        }
    }

    pub fn find(&self, id: &str) -> Option<Workspace> {
        self.kept().workspaces.into_iter().find(|w| w.owned() && w.id == id)
    }

    /// Makes the workspace `new` asks for, relative folders below `home`, or gives the one of the same folder; trusts
    /// it when asked as [`Tabs::set_trusted`] does, and says why where it cannot.
    pub fn create(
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
        if self.is_apart(&folder) {
            return Err(Refusal::Refused(set_apart().to_owned()));
        }
        if new.make_folder && !folder.exists() {
            std::fs::create_dir(&folder).map_err(|error| Refusal::Refused(error.to_string()))?;
        }
        let folder = std::fs::canonicalize(&folder).map_err(|error| Refusal::Refused(error.to_string()))?;
        if !folder.is_dir() {
            return Err(Refusal::Refused(format!("{} is not a folder", folder.display())));
        }
        // A link in the path may lead elsewhere by now.
        if self.is_apart(&folder) {
            return Err(Refusal::Refused(set_apart().to_owned()));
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
                    trusts(from, found);
                    found.runs_untrusted |= allowed;
                }
                return Ok(entry(found));
            }
            let passing = kept.workspaces.iter().position(|w| !w.owned() && w.folder == folder);
            let mut workspace = Workspace {
                id: new_id(),
                name,
                path: shown(&folder),
                orders: true,
                runs_untrusted: allowed,
                folder,
                ..Workspace::default()
            };
            if new.trust {
                trusts(from, &mut workspace);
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

    /// Takes the workspace `id` off the list and gives what it was; its folder stays as it is.
    pub fn remove(&self, id: &str) -> Result<Workspace, Refusal> {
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
    pub fn rename(&self, id: &str, name: &str, revision: u64) -> Result<(), Refusal> {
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
    pub fn move_to(&self, id: &str, to: usize, revision: u64) -> Result<(), Refusal> {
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
    /// as a whole only lets new work run from then on, untrusted: its hooks and settings stay without trust.
    pub fn set_trusted(&self, id: &str, trusted: bool, from: &Asker) -> Result<PathBuf, Refusal> {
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
                    trusts(from, workspace);
                }
                workspace.runs_untrusted = allowed || (trusted && workspace.runs_untrusted);
            }
            Ok(())
        })?;
        Ok(workspace.folder)
    }
}

/// `folder` with `~` for the home folder.
pub fn shown(folder: &Path) -> String {
    let home = ide_core::paths::home();
    match folder.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => folder.display().to_string(),
    }
}

fn trusts(asker: &Asker, workspace: &mut Workspace) {
    workspace.trusted_on_phone = asker.on_phone;
    workspace.trusted_by = Some(asker.actor.clone());
}

#[cfg(any(test, feature = "testing"))]
impl Tabs {
    /// Puts `folder` on the list as it is, trusted or not in a trust kept in memory, for tests of what the server does
    /// with a workspace.
    pub fn list_for_test(&self, folder: &Path, trusted: bool) -> String {
        let trust = Arc::new(Remembered::default());
        for listed in self.kept().workspaces.iter().filter(|listed| listed.trusted) {
            let _ = trust.trust(&listed.folder);
        }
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
    pub fn let_run_for_test(&self, folder: &Path) {
        self.change(|kept| {
            for workspace in kept.workspaces.iter_mut().filter(|w| w.folder == folder) {
                workspace.runs_untrusted = true;
            }
        });
    }
}

#[cfg(test)]
mod tests;
