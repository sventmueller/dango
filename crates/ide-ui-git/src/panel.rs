//! The Git panels of the app, and one of them as AppKit sees it: the rows of its list, and the actions of its buttons
//! and menus, which go on to the panel's parts: its list, the commit message and the model that writes one, the reading
//! of git, the history, the stash and the remote.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_git::Repository;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSMenu, NSMenuDelegate, NSTextDelegate, NSTextView, NSTextViewDelegate, NSView};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSUndoManager};

use super::model::{self, Read, RowKey, Scope, Task};
#[cfg(feature = "messages")]
use super::parts::Writer;
use super::parts::{Composer, History, List, Remote, Stashes};
use super::shared::Shared;
use super::ui::Ui;
use super::watch::Watch;
use ide_ui_common::panel::{Fold, KeyedTree, Toggled, TreeOwner, tree_rows};
use ide_ui_common::registry::{Handle, Registry, WorkspacePart};
use ide_ui_common::source::OutlineRows;
use ide_ui_common::util::guarded;
use ide_ui_common::workspace_host::{Trust, Workspace};

/// The Git panels, diff tabs and branch toolbar items of every workspace.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Rc<Registry<Retained<GitPanel>>>,
    pub(crate) shared: Shared,
}

/// The way back to a Git panel from work on another thread and from answers the user gives later.
pub(crate) type PanelHandle = Handle<Retained<GitPanel>>;

pub(crate) struct PanelIvars {
    handle: PanelHandle,
    pub(crate) controller: Workspace,
    /// The workspace's base path, which may lie below the repository's root.
    root: PathBuf,
    /// The views, from the first time the panel shows until it stayed out of view for as long as the app's style says.
    pub(crate) ui: RefCell<Option<Rc<Ui>>>,
    state: RefCell<model::State>,
    list: List,
    composer: Composer,
    watch: Watch,
    history: History,
    stashes: Stashes,
    remote: Remote,
    #[cfg(feature = "messages")]
    writer: Writer,
    /// The Git panels of the app, among them this one.
    app: std::rc::Weak<State>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `GitPanel` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitPanel"]
    #[ivars = PanelIvars]
    pub(crate) struct GitPanel;

    unsafe impl NSObjectProtocol for GitPanel {}

    unsafe impl NSMenuDelegate for GitPanel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.list().fill_menu(self, menu));
        }
    }

    unsafe impl NSTextDelegate for GitPanel {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            guarded((), || {
                if let Some(ui) = self.ui() {
                    ui.show_placeholder();
                }
                self.composer().recheck(self);
                #[cfg(feature = "messages")]
                self.writer().edited(self);
            });
        }
    }

    unsafe impl NSTextViewDelegate for GitPanel {
        #[unsafe(method_id(undoManagerForTextView:))]
        fn undo_manager_for(&self, _view: &NSTextView) -> Option<Retained<NSUndoManager>> {
            guarded(None, || Some(self.composer().undo()))
        }
    }

    impl GitPanel {
        #[unsafe(method(ideGitStage:))]
        fn stage_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.stage(&self.keys_for(sender)));
        }

        #[unsafe(method(ideGitUnstage:))]
        fn unstage_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.unstage(&self.keys_for(sender)));
        }

        #[unsafe(method(ideGitDiscard:))]
        fn discard_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.discard(&self.keys_for(sender)));
        }

        #[unsafe(method(ideGitOpen:))]
        fn open_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.open(self.keys_for(sender)));
        }

        #[unsafe(method(ideGitResolve:))]
        fn resolve_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.resolve(&self.keys_for(sender)));
        }

        #[unsafe(method(ideGitContinue:))]
        fn continue_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if self.read().stash_apply.is_some() {
                    self.stashes().finish_conflict(self);
                } else {
                    self.continue_operation();
                }
            });
        }

        #[unsafe(method(ideGitAbort:))]
        fn abort_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if self.read().stash_apply.is_some() {
                    self.stashes().abort_conflict(self);
                } else {
                    self.abort_operation();
                }
            });
        }

        #[unsafe(method(ideGitDiff:))]
        fn diff_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(key) = self.keys_for(sender).first() {
                    self.show_diff(key, false);
                }
            });
        }

        #[unsafe(method(ideGitFileHistory:))]
        fn file_history_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.run_row_action(objc2::sel!(ideGitFileHistory:), self.keys_for(sender)));
        }

        #[cfg(feature = "worktrees")]
        #[unsafe(method(ideGitTakeOver:))]
        fn take_over_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.take_tree_over(&self.keys_for(sender)));
        }

        #[cfg(feature = "worktrees")]
        #[unsafe(method(ideGitOpenThread:))]
        fn open_thread_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.open_tree_thread(&self.keys_for(sender)));
        }

        #[cfg(feature = "worktrees")]
        #[unsafe(method(ideGitShowOrder:))]
        fn show_order_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.show_tree_order(&self.keys_for(sender)));
        }

        #[cfg(feature = "worktrees")]
        #[unsafe(method(ideGitKeepBranch:))]
        fn keep_branch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.keep_tree_branch(&self.keys_for(sender)));
        }

        #[cfg(feature = "worktrees")]
        #[unsafe(method(ideGitRemoveTree:))]
        fn remove_tree_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.remove_tree(&self.keys_for(sender)));
        }

        #[cfg(feature = "messages")]
        #[unsafe(method(ideGitMessage:))]
        fn message_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.writer().generate(self));
        }

        #[cfg(feature = "messages")]
        #[unsafe(method(ideGitUndoMessage:))]
        fn undo_message_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.writer().undo(self));
        }

        #[cfg(feature = "messages")]
        #[unsafe(method(ideGitShowSent:))]
        fn show_sent_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.writer().show_sent(self));
        }

        #[unsafe(method(ideGitCopyHash:))]
        fn copy_hash_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.run_row_action(objc2::sel!(ideGitCopyHash:), self.keys_for(sender)));
        }

        #[unsafe(method(ideGitCopyMessage:))]
        fn copy_message_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.run_row_action(objc2::sel!(ideGitCopyMessage:), self.keys_for(sender)));
        }

        #[unsafe(method(ideGitCopyLink:))]
        fn copy_link_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.run_row_action(objc2::sel!(ideGitCopyLink:), self.keys_for(sender)));
        }

        #[unsafe(method(ideGitBranchHere:))]
        fn branch_here_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.run_row_action(objc2::sel!(ideGitBranchHere:), self.keys_for(sender)));
        }

        #[unsafe(method(ideGitTagHere:))]
        fn tag_here_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.run_row_action(objc2::sel!(ideGitTagHere:), self.keys_for(sender)));
        }

        #[unsafe(method(ideGitCherryPick:))]
        fn cherry_pick_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.run_row_action(objc2::sel!(ideGitCherryPick:), self.keys_for(sender)));
        }

        #[unsafe(method(ideGitRevert:))]
        fn revert_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.run_row_action(objc2::sel!(ideGitRevert:), self.keys_for(sender)));
        }

        #[unsafe(method(ideGitCurrentBranch:))]
        fn current_branch_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.show_branches(Scope::Current));
        }

        #[unsafe(method(ideGitAllBranches:))]
        fn all_branches_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.show_branches(Scope::All));
        }

        #[unsafe(method(ideGitCommitPush:))]
        fn commit_push_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.composer().commit(self, Some(Task::Push)));
        }

        #[unsafe(method(ideGitCommitSync:))]
        fn commit_sync_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.composer().commit(self, Some(Task::Pull)));
        }

        #[unsafe(method(ideGitStash:))]
        fn stash_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.stashes().ask(self));
        }

        #[unsafe(method(ideGitStashStaged:))]
        fn stash_staged_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.stashes().stash_staged(self));
        }

        #[unsafe(method(ideGitApplyStash:))]
        fn apply_stash_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let keys = self.keys_for(sender);
                self.stashes().apply(self, &keys, ide_git::Unstash::Apply);
            });
        }

        #[unsafe(method(ideGitPopStash:))]
        fn pop_stash_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let keys = self.keys_for(sender);
                self.stashes().apply(self, &keys, ide_git::Unstash::Pop);
            });
        }

        #[unsafe(method(ideGitDropStash:))]
        fn drop_stash_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let keys = self.keys_for(sender);
                self.stashes().delete(self, &keys);
            });
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &objc2_app_kit::NSMenuItem) -> bool {
            guarded(false, || {
                let keys = self.list().menu_keys();
                item.action().is_none_or(|action| self.can(action, &keys))
            })
        }

        #[unsafe(method(ideGitRowClicked:))]
        fn clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(ui) = self.ui() {
                    self.list().preview(self, ui.outline.clickedRow());
                }
            });
        }

        #[unsafe(method(ideGitRowDoubleClicked:))]
        fn double_clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(ui) = self.ui() {
                    self.list().activate(self, ui.outline.clickedRow());
                }
            });
        }

        #[unsafe(method(ideGitStageAll:))]
        fn stage_all_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.stage_all());
        }

        #[unsafe(method(ideGitUnstageAll:))]
        fn unstage_all_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.unstage_all());
        }

        #[unsafe(method(ideGitCommit:))]
        fn commit_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.composer().commit(self, None));
        }

        #[unsafe(method(ideGitAmend:))]
        fn amend_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(ui) = self.ui() {
                    ui.show_placeholder();
                }
            });
        }

        #[unsafe(method(ideGitFetch:))]
        fn fetch_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.remote().run(self, Task::Fetch));
        }

        #[unsafe(method(ideGitPull:))]
        fn pull_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.remote().run(self, Task::Pull));
        }

        #[unsafe(method(ideGitPush:))]
        fn push_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.remote().run(self, Task::Push));
        }

        #[unsafe(method(ideGitCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(cancel) = self.state().busy.as_ref().and_then(|b| b.cancel.clone()) {
                    cancel.cancel();
                }
                #[cfg(feature = "messages")]
                self.writer().cancel();
            });
        }

        #[unsafe(method(ideGitBranch:))]
        fn branch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.branch_chosen(sender));
        }

        #[unsafe(method(ideGitNewBranch:))]
        fn new_branch_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.new_branch());
        }

        #[unsafe(method(ideGitInit:))]
        fn init_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.init_repository());
        }

        #[unsafe(method(ideGitRetry:))]
        fn retry_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.start_refresh());
        }

        #[unsafe(method(ideGitTrust:))]
        fn trust_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(controller) = self.controller() {
                    controller.ask_trust_again();
                }
            });
        }

        #[unsafe(method(ideGitRunThere:))]
        fn run_there_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask_run_there());
        }

        #[unsafe(method(ideGitShowOutput:))]
        fn show_output_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.show_problem_output());
        }

        #[unsafe(method(ideGitDismissProblem:))]
        fn dismiss_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.set_problem(None));
        }
    }
);

impl WorkspacePart for GitPanel {
    fn workspace(&self) -> Option<Workspace> {
        self.controller()
    }

    fn root(&self) -> &Path {
        GitPanel::root(self)
    }
}

impl GitPanel {
    /// The panel of `controller`'s workspace at `root`, which `app` finds from now on.
    pub(super) fn new(
        mtm: MainThreadMarker,
        app: &Rc<State>,
        controller: &Workspace,
        root: PathBuf,
    ) -> Retained<GitPanel> {
        let id = app.panels.next_id();
        let ivars = PanelIvars {
            handle: Handle::new(&app.panels, id, mtm),
            controller: *controller,
            root,
            ui: RefCell::new(None),
            state: RefCell::default(),
            list: List::default(),
            composer: Composer::new(mtm),
            watch: Watch::default(),
            history: History::default(),
            stashes: Stashes::default(),
            remote: Remote::default(),
            #[cfg(feature = "messages")]
            writer: Writer::default(),
            app: Rc::downgrade(app),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let panel: Retained<GitPanel> = unsafe { msg_send![super(GitPanel::alloc(mtm).set_ivars(ivars)), init] };
        app.panels.insert(id, panel.clone());
        panel
    }

    pub(crate) fn handle(&self) -> PanelHandle {
        self.ivars().handle.clone()
    }

    /// The Git panels of the app, while it runs.
    pub(crate) fn app(&self) -> Option<Rc<State>> {
        self.ivars().app.upgrade()
    }

    pub(crate) fn root(&self) -> &Path {
        &self.ivars().root
    }

    pub(crate) fn list(&self) -> &List {
        &self.ivars().list
    }

    pub(crate) fn composer(&self) -> &Composer {
        &self.ivars().composer
    }

    pub(crate) fn watch(&self) -> &Watch {
        &self.ivars().watch
    }

    pub(crate) fn history(&self) -> &History {
        &self.ivars().history
    }

    pub(crate) fn stashes(&self) -> &Stashes {
        &self.ivars().stashes
    }

    pub(crate) fn remote(&self) -> &Remote {
        &self.ivars().remote
    }

    #[cfg(feature = "messages")]
    pub(crate) fn writer(&self) -> &Writer {
        &self.ivars().writer
    }

    /// The views, while they are built.
    pub(crate) fn ui(&self) -> Option<Rc<Ui>> {
        self.ivars().ui.borrow().clone()
    }

    pub(crate) fn state(&self) -> std::cell::RefMut<'_, model::State> {
        let state = self.ivars().state.borrow_mut();
        self.list().invalidate();
        state
    }

    pub(crate) fn read(&self) -> std::cell::Ref<'_, model::State> {
        self.ivars().state.borrow()
    }

    pub(crate) fn controller(&self) -> Option<Workspace> {
        Workspace::open(self.ivars().controller.id())
    }

    pub(crate) fn repo(&self) -> Option<Repository> {
        self.ivars().state.borrow().repo.clone()
    }

    /// The repository as [`access::local`](crate::access::local) tells it from others: its root, which workspaces of
    /// different folders in it share, or the base path until git found it.
    pub(crate) fn repository(&self) -> PathBuf {
        let state = self.ivars().state.borrow();
        state
            .repo
            .as_ref()
            .map_or(self.root(), |repo| repo.root())
            .to_path_buf()
    }

    /// The rows below the row of `parent`, the sections for the top.
    pub(crate) fn children(&self, parent: Option<&RowKey>) -> Rc<[RowKey]> {
        self.list().children(parent, |parent| self.read().children(parent))
    }

    pub(crate) fn selected_keys(&self) -> Vec<RowKey> {
        self.ui().map_or_else(Vec::new, |ui| KeyedTree::selected(&ui.outline))
    }

    /// What the action that `sender` sent acts on: the rows of the context menu, the row of a button, or the selection.
    fn keys_for(&self, sender: Option<&AnyObject>) -> Vec<RowKey> {
        self.list().keys_for(self, sender)
    }
}

pub(crate) fn key_of(item: &AnyObject) -> Option<RowKey> {
    KeyedTree::key_of(item)
}

impl TreeOwner for GitPanel {
    type Key = RowKey;

    fn tree(&self) -> &KeyedTree<RowKey> {
        self.list().tree()
    }

    fn with_children<R>(&self, parent: Option<&RowKey>, read: impl FnOnce(&[RowKey]) -> R) -> R {
        read(&self.children(parent))
    }

    fn cell(&self, key: &RowKey) -> Option<Retained<NSView>> {
        self.list().cell(self, key)
    }

    fn expandable(&self, key: &RowKey) -> bool {
        self.read().expandable(key)
    }

    fn fold(&self, key: &RowKey, _place: usize) -> Fold {
        self.read().open.fold(key)
    }

    /// The files of a commit or a stash entry are read once its row opens.
    fn user_toggled(&self, key: RowKey, open: bool) {
        let read = self.state().open.note(key, open);
        match read {
            Some(Read::CommitChanges(hash)) => self.history().read_changes(self, &hash),
            Some(Read::StashChanges(hash)) => self.stashes().read_changes(self, &hash),
            None => {}
        }
    }

    /// A row the list opens itself after a reload also has its files read.
    fn toggled(&self, toggled: Toggled<RowKey>) {
        self.user_toggled(toggled.key, toggled.open);
    }
}

/// The rows of the panel's list: the graph draws its lines in row views of its own, and a section keeps AppKit's.
pub(crate) fn rows() -> OutlineRows<GitPanel> {
    tree_rows::<GitPanel>()
        .heights(|_, _, item| super::cells::height(key_of(item).as_ref()))
        .row_views(|_, view, item| match key_of(item)? {
            RowKey::Section(_) => None,
            _ => Some(super::graph::GraphRowView::kept(view)),
        })
}
