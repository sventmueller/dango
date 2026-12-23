//! The app as the Leitstand's views reach it: the factory of a folder, the diff of an order, the user's
//! defaults and the project's workflow file, and notifications (E99).

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use ide_factory_client::{Backend, FolderNotices, Then};
pub use ide_factory_client::{template_file, workflow_file};

use ide_factory::OrderId;
use ide_factory::workflow::UserDefaults;
use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::{Retained, Weak};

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

/// Where the factories of the folders are.
pub trait FactoryHost {
    /// The factory of `root`, in the app or in the server that runs its orders (E520); its answers are what the views
    /// show, and its commands are how they change it.
    fn factory(&self, root: &Path) -> Box<dyn Backend>;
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
    /// The workflow file of `root` as the project dialog edits it (E183), and as it was read for saving it.
    fn project_file(&self, root: &Path) -> (ProjectFile, workflow_file::Opened);
    /// Writes `text` as the workflow file of `root`, which read as `opened`, off the main thread and has the factory
    /// read its rules again; `then` hears how it went.
    fn save_project_file(
        &self,
        root: &Path,
        file: (workflow_file::Opened, String),
        on_change: workflow_file::OnChange,
        then: Then<Result<(), workflow_file::Unsaved>>,
    );
    /// Makes the file of the prompt template `kind` of `root` from the built-in one where the project has none, off
    /// the main thread; `then` hears once it can be opened, or why not.
    fn provide_template(&self, root: &Path, kind: ide_factory::event::PromptKind, then: Then<std::io::Result<()>>);
}

/// What the Leitstand needs of the app's orchestrator and settings; the rest of a window it reaches through
/// `ide_ui_common::workspace_host`. Every folder is a window's project root.
pub trait Host: FactoryHost + OpenHost + ViewsHost + SettingsHost {}

impl<T: FactoryHost + OpenHost + ViewsHost + SettingsHost> Host for T {}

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

ide_ui_common::host_slot! {
    /// Makes `host` the app the Leitstand belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first Leitstand";
}
