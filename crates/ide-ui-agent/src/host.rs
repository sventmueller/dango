//! The app as the agent tabs reach it beside the workspace: its terminals, editors and files, trust, notifications,
//! what the user picked last for each agent, and what only one app has, each with a default that does without it:
//! Dango's Agents panel, settings panes and MCP list, the windows of a workspace's tabs for the browser's page, the Git
//! panel for `/diff`, dictation, and behind its features the own agent and the checkpoints.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSTextView, NSView, NSWindow};
use serde::{Deserialize, Serialize};

use ide_session::ModelChoice;
use ide_session::manage::McpStore;
use ide_ui_common::workspace_host::WorkspaceId;

/// A file of a workspace that matches what the user typed after `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The path relative to the workspace's base path, with `/` between folders.
    pub path: String,
}

/// The model, reasoning effort and permission mode the user picked for an agent, each as the agent names it; unset
/// leaves the agent's own default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// How much the model thinks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// What runs without asking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Whether sessions connect to Remote Control; `None` follows the agent's own setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<bool>,
}

/// A microphone the app puts into a composer: its view beside the text, the button in it, which stands over the send
/// button, and the line of the status bar that says what dictation does.
pub struct Dictation {
    /// The view beside the composer's text.
    pub view: Retained<NSView>,
    /// The microphone button within `view`.
    pub button: Retained<NSView>,
    pub line: Retained<NSTextField>,
    /// What the app keeps of it, which `DictationHost::dictate_into` gets back.
    pub kept: Box<dyn std::any::Any>,
}

/// The agent tabs' state, which the app keeps.
pub trait StateHost {
    fn state(&self) -> Rc<crate::State>;
    /// Whether the app is quitting, when a closing tab keeps its unsent prompts for the next start.
    fn is_quitting(&self) -> bool;
    /// Runs `job`, an update that may wait while the user gives input, in place of one of `key` that has not run yet,
    /// so input goes first under load (E331); at once where the app has no such queue.
    fn defer(&self, key: ide_core::defer::Key, job: Box<dyn FnOnce()>) {
        let _ = key;
        job();
    }
}

/// What a prompt takes from the workspace: its terminal, editor selection, files and the pages of its windows.
pub trait ContextHost {
    /// The label and recent text of the terminal in view in `workspace`, else of the one opened last.
    fn recent_output(&self, workspace: WorkspaceId) -> Option<(String, String)>;
    /// The selection of the editor in view in `workspace`, else of any of its editors that has one: its file, first
    /// and last line from 1, and text; a terminal has none.
    fn editor_selection(&self, workspace: WorkspaceId) -> Option<(PathBuf, (u32, u32), String)> {
        let _ = workspace;
        None
    }
    /// Looks for the files below the base path of `workspace` that match `query`, at most `limit`, off the main
    /// thread.
    fn query_files(&self, workspace: WorkspaceId, query: &str, limit: usize, answer: Box<dyn FnOnce(Vec<Hit>) + Send>);
    /// The windows of the tabs of `workspace`, in which `@browser` looks for a page.
    fn tab_windows(&self, workspace: WorkspaceId) -> Vec<Retained<NSWindow>> {
        let _ = workspace;
        Vec::new()
    }
}

/// Whether an agent may start in a folder, and the user's trust in it.
pub trait TrustPolicyHost {
    /// The user trusts `workspace`, whose agent tab works in `folder`.
    fn trust(&self, workspace: WorkspaceId, folder: &Path);
    /// Whether an agent starts in a workspace the user does not trust, without the project's configuration (phase
    /// 15 G4); otherwise the tab offers the trust and starts nothing.
    fn starts_untrusted(&self) -> bool {
        true
    }
    /// Whether the app refuses to trust `folder` at all, as one too broad to be a project.
    fn refuses_trust(&self, folder: &Path) -> bool {
        let _ = folder;
        false
    }
    /// Whether the user let the remote workspace whose copy holds `folder` run programs on its server, which stands
    /// in for the trust there, as no copy is ever trusted on this Mac (E209); `None` for a folder of this Mac.
    fn runs_there(&self, folder: &Path) -> Option<bool> {
        let _ = folder;
        None
    }
    /// Asks whether the remote workspace whose copy holds `folder` may run programs on its server (E209).
    fn ask_run_there(&self, folder: &Path) {
        let _ = folder;
    }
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
    /// Where the MCP servers an ACP agent gets are switched off, and the user's own list of them.
    fn mcp_store(&self) -> Arc<dyn McpStore> {
        Arc::new(ide_session::manage::AppFile)
    }
    /// The account of `harness` a session that starts now runs with (E238); none where the app leaves it to the agent.
    fn agent_account(&self, harness: ide_session::accounts::Harness) -> Option<ide_session::accounts::Chosen> {
        let _ = harness;
        None
    }
    /// An account's usage report came, which the app may show outside the tabs.
    fn account_usage_changed(&self) {}
    /// Keeps the permission rules Claude's settings in `cwd` gained, so the settings can show them.
    fn remember_claude_rules(&self, cwd: &Path);
}

/// What the app hears of a session's work.
pub trait SessionEventsHost {
    /// A session finished a turn in `cwd`, which may be a worktree whose changes the Git state reads then.
    fn turn_ended(&self, workspace: WorkspaceId, cwd: &Path);
    /// A tool of a session in `cwd` that may change files ended, such as an edit or a command.
    fn tool_ended(&self, workspace: WorkspaceId, cwd: &Path) {
        let _ = (workspace, cwd);
    }
    /// Tells the user who looks elsewhere that the tab `key` of `workspace` finished or waits, as a notification.
    fn post_notice(&self, workspace: WorkspaceId, key: &str, title: &str, body: &str);
    /// The open editor of `path` takes what changed on disk.
    fn reread_file(&self, path: &Path) {
        let _ = path;
    }
    /// The thread of `tab` changed, or the tab closed, which the app may show elsewhere, such as on the iPhone.
    fn thread_changed(&self, tab: &crate::AgentTab) {
        let _ = tab;
    }
}

/// The app's other views an agent tab opens or fills: a terminal, the Git and Agents panels, the settings.
pub trait ViewsHost {
    /// Opens a terminal tab of `workspace` in `cwd`.
    fn open_terminal(&self, workspace: WorkspaceId, cwd: &Path);
    /// Shows the changes of `workspace` in its Git panel, for `/diff`.
    fn show_changes(&self, workspace: WorkspaceId) {
        let _ = workspace;
    }
    /// Shows `page` as the Agents panel of `workspace`, with `accessory` beside the panel's title.
    fn show_agents_panel(&self, workspace: WorkspaceId, page: &NSView, accessory: &NSView) {
        let _ = (workspace, page, accessory);
    }
    /// Shows the settings' pane of the ACP agents.
    fn show_agents_settings(&self, mtm: MainThreadMarker) {
        let _ = mtm;
    }
}

/// A composer as a dictation into it sees it.
pub trait DictatedField {
    /// Shows a text in the composer's workspace, for a dictation whose composer closed; whether there was one.
    fn notice(&self, text: &str) -> bool;
    /// Whether the composer is still open though no window shows it, as that of a tab behind another one.
    fn is_open(&self) -> bool {
        false
    }
    /// A dictation into the composer began or ended.
    fn changed(&self) {}
    /// Sends what the composer holds, as the text of a dictation ended by `send_dictation` is in it.
    fn send(&self) {}
}

/// Dictation into a composer, which not every app has.
pub trait DictationHost {
    /// A microphone for a composer; none where the app has no dictation.
    fn dictation(&self, mtm: MainThreadMarker) -> Option<Dictation> {
        let _ = mtm;
        None
    }
    /// Has `dictation` go into the text view `text` of the composer `field`.
    fn dictate_into(&self, dictation: &Dictation, text: &NSTextView, field: Rc<dyn DictatedField>) {
        let _ = (dictation, text, field);
    }
    /// Whether a dictation into `text` records or waits for its text.
    fn is_dictating(&self, text: &NSTextView) -> bool {
        let _ = text;
        false
    }
    /// Ends a dictation into `text` and has its field send once the text is in; whether one ran.
    fn send_dictation(&self, text: &NSTextView) -> bool {
        let _ = text;
        false
    }
    /// Ends a dictation into `text` as Esc does; whether one ran.
    fn cancel_dictation(&self, text: &NSTextView) -> bool {
        let _ = text;
        false
    }
}

/// What the own agent (E6) needs of the app.
#[cfg(feature = "own-agent")]
pub trait OwnAgentHost {
    /// The diagnostics the language servers published below `root`, for the own agent.
    fn agent_diagnostics(&self, root: &Path) -> Arc<dyn ide_agent::Diagnostics>;
    /// The language servers of the project at `root`, which the own agent's language tools ask; `None` where the
    /// app runs none, and the tools then say so.
    fn agent_language(&self, root: &Path, mtm: MainThreadMarker) -> Option<Arc<dyn ide_agent::LanguageTools>> {
        let _ = (root, mtm);
        None
    }
    /// Shows the settings' pane of the own agent.
    fn show_agent_settings(&self, mtm: MainThreadMarker);
    /// The files the editors show with unsaved changes, which the own agent never writes over; main thread only.
    fn unsaved_documents(&self) -> Vec<PathBuf> {
        Vec::new()
    }
}

/// What the own agent needs of an app built without it: nothing.
#[cfg(not(feature = "own-agent"))]
pub trait OwnAgentHost {}

#[cfg(not(feature = "own-agent"))]
impl<T: ?Sized> OwnAgentHost for T {}

/// What the checkpoints (I6) need of the app: its git and the editors' unsaved texts.
#[cfg(feature = "checkpoints")]
pub trait CheckpointsHost {
    /// The app's one git, once the login shell's environment is known; waits for it, so worker threads only.
    fn git(&self) -> Option<ide_git::Git>;
    /// The server git runs on for `folder` when it is in a remote workspace's copy, so that its checkpoints are taken
    /// there (phase 16 stage 7a); `None` for a folder of this Mac. Main thread only.
    fn git_server(&self, folder: &Path) -> Option<Arc<dyn ide_git::Server>> {
        let _ = folder;
        None
    }
    /// The texts of the editors with unsaved changes to files below `root`, for a checkpoint.
    fn unsaved_buffers(&self, root: &Path) -> Vec<(PathBuf, Vec<u8>)>;
    /// Gives the editors of `workspace` back the unsaved texts a restored checkpoint held, opening the files not open.
    fn take_back_buffers(&self, workspace: WorkspaceId, buffers: Vec<(PathBuf, Vec<u8>)>);
    /// Lines `lines` of `path`, counted from 1, as an editable excerpt of the file for the review of a turn (E368),
    /// with how tall it stands; `None` where the app makes none, as for a file open with unsaved changes.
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
    fn excerpt_closing(&self, view: &NSView, then: Box<dyn FnOnce(bool)>) {
        let _ = view;
        then(true);
    }
    /// The review let go of the excerpt `view`; unsaved changes the user did not give up are kept in the file's tab.
    fn excerpt_closed(&self, view: &NSView) {
        let _ = view;
    }
}

/// What the checkpoints need of an app built without them: nothing.
#[cfg(not(feature = "checkpoints"))]
pub trait CheckpointsHost {}

#[cfg(not(feature = "checkpoints"))]
impl<T: ?Sized> CheckpointsHost for T {}

/// What the agent tabs need of the app beside the workspace, which they reach through `ide_ui_common::workspace_host`.
pub trait Host:
    StateHost
    + ContextHost
    + TrustPolicyHost
    + ChoicesHost
    + SessionEventsHost
    + ViewsHost
    + DictationHost
    + OwnAgentHost
    + CheckpointsHost
{
}

impl<T> Host for T where
    T: StateHost
        + ContextHost
        + TrustPolicyHost
        + ChoicesHost
        + SessionEventsHost
        + ViewsHost
        + DictationHost
        + OwnAgentHost
        + CheckpointsHost
{
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the agent tabs belong to; once, before the first agent tab opens.
    pub fn install(Host);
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
    }

    impl SessionEventsHost for Bare {
        fn turn_ended(&self, _: WorkspaceId, cwd: &Path) {
            self.tell(format!("turn {}", cwd.display()));
        }
        fn post_notice(&self, _: WorkspaceId, key: &str, title: &str, body: &str) {
            self.tell(format!("notice {key} {title} {body}"));
        }
    }

    impl ViewsHost for Bare {
        fn open_terminal(&self, _: WorkspaceId, cwd: &Path) {
            self.tell(format!("terminal {}", cwd.display()));
        }
    }

    impl DictationHost for Bare {}

    #[cfg(feature = "own-agent")]
    impl OwnAgentHost for Bare {
        fn agent_diagnostics(&self, _: &Path) -> Arc<dyn ide_agent::Diagnostics> {
            panic!("no own agent in these tests")
        }
        fn show_agent_settings(&self, _: MainThreadMarker) {}
    }

    #[cfg(feature = "checkpoints")]
    impl CheckpointsHost for Bare {
        fn git(&self) -> Option<ide_git::Git> {
            None
        }
        fn unsaved_buffers(&self, _: &Path) -> Vec<(PathBuf, Vec<u8>)> {
            Vec::new()
        }
        fn take_back_buffers(&self, _: WorkspaceId, _: Vec<(PathBuf, Vec<u8>)>) {}
    }

    /// The app of the tests, installed once for the whole process.
    pub(crate) fn installed() -> &'static (dyn Host + Sync) {
        static BARE: OnceLock<Bare> = OnceLock::new();
        install(BARE.get_or_init(Bare::default));
        host()
    }

    #[test]
    fn an_app_without_the_extras_of_one_app_does_without_them() {
        let app = Bare::default();
        let workspace = WorkspaceId::new(1);
        let folder = Path::new("/p");
        assert_eq!(app.editor_selection(workspace), None);
        assert!(
            app.starts_untrusted(),
            "an untrusted folder starts without its configuration"
        );
        assert!(!app.refuses_trust(folder));
        assert_eq!(
            app.runs_there(folder),
            None,
            "a folder of this Mac is no remote workspace's"
        );
        assert!(app.tab_windows(workspace).is_empty());
        app.learned_models("codex", &[]);
        app.show_changes(workspace);
        app.reread_file(folder);
        let _ = app.mcp_store();
        app.ask_run_there(folder);
        app.account_usage_changed();
        app.tool_ended(workspace, folder);
        assert!(app.agent_account(ide_session::accounts::Harness::Claude).is_none());
        let ran = Rc::new(std::cell::Cell::new(false));
        let job = Rc::clone(&ran);
        app.defer(ide_core::defer::Key::Session(1), Box::new(move || job.set(true)));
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

    #[test]
    fn a_choice_keeps_only_what_the_user_picked() {
        let picked = AgentChoice {
            model: Some("opus".into()),
            effort: None,
            mode: Some("plan".into()),
            remote: Some(false),
        };
        let text = serde_json::to_string(&picked).unwrap();
        assert_eq!(text, r#"{"model":"opus","mode":"plan","remote":false}"#);
        assert_eq!(serde_json::from_str::<AgentChoice>(&text).unwrap(), picked);
        assert_eq!(
            serde_json::from_str::<AgentChoice>("{}").unwrap(),
            AgentChoice::default()
        );
    }
}
