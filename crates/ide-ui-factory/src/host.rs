//! The app as the Leitstand's views reach it: the orders of a folder as models, the user's commands, the diff of an
//! order, the user's defaults and the project's workflow file, and notifications (E99).

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_core::explain::Explained;
use ide_factory::options::NewOrder;
use ide_factory::panel::{Board, Fleet, Panel};
use ide_factory::workflow::rules::Loosening;
use ide_factory::workflow::{UserDefaults, WorkflowError};
use ide_factory::{InputKind, OrderId, Refusal, RequestId, RestoreProblem};
use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::{Retained, Weak};

use crate::model::detail::Detail;
use crate::model::draft::{Draft, DraftContext};
use crate::model::notices::Notices;
use crate::model::settings::ProjectFile;

/// The Leitstand's panels, tabs and menu target of every window, and what it last told the user per folder.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<crate::panel::FactoryPanel>>,
    pub(crate) boards: Registry<Weak<crate::board::BoardTab>>,
    pub(crate) orders: Registry<Weak<crate::order::OrderTab>>,
    pub(crate) drafts: Registry<Weak<crate::draft::DraftTab>>,
    pub(crate) projects: Registry<Weak<crate::project::ProjectSheet>>,
    pub(crate) commands: OnceCell<Retained<crate::commands::OrderCommands>>,
    pub(crate) notices: RefCell<HashMap<PathBuf, Notices>>,
    /// The drafts, by folder, whose tabs came back with a window's layout before the folder's drafts were read (E64,
    /// E219).
    pub(crate) waiting_drafts: RefCell<Vec<(PathBuf, String)>>,
    /// How many of the user's commands to the factory of each folder have no outcome yet, which the views show.
    pub(crate) under_way: RefCell<HashMap<PathBuf, usize>>,
}

/// A notification about an order (E175), which the app posts as its other notifications (I9), never as a Dock
/// count (E72).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub order: OrderId,
    pub title: String,
    /// What happened, in the user's language.
    pub body: String,
}

/// What the user does with an order's specification at its approval gate G1 (E178), in the view the app's host builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecAction {
    Approve,
    /// Send it back to the planner with these comments, each under the passage it quotes.
    Comment(String),
    /// Throw it away, which aborts the order after asking.
    Discard,
}

/// What the factory of a folder shows: its orders, their diffs and figures, and what the user should know about the folder.
pub trait OrdersHost {
    /// The orders of `root` as the panel lists them; empty while the folder has none.
    fn panel(&self, root: &Path) -> Panel;
    /// Every order of `root` as the Leitstand tab's strip and table show them, before the tab's filter and sort;
    /// `None` while the folder has no factory yet.
    fn board(&self, root: &Path) -> Option<Board>;
    /// The fleet line above the table; `None` while the folder has no factory yet.
    fn fleet(&self, root: &Path) -> Option<Fleet>;
    /// The figures of the folder's order logs (E180), as the app last computed them; `None` before the first time.
    fn metrics(&self, root: &Path) -> Option<ide_factory::metrics::Metrics>;
    /// The order `order` of `root` as its tab shows it, built with [`Detail::new`] from the factory's order and the
    /// sections of its diff; `None` for an order the folder does not know.
    fn order(&self, root: &Path, order: &OrderId) -> Option<Detail>;
    /// The diff of `order` of `root` by file with the id of each hunk, as last read for the diff it holds now; empty
    /// while it is being read (E224).
    fn review_files(&self, root: &Path, order: &OrderId) -> Vec<(ide_git::FileDiff, Vec<ide_factory::HunkId>)>;
    /// Whether the factory of `root` has read its logs and drafts.
    fn loaded(&self, root: &Path) -> bool;
    /// What the user should know about the folder beyond its orders: errors of the workflow file, loosenings that
    /// wait for confirmation (E190) and logs that could not be read at the start (E167).
    fn notices(&self, root: &Path) -> FolderNotices;
}

/// What hears the outcome of a call to the factory, on the main thread, later where a server runs the factory (E430).
pub type Then<T> = Box<dyn FnOnce(T)>;

/// The user's commands to the factory of a folder.
pub trait CommandsHost {
    /// Starts the order `order` in `root`, with an id and base commit the app chooses; `then` hears its id, or why
    /// the factory refused it.
    fn new_order(&self, root: &Path, order: NewOrder, then: Then<Result<OrderId, Vec<Refusal>>>);
    /// Hands the user's command `command`, one of `InputKind`'s user commands, to the factory of `root`; `then` hears
    /// what it refused, nothing when it took the command.
    fn send(&self, root: &Path, command: InputKind, then: Then<Vec<Refusal>>);
    /// Allows or refuses the permission request `request` of the order's session that waits for the user, since
    /// without automatic approvals (O1) requests beyond an order's bounds reach the user (C72); `then` hears what the
    /// factory refused.
    fn decide(&self, root: &Path, order: &OrderId, request: &RequestId, allow: bool, then: Then<Vec<Refusal>>);
    /// Confirms `loosening` for `root` on this Mac (E190).
    fn confirm_loosening(&self, root: &Path, loosening: &Loosening);
    /// Reads the issue of `order` again, if it came from one, to tell whether its text changed since the order came
    /// in (E176); the order notes a change and its tab shows it.
    fn check_issue(&self, root: &Path, order: &OrderId);
}

/// The drafts of orders of a folder, kept across restarts (E219).
pub trait DraftsHost {
    /// What a draft checks against: the stage its orders could run in, the rules, whether the working copy has
    /// uncommitted changes, and what the app knows about each path (E185, E220).
    fn draft_context(&self, root: &Path) -> DraftContext;
    /// The drafts of orders of `root`, oldest first (E219).
    fn drafts(&self, root: &Path) -> Vec<Draft>;
    /// The drafts of `root` as [`DraftsHost::drafts`] reads them, `None` while they cannot be read.
    fn read_drafts(&self, root: &Path) -> Option<Vec<Draft>>;
    /// A new draft's id in `root`, for `then`.
    fn new_draft_id(&self, root: &Path, then: Then<String>);
    /// Keeps `draft` of `root` as it reads now, across restarts.
    fn save_draft(&self, root: &Path, draft: Draft);
    /// Copies `file` into the folder of the draft `draft` of `root`; `then` hears the copy's path.
    fn keep_file(&self, root: &Path, draft: &str, file: KeptFile, then: Then<Option<PathBuf>>);
    /// Throws the draft `draft` of `root` away with its copies.
    fn discard_draft(&self, root: &Path, draft: &str);
    /// Starts `draft` of `root` as an order once its files are frozen; the outcome comes through
    /// [`crate::draft_started`].
    fn start_draft(&self, root: &Path, draft: Draft);
}

/// The setup a folder needs before its first order (E227).
pub trait SetupHost {
    /// The setup `root` still needs before its first order (E227); `None` once its check commands are confirmed.
    fn setup(&self, root: &Path) -> Option<crate::model::setup::Setup>;
    /// Takes the user's choices for the setup of `root`: the command lines in order, which offered paths are copied
    /// and the sandbox level.
    fn choose_setup(&self, root: &Path, runs: &[String], copied: &[bool], sandbox: ide_factory::workflow::GateSandbox);
    /// Starts the trial run of the setup of `root`; views hear of its end through the folder's change.
    fn try_setup(&self, root: &Path);
    /// Writes the workflow file of `root` from its setup and confirms its check commands, once the trial passed.
    fn confirm_setup(&self, root: &Path);
}

/// What the Leitstand opens or posts beyond its own views: other tabs of a window, the forge's pages and
/// notifications.
pub trait OpenHost {
    /// Opens the diff of the order `order` against its base in `window`, in the diff tab of its worktree (C55);
    /// false where no view of the window reaches that worktree, as on a remote workspace's machine.
    fn open_diff(&self, window: WorkspaceId, root: &Path, order: &OrderId) -> bool;
    /// Opens the forge's page for a new merge request of `branch` in `window`'s browser tab, as the CI panel does
    /// (E77); this writes nothing to GitHub or GitLab.
    fn open_merge_request(&self, window: WorkspaceId, root: &Path, branch: &str);
    /// Opens the page `url` of a merge request an order's publishing opened or found in `window`'s browser tab (E77,
    /// E177).
    fn open_change(&self, window: WorkspaceId, url: &str);
    /// Opens the session of `order`'s current role in `window` as an AI tab that writes into it visibly (E184), or,
    /// where the AI tab does not follow the session's path yet, the order's worktree (E175).
    fn open_session(&self, window: WorkspaceId, root: &Path, order: &OrderId);
    /// Opens a terminal tab in `window` whose shell starts in `cwd`.
    fn open_terminal(&self, window: WorkspaceId, cwd: &Path);
    /// Posts `notification` about an order of `root` (E175, I9); nothing while a self-test runs (R12).
    fn notify(&self, root: &Path, notification: Notification);
}

/// The views the app builds for the Leitstand's tabs.
pub trait ViewsHost {
    /// The specification of `order` as a document with inline comments for `window`, while it waits for approval (G1,
    /// E178); `then` hears what the user does with it. `None` while there is none to show.
    fn spec_view(
        &self,
        window: WorkspaceId,
        root: &Path,
        order: &OrderId,
        then: std::rc::Rc<dyn Fn(SpecAction)>,
    ) -> Option<Retained<objc2_app_kit::NSView>>;
    /// A text field for a draft's description in `window`, with the project at `cwd`, that takes files and pictures
    /// as the AI tab's composer does: Return starts a new line, a file from outside the project stays a file, and
    /// Markdown is coloured; `owner` hears of every change.
    fn description_field(
        &self,
        mtm: objc2::MainThreadMarker,
        window: WorkspaceId,
        cwd: &Path,
        placeholder: &str,
        owner: std::rc::Weak<dyn FieldOwner>,
    ) -> std::rc::Rc<dyn DescriptionField>;
    /// Lines `lines` of `file` in `worktree`, the worktree of an order of `root`, counted from 1, as an editable
    /// excerpt for the order's review in `window` (E368), with how tall it stands; `saved` runs after each save.
    /// `None` where none can be made, as for an order on a remote workspace's machine or a file open with unsaved
    /// changes.
    fn excerpt(
        &self,
        window: WorkspaceId,
        (root, worktree): (&Path, &Path),
        file: &Path,
        lines: std::ops::Range<usize>,
        saved: Box<dyn Fn()>,
    ) -> Option<(Retained<objc2_app_kit::NSView>, f64)> {
        let _ = (window, root, worktree, file, lines, saved);
        None
    }
    /// Whether the excerpt `view` may close, told to `then` once the user was asked about its unsaved changes and a
    /// save the user chose ended.
    fn excerpt_closing(&self, view: &objc2_app_kit::NSView, then: Box<dyn FnOnce(bool)>) {
        let _ = view;
        then(true);
    }
    /// The review let go of the excerpt `view`; unsaved changes the user did not give up are kept in the file's tab.
    fn excerpt_closed(&self, view: &objc2_app_kit::NSView) {
        let _ = view;
    }
}

/// The user's defaults, the agents' models and the project's workflow file (E183).
pub trait SettingsHost {
    /// The user's defaults for all projects (E183), as stored per Mac (E113).
    fn defaults(&self) -> UserDefaults;
    /// Stores `defaults` as the user's defaults and hands them to every factory.
    fn set_defaults(&self, defaults: UserDefaults);
    /// The models and efforts `agent` offers for a role's entry and the model it takes without one, with the
    /// project at `root` where its settings count.
    fn models(&self, agent: &ide_factory::routing::Agent, root: Option<&Path>) -> ide_factory::models::Catalog;
    /// The workflow file of `root` as the project dialog edits it (E183).
    fn project_file(&self, root: &Path) -> ProjectFile;
    /// Writes `text` as the workflow file of `root` and has the factory read its rules again; the words of the
    /// failure.
    fn save_project_file(&self, root: &Path, text: &str) -> Result<(), Explained>;
}

/// What the Leitstand needs of the app's orchestrator and settings; the rest of a window it reaches through
/// `ide_ui_common::workspace_host`. Every folder is a window's project root.
pub trait Host: OrdersHost + CommandsHost + DraftsHost + SetupHost + OpenHost + ViewsHost + SettingsHost {}

impl<T> Host for T where T: OrdersHost + CommandsHost + DraftsHost + SetupHost + OpenHost + ViewsHost + SettingsHost {}

/// What a [`DescriptionField`] tells the view that holds it.
pub trait FieldOwner {
    /// The text or the attachments changed, by the user or as a picture arrived.
    fn changed(&self);
}

/// A text field that takes files and pictures, built by the app.
pub trait DescriptionField {
    /// The field with its attachments.
    fn view(&self) -> &objc2_app_kit::NSView;
    fn text(&self) -> String;
    /// Puts `text` into the field, as the user's.
    fn set_text(&self, text: &str);
    /// What goes along with the text.
    fn attachments(&self) -> Vec<ide_thread::Attachment>;
    fn set_attachments(&self, list: Vec<ide_thread::Attachment>);
    /// Whether dropped or pasted files and pictures are still being read; they are not in `attachments` yet.
    fn arriving(&self) -> bool;
    /// What VoiceOver calls the text.
    fn set_label(&self, label: &str);
    /// Lets the user pick files and pictures to bring along.
    fn attach(&self);
    /// Takes pictures, files and text from a web page from a paste or a drop as attachments; whether there were any.
    fn take_pasteboard(&self, pasteboard: &objc2_app_kit::NSPasteboard) -> bool;
}

pub use crate::model::draft::KeptFile;

/// What the Leitstand tab shows above the fleet line.
#[derive(Debug, Clone, Default)]
pub struct FolderNotices {
    /// What is wrong with the workflow file; while it has errors, no new station starts.
    pub errors: Vec<WorkflowError>,
    /// The loosenings the workflow file asks for that this Mac has not confirmed.
    pub loosenings: Vec<Loosening>,
    /// Logs that could not be read in full at the start.
    pub problems: Vec<RestoreProblem>,
    /// The server that runs the folder's orders cannot be reached, so the views show none (docs/phase-22.md, E289).
    pub unreachable: bool,
    /// Why the folder's orders cannot run at all, said in place of everything else.
    pub blocked: Option<String>,
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the Leitstand belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first Leitstand";
}
