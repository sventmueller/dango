//! What the companion asks of the app: its workspaces in the sidebar's order, their terminals and what only one app
//! has, such as orders and CI (phase 15 G4).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_companion::{Action, CiSummary, GitSummary, Session, Status, Want};
use ide_ui_common::workspace_host::{TabId, Trust, Workspace};
use ide_ui_terminal::TerminalView;
use objc2::rc::Retained;
use splat_i18n::t;

use crate::answer::Answer;
use crate::state::State;

/// Where a remote workspace's folder lies (E25).
pub struct Remote {
    /// The folder of its copy on this Mac, where its agents are looked up.
    pub base: PathBuf,
    pub host: String,
    /// The folder there, empty for the home folder.
    pub folder: String,
}

/// A terminal tab as the iPhone lists it.
pub struct Terminal {
    pub tab: TabId,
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

/// What the companion keeps in the app, and where the iPhone app reads it.
pub trait StateHost {
    fn state(&self) -> Rc<State>;
    /// The CloudKit container the iPhone app reads.
    fn container(&self) -> &str;
}

/// The open workspaces as the sidebar lists them.
pub trait SidebarHost {
    /// The open workspaces in the order the sidebar lists them.
    fn workspaces(&self) -> Vec<Workspace>;
    /// The workspace's name as the sidebar shows it.
    fn title(&self, workspace: Workspace) -> String;
    /// Whether the workspace's folder is still being read, before which nothing starts in it.
    fn is_opening(&self, workspace: Workspace) -> bool {
        let _ = workspace;
        false
    }
    /// Runs `then` once the workspace's folder is read, or drops it when the workspace closes before that.
    fn when_opened(&self, workspace: Workspace, then: Box<dyn FnOnce()>) {
        let _ = workspace;
        then();
    }
}

/// Where a workspace and its tabs lie beyond this app: on another machine or in a server.
pub trait PlacesHost {
    /// Where a remote workspace's folder lies, `None` for a local one.
    fn remote(&self, workspace: Workspace) -> Option<Remote>;
    /// The id the server of a remote workspace shows it to the iPhone by, which lets the iPhone leave this Mac's
    /// entry out where it reads that server itself.
    fn served(&self, workspace: Workspace) -> Option<String> {
        let _ = workspace;
        None
    }
    /// The id of a local workspace on the list of this Mac's server (docs/phase-25.md, E389).
    fn listed(&self, workspace: Workspace) -> Option<String> {
        let _ = workspace;
        None
    }
    /// The id of terminal `tab` in the app's server, while its program runs there.
    fn server_terminal(&self, workspace: Workspace, tab: TabId) -> Option<u64> {
        let _ = (workspace, tab);
        None
    }
    /// The server's id of the agent or terminal tab `tab`, where the server keeps it (docs/phase-30.md, E436).
    fn server_tab(&self, workspace: Workspace, tab: TabId) -> Option<String> {
        let _ = (workspace, tab);
        None
    }
}

/// The terminal tabs of a workspace.
pub trait TerminalsHost {
    fn terminals(&self, workspace: Workspace) -> Vec<Terminal>;
    /// The view of terminal `tab`, its shell started if the workspace trusts it and it never showed.
    fn terminal_view(&self, workspace: Workspace, tab: TabId) -> Option<Retained<TerminalView>>;
    /// The program terminal `tab` runs in place of a waiting shell.
    fn running(&self, workspace: Workspace, tab: TabId) -> Option<String>;
    /// Opens a terminal in `cwd` of the workspace that runs `command` if there is one.
    fn open_terminal(&self, workspace: Workspace, cwd: &Path, command: Option<String>) -> Option<TabId>;
}

/// What the app's panels and editors last knew of a workspace.
pub trait SummariesHost {
    /// The branch and changes the Git panel read last.
    fn git(&self, workspace: Workspace) -> Option<GitSummary>;
    /// The state of the workspace's CI.
    fn ci(&self, workspace: Workspace) -> Option<CiSummary> {
        let _ = workspace;
        None
    }
    /// The files below `root` with changes an editor has not saved.
    fn unsaved_below(&self, root: &Path) -> Vec<PathBuf>;
}

/// What may start where the user trusts a folder or does not.
pub trait TrustPolicyHost {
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
}

/// The accounts of the agents (E238).
pub trait AccountsHost {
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
}

/// What only one app has, such as orders.
pub trait ExtrasHost {
    /// Whether this app takes orders of the Software Factory.
    fn orders(&self) -> bool {
        false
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
    /// Answers a fetch only this app knows.
    fn fetch(&self, prefix: &str, want: &Want, answer: Answer) {
        let _ = (prefix, want);
        answer.refuse(unsupported());
    }
}

/// What the companion needs of the app.
pub trait Host:
    StateHost + SidebarHost + PlacesHost + TerminalsHost + SummariesHost + TrustPolicyHost + AccountsHost + ExtrasHost
{
}

impl<
    T: StateHost + SidebarHost + PlacesHost + TerminalsHost + SummariesHost + TrustPolicyHost + AccountsHost + ExtrasHost,
> Host for T
{
}

/// Why a command this app does not know was refused.
fn unsupported() -> &'static str {
    t("Das kann diese App auf dem Mac nicht.")
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the companion belongs to; once, before [`crate::launched`].
    pub fn install(Host);
    fn host() expects "the app installs its host before the companion starts";
}

pub(crate) fn state_host() -> &'static dyn StateHost {
    host()
}

pub(crate) fn sidebar_host() -> &'static dyn SidebarHost {
    host()
}

pub(crate) fn places_host() -> &'static dyn PlacesHost {
    host()
}

pub(crate) fn terminals_host() -> &'static dyn TerminalsHost {
    host()
}

pub(crate) fn summaries_host() -> &'static dyn SummariesHost {
    host()
}

pub(crate) fn trust_policy_host() -> &'static dyn TrustPolicyHost {
    host()
}

pub(crate) fn accounts_host() -> &'static dyn AccountsHost {
    host()
}

pub(crate) fn extras_host() -> &'static dyn ExtrasHost {
    host()
}

/// The app the companion belongs to, `None` before it installed itself.
pub(crate) fn installed() -> Option<&'static dyn StateHost> {
    let host: &'static dyn StateHost = *HOST.get()?;
    Some(host)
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
        let app = host();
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
        assert_eq!(installed().map(StateHost::container), Some(app.container()));
    }
}
