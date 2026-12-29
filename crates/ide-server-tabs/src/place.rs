//! What may run in a folder (E22, E478): where the server has its own word on the folder, that counts rather than what a
//! client says, and nothing new starts in one the user does not trust.

use std::path::{Path, PathBuf};

use ide_session::PortableLaunch;
use splat_i18n::t;

use crate::kept::resolved;
use crate::{Tabs, Workspace};

/// A folder and whether new work may start there.
pub struct Place {
    pub folder: PathBuf,
    pub trusted: bool,
    runs: bool,
}

impl Place {
    /// The place of a folder on no list, where new work starts only once it is `trusted`.
    pub fn unlisted(folder: PathBuf, trusted: bool) -> Place {
        Place {
            folder,
            trusted,
            runs: trusted,
        }
    }

    /// Whether new work may start there.
    pub fn runs(&self) -> bool {
        self.runs
    }
}

/// The place of `workspace`, a kept one, where new work starts as [`Workspace::runs`] says; a remote workspace's runs on
/// its own machine.
pub fn place_of(workspace: &Workspace) -> Result<Place, &'static str> {
    if workspace.remote.is_some() {
        return Err(remote_alone());
    }
    Ok(Place {
        runs: workspace.runs(),
        trusted: workspace.trusted,
        folder: workspace.folder.clone(),
    })
}

/// Why the server leaves a remote workspace's copy alone: only `ide-mirror` in the app writes it, and its Git runs on
/// its own machine.
pub fn remote_alone() -> &'static str {
    t("Ein entfernter Arbeitsbereich startet das nur, wenn Dango auf dem Mac geöffnet ist.")
}

/// Why nothing new starts in a folder, and nothing changes it, before the user trusts it.
pub fn not_trusted() -> &'static str {
    t("Dem Ordner ist noch nicht vertraut.")
}

/// Has `launch` run with no more trust than its folder has, or says why nothing starts there, as for a tab. A client
/// `here`, on the server's own machine, speaks for a folder the server does not list.
pub fn settle(tabs: &Tabs, launch: &mut PortableLaunch, here: bool) -> Result<(), &'static str> {
    let trusted = trusted(tabs, &launch.folder, here)?;
    launch.trusted &= trusted;
    launch.checkpoints &= trusted;
    Ok(())
}

/// Whether an agent that starts in `folder` now is trusted, or why none does.
pub fn trusted(tabs: &Tabs, folder: &Path, here: bool) -> Result<bool, &'static str> {
    if tabs.is_apart(folder) {
        return Err(crate::set_apart());
    }
    let trusts = tabs.trusts(folder);
    let (trusted, runs) = match listed(tabs, folder) {
        Some(workspace) => {
            let place = place_of(&workspace)?;
            (place.trusted || trusts, place.runs() || trusts)
        }
        None => (trusts || here, trusts || here),
    };
    if runs { Ok(trusted) } else { Err(not_trusted()) }
}

/// Whether only the word of a client on this machine speaks for `folder`, so nothing the user takes back ends it.
pub fn is_unknown(tabs: &Tabs, folder: &Path) -> bool {
    listed(tabs, folder).is_none() && !tabs.trusts(folder)
}

/// Whether a program may start in `folder`: nowhere the server lists as not trusted and not allowed to run so either,
/// and never in the folder set apart.
pub fn may_run_in(tabs: &Tabs, folder: &Path) -> bool {
    !tabs.is_apart(folder) && listed(tabs, folder).is_none_or(|workspace| workspace.runs() || tabs.trusts(folder))
}

/// The workspace `folder` is in, the innermost where several hold it.
fn listed(tabs: &Tabs, folder: &Path) -> Option<Workspace> {
    let folder = resolved(folder);
    (tabs.kept().workspaces.into_iter())
        .map(|workspace| (resolved(&workspace.folder), workspace))
        .filter(|(held, _)| folder.starts_with(held))
        .max_by_key(|(held, workspace)| (held.components().count(), workspace.owned()))
        .map(|(_, workspace)| workspace)
}

#[cfg(test)]
mod tests;
