//! What a window shows of a remote workspace: which panels it offers, its row among the workspaces, and when the files
//! there are looked at again.

use ide_remote::State;
use ide_ui_common::workbench::Panel;
use ide_ui_remote::Remote;
use splat_i18n::t;

use super::WindowController;

/// Why worktree threads, which need the folder on this Mac, are greyed in a remote workspace.
pub(crate) fn unavailable() -> &'static str {
    t("In einem entfernten Arbeitsbereich nicht verfügbar: Worktrees gibt es nur für Ordner auf diesem Mac.")
}

/// Whether a remote workspace offers `panel`: the central workspace, its workspaces, its files, the search in them, the problems the servers
/// of its copy report, Git on the server, its agents, the tests, debugger, containers and CI of the server and the
/// Software Factory and the automations there.
pub(crate) fn offers(panel: Panel) -> bool {
    matches!(
        panel,
        Panel::Central
            | Panel::Workspaces
            | Panel::Files
            | Panel::Search
            | Panel::Problems
            | Panel::Git
            | Panel::Agents
            | Panel::Tests
            | Panel::Debug
            | Panel::Containers
            | Panel::Ci
            | Panel::Leitstand
            | Panel::Automation
    )
}

/// The files there of the remote workspace `controller`'s window shows may have changed, as `trigger` says.
pub(crate) fn sync(controller: &WindowController, trigger: ide_ui_remote::Trigger) {
    if let Some(remote) = crate::window::remote_of(controller) {
        remote.sync(trigger);
    }
}

pub(crate) fn row(remote: &Remote) -> ide_ui_workspaces::Remote {
    let target = remote.target();
    ide_ui_workspaces::Remote {
        account: target.account(),
        folder: target.folder.clone(),
        connection: connection(&remote.state()),
    }
}

fn connection(state: &State) -> ide_ui_workspaces::Connection {
    match state {
        State::Connecting => ide_ui_workspaces::Connection::Connecting,
        State::Connected => ide_ui_workspaces::Connection::Connected,
        State::Closed | State::Disconnected(_) => ide_ui_workspaces::Connection::Disconnected,
        State::Failed(_) => ide_ui_workspaces::Connection::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_workspace_offers_its_files_git_agents_tools_and_factory() {
        let offered: Vec<Panel> = Panel::ALL.into_iter().filter(|panel| offers(*panel)).collect();
        assert_eq!(
            offered,
            [
                Panel::Central,
                Panel::Workspaces,
                Panel::Files,
                Panel::Search,
                Panel::Problems,
                Panel::Agents,
                Panel::Leitstand,
                Panel::Automation,
                Panel::Git,
                Panel::Tests,
                Panel::Debug,
                Panel::Containers,
                Panel::Ci
            ]
        );
    }

    #[test]
    fn a_connection_that_ended_or_was_closed_shows_as_disconnected() {
        use ide_ui_workspaces::Connection;
        assert_eq!(connection(&State::Connected), Connection::Connected);
        assert_eq!(connection(&State::Closed), Connection::Disconnected);
        assert_eq!(
            connection(&State::Disconnected("reset".into())),
            Connection::Disconnected
        );
        assert_eq!(connection(&State::Failed("refused".into())), Connection::Failed);
        assert_eq!(connection(&State::Connecting), Connection::Connecting);
    }

    #[test]
    fn what_a_remote_workspace_lacks_is_said_in_one_sentence() {
        assert!(unavailable().to_lowercase().contains("worktree"), "{}", unavailable());
    }

    #[test]
    fn a_row_shows_the_account_the_folder_there_and_a_closed_connection() {
        let dir = ide_core::testing::scratch("remote-row");
        let workspace = ide_remote_testing::Workspace::new(&dir, "/srv/app");
        let row = row(&workspace.remote);
        assert_eq!(row.account, "dev@server.invalid:2222");
        assert_eq!(row.folder, "/srv/app");
        assert_eq!(row.connection, ide_ui_workspaces::Connection::Disconnected);
    }
}
