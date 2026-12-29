//! The app as the agent tabs reach it beside the workspace: its terminals, editors and files, trust, notifications,
//! what the user picked last for each agent, and what only one app has. A method has a default only where doing without
//! is a whole and safe answer: Dango's Agents panel, its list of learned models and MCP servers, accounts, excerpts,
//! the windows of a workspace's tabs for the browser's page, dictation, and behind its feature the own agent.

use std::path::Path;
#[cfg(feature = "checkpoints")]
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use objc2::MainThreadMarker;
#[cfg(feature = "checkpoints")]
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use ide_session::ModelChoice;
use ide_session::accounts::Harness;
use ide_session::manage::McpStore;
pub use ide_ui_agent_model::AgentChoice;
use ide_ui_common::workspace_host::WorkspaceId;

/// An account of `harness` reached a limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitReached {
    pub harness: Harness,
    /// The account's id.
    pub account: String,
    /// When the limit starts over, where the agent said so.
    pub resets: Option<SystemTime>,
}

/// The agent tabs' state, which the app keeps.
pub trait StateHost {
    fn state(&self) -> Rc<crate::State>;
    /// Whether the app is quitting, when a closing tab keeps its unsent prompts for the next start.
    fn is_quitting(&self) -> bool;
    /// Runs `job`, an update that may wait while the user gives input, in place of one of `key` that has not run yet,
    /// so input goes first under load; at once where the app has no such queue.
    fn defer(&self, key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
        let _ = key;
        job();
    }
}

/// Whether an agent may start in a folder, and the user's trust in it.
pub trait TrustPolicyHost {
    /// The user trusts `workspace`, whose agent tab works in `folder`.
    fn trust(&self, workspace: WorkspaceId, folder: &Path);
    /// Whether an agent starts in a workspace the user does not trust, without the project's configuration; otherwise
    /// the tab offers the trust and starts nothing.
    fn starts_untrusted(&self) -> bool;
    /// Whether the app refuses to trust `folder` at all, as one too broad to be a project.
    fn refuses_trust(&self, folder: &Path) -> bool;
    /// Whether the user let the remote workspace whose copy holds `folder` run programs on its server, which stands
    /// in for the trust there, as no copy is ever trusted on this Mac; `None` for a folder of this Mac.
    fn runs_there(&self, folder: &Path) -> Option<bool>;
    /// Asks whether the remote workspace whose copy holds `folder` may run programs on its server.
    fn ask_run_there(&self, folder: &Path);
}

/// What the app keeps of the agents: the user's picks, their models, MCP servers and permission rules.
pub trait ChoicesHost {
    /// What the user picked last for the agent with the id `agent`.
    fn agent_choice(&self, agent: &str) -> AgentChoice;
    /// Keeps `choice` as what the user picked last for the agent with the id `agent`.
    fn remember_choice(&self, agent: &str, choice: AgentChoice);
    /// The models the agent with the id `agent` offers, as its CLI just named them, for the settings.
    fn learned_models(&self, agent: &str, models: &[ModelChoice]) {
        let _ = (agent, models);
    }
    /// The app's own tools for the agent of `thread`, which works in `cwd`; none where the app offers it none.
    fn tool_server(&self, cwd: &Path, thread: &ide_thread::ThreadId) -> Option<ide_session::ToolServer> {
        let _ = (cwd, thread);
        None
    }
    /// Whether another agent opened `thread`.
    fn is_led(&self, thread: &ide_thread::ThreadId) -> bool {
        let _ = thread;
        false
    }
    /// Where the MCP servers an ACP agent gets are switched off, and the user's own list of them.
    fn mcp_store(&self) -> Arc<dyn McpStore> {
        Arc::new(ide_session::manage::AppFile)
    }
    /// The account of `harness` a session that starts now runs with; none where the app leaves it to the agent.
    fn agent_account(&self, harness: ide_session::accounts::Harness) -> Option<ide_session::accounts::Chosen> {
        let _ = harness;
        None
    }
    /// An account reached its plan's limit; the name of the one that takes over, where the app switches.
    fn limit_reached(&self, reached: &LimitReached) -> Option<String> {
        let _ = reached;
        None
    }
    /// An account's usage report came, which the app may show outside the tabs.
    fn account_usage_changed(&self);
    /// Keeps the permission rules Claude's settings in `cwd` gained, so the settings can show them.
    fn remember_claude_rules(&self, cwd: &Path);
}

/// What the app hears of a session's work.
pub trait SessionEventsHost {
    /// A session finished a turn in `cwd`, which may be a worktree whose changes the Git state reads then.
    fn turn_ended(&self, workspace: WorkspaceId, cwd: &Path);
    /// A tool of a session in `cwd` that may change files ended, such as an edit or a command.
    fn tool_ended(&self, workspace: WorkspaceId, cwd: &Path);
    /// Tells the user who looks elsewhere that the tab `key` of `workspace` finished or waits, as a notification.
    fn post_notice(&self, workspace: WorkspaceId, key: &str, title: &str, body: &str);
    /// The new thread `to` of `workspace` takes over from the thread `from`, with whatever content stands in it. It gets
    /// nothing of that before `then` heard on the main thread that the app keeps what is private there; after a failure
    /// it is asked again.
    fn handed_over(
        &self,
        workspace: WorkspaceId,
        from: &ide_thread::ThreadId,
        to: &ide_thread::ThreadId,
        then: PassedOn,
    ) {
        let _ = (workspace, from, to);
        then(Ok(()));
    }
    /// The open editor of `path` takes what changed on disk.
    fn reread_file(&self, path: &Path);
    /// The thread of `tab` changed, or the tab closed, which the app may show elsewhere, such as on the iPhone.
    fn thread_changed(&self, tab: &crate::AgentTab);
}

/// The app's other views an agent tab opens or fills: a terminal, the Git and Agents panels, the settings.
pub trait ViewsHost {
    fn open_terminal(&self, workspace: WorkspaceId, cwd: &Path);
    /// Shows the changes of `workspace` in its Git panel, for `/diff`.
    fn show_changes(&self, workspace: WorkspaceId);
    /// Shows `page` as the Agents panel of `workspace`, with `accessory` beside the panel's title.
    fn show_agents_panel(&self, workspace: WorkspaceId, page: &NSView, accessory: &NSView) {
        let _ = (workspace, page, accessory);
    }
    fn show_agents_settings(&self, mtm: MainThreadMarker);
    /// Makes the missing file `path` empty, with the folders it lies in, on the server of the remote workspace whose
    /// copy holds `folder`, and tells `done` on the main thread.
    fn make_there(&self, folder: &Path, path: &Path, done: Made) {
        let _ = (folder, path);
        done(Err(std::io::ErrorKind::Unsupported.into()));
    }
}

/// Hears whether what is private in a thread counts for the one that takes it over too.
pub type PassedOn = Box<dyn FnOnce(Result<(), ide_core::explain::Explained>)>;

/// Hears whether a file was made.
pub type Made = Box<dyn FnOnce(std::io::Result<()>)>;

#[cfg(feature = "own-agent")]
pub use ide_ui_agent_own::OwnAgentHost;

/// What the own agent needs of an app built without it: nothing.
#[cfg(not(feature = "own-agent"))]
pub trait OwnAgentHost {}

#[cfg(not(feature = "own-agent"))]
impl<T: ?Sized> OwnAgentHost for T {}

/// What the checkpoints need of the app: its git and the editors' unsaved texts.
#[cfg(feature = "checkpoints")]
pub trait CheckpointsHost {
    /// The app's one git, once the login shell's environment is known; waits for it, so worker threads only.
    fn git(&self) -> Option<ide_git::Git>;
    /// The server git runs on for `folder` when it is in a remote workspace's copy, so that its checkpoints are taken
    /// there (phase 16 stage 7a); `None` for a folder of this Mac. Main thread only.
    fn git_server(&self, folder: &Path) -> Option<Arc<dyn ide_git::Server>>;
    /// The texts of the editors with unsaved changes to files below `root`, for a checkpoint.
    fn unsaved_buffers(&self, root: &Path) -> Vec<(PathBuf, Vec<u8>)>;
    /// Gives the editors of `workspace` back the unsaved texts a restored checkpoint held, opening the files not open.
    fn take_back_buffers(&self, workspace: WorkspaceId, buffers: Vec<(PathBuf, Vec<u8>)>);
    /// Lines `lines` of `path`, counted from 1, as an editable excerpt of the file for the review of a turn, with how
    /// tall it stands; `None` where the app makes none, as for a file open with unsaved changes.
    fn excerpt(
        &self,
        workspace: WorkspaceId,
        path: &Path,
        lines: std::ops::Range<usize>,
    ) -> Option<(Retained<NSView>, f64)> {
        let _ = (workspace, path, lines);
        None
    }
    /// Whether the excerpt `view` may close, told to `then` once the user was asked about its unsaved changes and a
    /// save the user chose ended.
    fn excerpt_closing(&self, view: &NSView, then: Box<dyn FnOnce(bool)>);
    /// The review let go of the excerpt `view`; unsaved changes the user did not give up are kept in the file's tab.
    fn excerpt_closed(&self, view: &NSView);
}

/// What the checkpoints need of an app built without them: nothing.
#[cfg(not(feature = "checkpoints"))]
pub trait CheckpointsHost {}

#[cfg(not(feature = "checkpoints"))]
impl<T: ?Sized> CheckpointsHost for T {}

/// What the agent tabs need of the app beside the workspace, which they reach through `ide_ui_common::workspace_host`.
pub trait Host:
    StateHost
    + ide_ui_agent_composer::host::Host
    + TrustPolicyHost
    + ChoicesHost
    + SessionEventsHost
    + ViewsHost
    + OwnAgentHost
    + CheckpointsHost
{
}

impl<T> Host for T where
    T: StateHost
        + ide_ui_agent_composer::host::Host
        + TrustPolicyHost
        + ChoicesHost
        + SessionEventsHost
        + ViewsHost
        + OwnAgentHost
        + CheckpointsHost
{
}

ide_ui_common::host_slot! {
    pub(crate) fn install_app(Host);
    /// The app the agent tabs belong to.
    pub fn host() expects "the app installs its host before the first agent tab";
}

pub fn state() -> Rc<crate::State> {
    host().state()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Mutex, OnceLock};

    use super::*;
    use ide_ui_agent_composer::{ContextHost, DictationHost, Hit};

    /// An app with only what every app has, which keeps what it is told.
    #[derive(Default)]
    pub(crate) struct Bare {
        told: Mutex<Vec<String>>,
    }

    impl Bare {
        fn tell(&self, what: String) {
            self.told.lock().expect("what the app was told").push(what);
        }
    }

    impl StateHost for Bare {
        fn state(&self) -> Rc<crate::State> {
            Rc::new(crate::State::default())
        }
        fn is_quitting(&self) -> bool {
            false
        }
    }

    impl ContextHost for Bare {
        fn recent_output(&self, workspace: WorkspaceId) -> Option<(String, String)> {
            let _ = workspace;
            None
        }
        fn query_files(&self, _: WorkspaceId, query: &str, _: usize, answer: Box<dyn FnOnce(Vec<Hit>) + Send>) {
            answer(vec![Hit {
                path: query.to_string(),
            }]);
        }
    }

    impl TrustPolicyHost for Bare {
        fn trust(&self, _: WorkspaceId, folder: &Path) {
            self.tell(format!("trust {}", folder.display()));
        }
        fn starts_untrusted(&self) -> bool {
            false
        }
        fn refuses_trust(&self, _: &Path) -> bool {
            false
        }
        fn runs_there(&self, _: &Path) -> Option<bool> {
            None
        }
        fn ask_run_there(&self, folder: &Path) {
            self.tell(format!("ask there {}", folder.display()));
        }
    }

    impl ChoicesHost for Bare {
        fn agent_choice(&self, agent: &str) -> AgentChoice {
            AgentChoice {
                model: Some(agent.to_string()),
                ..AgentChoice::default()
            }
        }
        fn remember_choice(&self, agent: &str, choice: AgentChoice) {
            self.tell(format!("choice {agent} {:?}", choice.model));
        }
        fn remember_claude_rules(&self, cwd: &Path) {
            self.tell(format!("rules {}", cwd.display()));
        }
        fn account_usage_changed(&self) {
            self.tell("usage".to_string());
        }
    }

    impl SessionEventsHost for Bare {
        fn turn_ended(&self, _: WorkspaceId, cwd: &Path) {
            self.tell(format!("turn {}", cwd.display()));
        }
        fn post_notice(&self, _: WorkspaceId, key: &str, title: &str, body: &str) {
            self.tell(format!("notice {key} {title} {body}"));
        }
        fn tool_ended(&self, _: WorkspaceId, cwd: &Path) {
            self.tell(format!("tool {}", cwd.display()));
        }
        fn reread_file(&self, path: &Path) {
            self.tell(format!("reread {}", path.display()));
        }
        fn thread_changed(&self, tab: &crate::AgentTab) {
            self.tell(format!("thread {}", tab.thread_id()));
        }
    }

    impl ViewsHost for Bare {
        fn open_terminal(&self, _: WorkspaceId, cwd: &Path) {
            self.tell(format!("terminal {}", cwd.display()));
        }
        fn show_changes(&self, _: WorkspaceId) {
            self.tell("changes".to_string());
        }
        fn show_agents_settings(&self, _: MainThreadMarker) {
            self.tell("agents settings".to_string());
        }
    }

    impl DictationHost for Bare {}

    #[cfg(feature = "own-agent")]
    impl OwnAgentHost for Bare {
        fn agent_diagnostics(&self, _: &Path) -> Arc<dyn ide_agent::Diagnostics> {
            panic!("no own agent in these tests")
        }
        fn show_agent_settings(&self, _: MainThreadMarker) {}
        fn unsaved_documents(&self) -> Vec<std::path::PathBuf> {
            Vec::new()
        }
    }

    #[cfg(feature = "checkpoints")]
    impl CheckpointsHost for Bare {
        fn git(&self) -> Option<ide_git::Git> {
            None
        }
        fn unsaved_buffers(&self, _: &Path) -> Vec<(PathBuf, Vec<u8>)> {
            Vec::new()
        }
        fn git_server(&self, _: &Path) -> Option<Arc<dyn ide_git::Server>> {
            None
        }
        fn take_back_buffers(&self, _: WorkspaceId, _: Vec<(PathBuf, Vec<u8>)>) {}
        fn excerpt_closing(&self, _: &NSView, _: Box<dyn FnOnce(bool)>) {
            self.tell("excerpt closing".to_string());
        }
        fn excerpt_closed(&self, _: &NSView) {
            self.tell("excerpt closed".to_string());
        }
    }

    /// The app of the tests, installed once for the whole process.
    pub(crate) fn installed() -> &'static (dyn Host + Sync) {
        static BARE: OnceLock<Bare> = OnceLock::new();
        crate::install(BARE.get_or_init(Bare::default));
        host()
    }

    #[test]
    fn an_app_without_the_extras_of_one_app_does_without_them() {
        let app = Bare::default();
        let workspace = WorkspaceId::new(1);
        assert_eq!(app.editor_selection(workspace), None);
        assert!(app.tab_windows(workspace).is_empty());
        app.learned_models("codex", &[]);
        let _ = app.mcp_store();
        assert!(app.agent_account(ide_session::accounts::Harness::Claude).is_none());
        let ran = Rc::new(std::cell::Cell::new(false));
        let job = Rc::clone(&ran);
        app.defer(ide_ui_common::defer::Key::Session(1), Box::new(move || job.set(true)));
        assert!(ran.get(), "without a queue a job runs at once");
        assert!(
            app.told.lock().expect("what the app was told").is_empty(),
            "the defaults tell the app nothing"
        );
    }

    #[test]
    fn the_installed_app_is_the_one_the_tabs_reach() {
        let app = installed();
        assert!(std::ptr::eq(app, installed()), "installing again keeps the first app");
        assert_eq!(app.agent_choice("claude").model.as_deref(), Some("claude"));
        assert_eq!(app.recent_output(WorkspaceId::new(1)), None);
        let (tx, rx) = std::sync::mpsc::channel();
        app.query_files(
            WorkspaceId::new(1),
            "src/lib.rs",
            5,
            Box::new(move |hits| drop(tx.send(hits))),
        );
        assert_eq!(
            rx.recv().expect("the hits"),
            [Hit {
                path: "src/lib.rs".into()
            }]
        );
        assert!(state().tabs().is_empty(), "the state of a new app has no tabs");
    }
}
