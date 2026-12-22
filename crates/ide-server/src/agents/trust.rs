//! What a session a client starts may do in its folder (E22, E478): where the server has its own word on the folder,
//! that counts rather than what the client says.

use std::path::{Path, PathBuf};
use std::sync::Weak;

use ide_core::explain::Explained;
use ide_session::PortableLaunch;

use crate::cloud::open;
use crate::hub::Hub;
use crate::tabs::workspace_list::resolved;

/// Has `launch` run with no more trust than its folder has, or says why nothing starts there, as for a tab. A client
/// `here`, on the server's own machine, speaks for a folder the server does not list.
pub(super) fn settle(hub: &Hub, launch: &mut PortableLaunch, here: bool) -> Result<(), &'static str> {
    let trusted = trusted(hub, &launch.folder, here)?;
    launch.trusted &= trusted;
    launch.checkpoints &= trusted;
    Ok(())
}

/// Whether an agent that starts in `folder` now is trusted, or why none does.
fn trusted(hub: &Hub, folder: &Path, here: bool) -> Result<bool, &'static str> {
    let trusts = hub.tabs().trusts(folder);
    let (trusted, runs) = match listed(hub, folder) {
        Some(workspace) => {
            let place = open::place_of(&workspace)?;
            (place.trusted || trusts, place.runs() || trusts)
        }
        None => (trusts || here, trusts || here),
    };
    if runs { Ok(trusted) } else { Err(open::not_trusted()) }
}

/// Whether only the word of a client on this machine speaks for `folder`, so nothing the user takes back ends it.
pub(super) fn is_unknown(hub: &Hub, folder: &Path) -> bool {
    listed(hub, folder).is_none() && !hub.tabs().trusts(folder)
}

/// What a session asks before its agent starts again in `folder`, which a client on this machine `vouched` for or not:
/// the user may have taken the trust back since.
pub(super) fn gate(hub: Weak<Hub>, folder: PathBuf, vouched: bool) -> ide_session::TrustGate {
    Box::new(move || match hub.upgrade() {
        Some(hub) => trusted(&hub, &folder, vouched).map_err(|why| Explained(why.to_owned())),
        None => Err(Explained(open::not_trusted().to_owned())),
    })
}

/// Whether a program may start in `folder`: nowhere the server lists as not trusted and not allowed to run so either.
pub(crate) fn may_run_in(hub: &Hub, folder: &Path) -> bool {
    listed(hub, folder).is_none_or(|workspace| workspace.runs() || hub.tabs().trusts(folder))
}

/// The workspace `folder` is in, the innermost where several hold it.
fn listed(hub: &Hub, folder: &Path) -> Option<crate::tabs::Workspace> {
    let folder = resolved(folder);
    (hub.tabs().kept().workspaces.into_iter())
        .map(|workspace| (resolved(&workspace.folder), workspace))
        .filter(|(held, _)| folder.starts_with(held))
        .max_by_key(|(held, workspace)| (held.components().count(), workspace.owned()))
        .map(|(_, workspace)| workspace)
}

#[cfg(test)]
mod tests;
