//! The app as the Leitstand's views reach it: the factory of a folder, the tabs and pages an order opens, the views
//! only the app can build and the project's workflow file (E99).

use std::path::Path;

pub use ide_factory_client::{Backend, FolderNotices, Then};
pub use ide_factory_client::{template_file, workflow_file};

use ide_core::explain::Explained;
use ide_factory::OrderId;
use ide_factory::ids::BranchName;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;

use crate::model::settings::ProjectFile;
use crate::services::Offer;

/// What the user does with an order's specification at its approval gate G1, in the view the app's host builds.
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
    /// The factory of `root`, in the app or in the server that runs its orders; its answers are what the views show,
    /// and its commands are how they change it.
    fn factory(&self, root: &Path) -> Box<dyn Backend>;
}

/// What the Leitstand opens beyond its own views: other tabs of a window and the forge's pages.
pub trait OpenHost {
    /// Opens the diff of the order `order` against its base in `window`, in the diff tab of its worktree; `then` hears
    /// whether it shows, false where no view of the window reaches that worktree, as on a remote workspace's machine,
    /// or where the order has none.
    fn open_diff(&self, window: WorkspaceId, root: &Path, order: &OrderId, then: Then<bool>);
    /// Opens the forge's page for a new merge request of `branch` in `window`'s browser tab, as the CI panel does; this
    /// writes nothing to GitHub or GitLab.
    fn open_merge_request(&self, window: WorkspaceId, root: &Path, branch: &BranchName);
    /// Opens the page `url` of a merge request an order's publishing opened or found in `window`'s browser tab.
    fn open_change(&self, window: WorkspaceId, url: &str);
    /// Opens the session of `order`'s current role in `window` as an AI tab that writes into it visibly, or, where the
    /// AI tab does not follow the session's path yet, the order's worktree.
    fn open_session(&self, window: WorkspaceId, root: &Path, order: &OrderId);
    fn open_terminal(&self, window: WorkspaceId, cwd: &Path);
}

/// The views the app builds for the Leitstand's tabs.
pub trait ViewsHost {
    /// The specification of `order` as a document with inline comments for `window`, while it waits for approval;
    /// `then` hears what the user does with it. `None` while there is none to show.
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
    /// Lines `lines` of `file`, counted from 1, as an editable excerpt for the order's review in `window`, with how
    /// tall it stands; `folders` are the project's root and the order's worktree in it, and `saved` runs after each
    /// save. `None` where none can be made, as for an order on a remote workspace's machine or a file open with unsaved
    /// changes.
    fn excerpt(
        &self,
        window: WorkspaceId,
        folders: (&Path, &Path),
        file: &Path,
        lines: std::ops::Range<usize>,
        saved: Box<dyn Fn()>,
    ) -> Option<(Retained<objc2_app_kit::NSView>, f64)>;
    /// Whether the excerpt `view` may close, told to `then` once the user was asked about its unsaved changes and a
    /// save the user chose ended.
    fn excerpt_closing(&self, view: &objc2_app_kit::NSView, then: Box<dyn FnOnce(bool)>);
    /// The review let go of the excerpt `view`; unsaved changes the user did not give up are kept in the file's tab.
    fn excerpt_closed(&self, view: &objc2_app_kit::NSView);
}

/// The project's workflow file and its prompt templates.
pub trait SettingsHost {
    /// The workflow file of `root` as the project dialog edits it, and as it was read for saving it.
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

/// The services connected on the server of a window's workspace, which a single agent's order can read.
pub trait ServicesHost {
    /// Reads what an order can choose from off the main thread; `then` hears why nothing where that is so.
    fn offer(&self, window: WorkspaceId, root: &Path, then: Then<Result<Offer, Explained>>);
    /// Shows the settings of the services and models of that server.
    fn show_services(&self, window: WorkspaceId);
}

/// What the Leitstand needs of the app's orchestrator and settings; the rest of a window it reaches through
/// `ide_ui_common::workspace_host`. Every folder is a window's project root.
pub trait Host: FactoryHost + OpenHost + ViewsHost + SettingsHost + ServicesHost {}

impl<T: FactoryHost + OpenHost + ViewsHost + SettingsHost + ServicesHost> Host for T {}

/// What a [`DescriptionField`] tells the view that holds it.
pub trait FieldOwner {
    /// The text or the attachments changed, by the user or as a picture arrived.
    fn changed(&self);
}

/// A text field that takes files and pictures, built by the app.
pub trait DescriptionField {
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
