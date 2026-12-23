//! The self-test's hooks of `server_workspaces.rs`.

use super::*;

/// How long a self-test waits for the server to list a folder before it opens it the way the app does.
const LISTED_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

/// Has the server list `folder` before the self-test opens it, so its window opens in the same turn as before the
/// server owned the workspaces; a server that does not answer leaves it to the app's own way.
pub(crate) fn list_workspace_at_once(cx: &AppContext, folder: &Path) {
    if cx.server_workspaces().entry_of(folder).is_some() {
        return;
    }
    let Some(client) = cx.server().client() else {
        return;
    };
    let new = NewWorkspace {
        folder: cx.server_workspaces().resolved(folder),
        name: None,
        make_folder: false,
        trust: false,
    };
    if let Ok(Reply::Workspace(entry)) =
        ide_servers::failure::answer(client.call(Call::CreateWorkspace(new), LISTED_WITHIN))
    {
        cx.server_workspaces().note(entry);
    }
}
