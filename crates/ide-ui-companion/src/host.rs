//! What the companion asks of the app: its workspaces in the sidebar's order, their terminals and what only one app
//! has, such as orders and CI (phase 15 G4).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;

use ide_companion::{Action, CiSummary, GitSummary, Session, Status, Want};
use ide_ui_common::workspace_host::{TabId, Trust, Workspace};
use ide_ui_terminal::TerminalView;
use objc2::rc::Retained;
use splat_i18n::t;

use crate::{Answer, State};

/// Where a remote workspace's folder lies (E25).
pub struct Remote {
    /// The folder of its copy on this Mac, where its agents are looked up.
    pub base: PathBuf,
    /// The server.
    pub host: String,
    /// The folder there, empty for the home folder.
    pub folder: String,
}

/// A terminal tab as the iPhone lists it.
pub struct Terminal {
    /// The tab.
    pub tab: TabId,
    /// Its title.
    pub title: String,
    /// Whether it runs something, waits or failed.
    pub status: Status,
    /// What it runs, or its folder.
    pub detail: String,
}

/// The accounts of one agent as the app keeps them (E238).
pub struct KeptAccounts {
    pub harness: ide_session::accounts::Harness,
    /// The agent's name as the app's menu heads its accounts.
    pub name: String,
    /// The own login first.
    pub all: Vec<ide_session::accounts::Account>,
    /// The id of the one new sessions run with.
    pub active: String,
}

/// The app the companion belongs to.
pub trait Host {
    /// The link's state in the running app.
    fn state(&self) -> Rc<State>;
    /// The CloudKit container the iPhone app reads.
    fn container(&self) -> &str;
    /// The open workspaces in the order the sidebar lists them.
    fn workspaces(&self) -> Vec<Workspace>;
    /// The workspace's name as the sidebar shows it.
    fn title(&self, workspace: Workspace) -> String;
    /// Where a remote workspace's folder lies, `None` for a local one.
    fn remote(&self, workspace: Workspace) -> Option<Remote>;
    /// Whether the server of a remote workspace shows it to the iPhone itself, so this Mac leaves it out (E301).
    fn published(&self, workspace: Workspace) -> bool {
        let _ = workspace;
        false
    }
    /// The id the server of a remote workspace shows it to the iPhone by, which lets the iPhone leave this Mac's
    /// entry out where it reads that server itself.
    fn served(&self, workspace: Workspace) -> Option<String> {
        let _ = workspace;
        None
    }
    /// The branch and changes the Git panel read last.
    fn git(&self, workspace: Workspace) -> Option<GitSummary>;
    /// The workspace's terminal tabs.
    fn terminals(&self, workspace: Workspace) -> Vec<Terminal>;
    /// The view of terminal `tab`, its shell started if the workspace trusts it and it never showed.
    fn terminal_view(&self, workspace: Workspace, tab: TabId) -> Option<Retained<TerminalView>>;
    /// The program terminal `tab` runs in place of a waiting shell.
    fn running(&self, workspace: Workspace, tab: TabId) -> Option<String>;
    /// Opens a terminal in `cwd` of the workspace that runs `command` if there is one.
    fn open_terminal(&self, workspace: Workspace, cwd: &Path, command: Option<String>) -> Option<TabId>;
    /// The files below `root` with changes an editor has not saved.
    fn unsaved_below(&self, root: &Path) -> Vec<PathBuf>;

    /// The id of terminal `tab` in the app's server, while its program runs there.
    fn server_terminal(&self, workspace: Workspace, tab: TabId) -> Option<u64> {
        let _ = (workspace, tab);
        None
    }
    /// Whether the user trusts `folder`, where an agent tab of the workspace works.
    fn folder_trusted(&self, workspace: Workspace, folder: &Path) -> bool {
        let _ = folder;
        workspace.is_trusted()
    }
    /// Whether threads and terminals start in a workspace the user does not trust, as in an app whose trust only
    /// decides whether the project's own hooks and settings load.
    fn runs_untrusted(&self) -> bool {
        false
    }
    /// Whether this app takes orders of the Software Factory.
    fn orders(&self) -> bool {
        false
    }
    /// The state of the workspace's CI.
    fn ci(&self, workspace: Workspace) -> Option<CiSummary> {
        let _ = workspace;
        None
    }
    /// The sessions beyond terminals and agent threads, such as orders; `id` is the workspace's id there.
    fn more_sessions(&self, workspace: Workspace, id: &str) -> Vec<Session> {
        let _ = (workspace, id);
        Vec::new()
    }
    /// Carries out an action only this app knows, such as an order's; `prefix` starts this Mac's workspace ids.
    fn act(&self, prefix: &str, action: &Action, answer: Answer) {
        let _ = (prefix, action);
        answer.refuse(unsupported());
    }
    /// The accounts of each agent the app's menu lists, none while the user did not turn accounts on (E238).
    fn accounts(&self) -> Vec<KeptAccounts> {
        Vec::new()
    }
    /// Makes account `id` of `harness` the one the agent's new sessions run with.
    fn use_account(&self, harness: ide_session::accounts::Harness, id: &str) {
        let _ = (harness, id);
    }
    /// Reads `account`'s usage when its report is old; the answer goes to the agent tabs' state.
    fn read_usage(&self, account: &ide_session::accounts::Account) {
        let _ = account;
    }
    /// Answers a fetch only this app knows.
    fn fetch(&self, prefix: &str, want: &Want, answer: Answer) {
        let _ = (prefix, want);
        answer.refuse(unsupported());
    }
}

/// Why a command this app does not know was refused.
fn unsupported() -> &'static str {
    t("Das kann diese App auf dem Mac nicht.")
}

static HOST: OnceLock<&'static (dyn Host + Sync)> = OnceLock::new();

/// Makes `host` the app the companion belongs to; once, before [`crate::launched`].
pub fn install(host: &'static (dyn Host + Sync)) {
    let _ = HOST.set(host);
}

/// The app the companion belongs to, `None` before it installed itself.
pub(crate) fn installed() -> Option<&'static (dyn Host + Sync)> {
    HOST.get().copied()
}

/// The app the companion belongs to.
#[expect(
    clippy::expect_used,
    reason = "the app installs its host at startup, before any view of this crate exists"
)]
pub fn host() -> &'static (dyn Host + Sync) {
    *HOST
        .get()
        .expect("the app installs its host before the companion starts")
}

#[cfg(test)]
mod tests {
    use ide_companion::{Forwarded, Want};
    use ide_ui_common::workspace_host::TabId;

    use super::*;
    use crate::testing::{Room, answer, stage};

    #[test]
    fn an_app_without_the_extras_of_one_app_does_without_them() {
        let _stage = stage(vec![Room::new(1, None), Room::new(2, None).untrusted()]);
        let app = installed().expect("the test's app");
        let (trusted, untrusted) = (Room::new(1, None).workspace(), Room::new(2, None).workspace());
        assert_eq!(app.server_terminal(trusted, TabId::new(3)), None);
        assert!(app.folder_trusted(trusted, Path::new("/elsewhere")));
        assert!(!app.folder_trusted(untrusted, Path::new("/elsewhere")));
        assert!(!app.orders());
        assert!(app.ci(trusted).is_none());
        assert!(app.more_sessions(trusted, "mac-1").is_empty());
        let (sent, got) = answer();
        app.act(
            "mac",
            &Action::RerunCi {
                workspace: "mac-1".into(),
                run: "r".into(),
            },
            sent,
        );
        assert_eq!(got.try_recv().ok(), Some(Forwarded::refused(unsupported())));
        let (sent, got) = answer();
        app.fetch(
            "mac",
            &Want::Ci {
                workspace: "mac-1".into(),
            },
            sent,
        );
        assert_eq!(got.try_recv().ok(), Some(Forwarded::refused(unsupported())));
        assert_eq!(host().container(), app.container());
    }
}
