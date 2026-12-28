//! What the editors of an app share: the list of them, what they hold in common beside it, and the states of the parts
//! they show.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::back;
use ide_ui_common::registry::Registry;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{AsWorkspace, TabId, WorkspaceId};
use objc2::DefinedClass;
use objc2::rc::{Retained, Weak};

use super::EditorTextView;
use crate::held::recovery::RecoveryCopies;
use crate::held::shared::{Comparisons, Found, Shared, UserChoice};
#[cfg(feature = "prediction")]
use crate::prediction::Predictions;

/// The editors' state; the app makes it, every editor holds it, and work on other threads finds it by its [`Way`].
pub type State = back::Shared<Kept>;

/// The way back to the editors' state from another thread.
pub(crate) type Way = back::Way<Kept>;

/// The states of the parts an editor shows, which the app owns and other parts of it use too.
#[derive(Default)]
pub struct Neighbours {
    pub git: Rc<ide_ui_git::State>,
    #[cfg(feature = "lsp")]
    pub servers: ide_ui_lsp::LspState,
    #[cfg(feature = "export")]
    pub exports: Rc<ide_ui_export::State>,
    #[cfg(feature = "dictation")]
    pub dictation: Rc<ide_ui_dictation::State>,
}

/// What the editors of an app share.
#[derive(Default)]
pub struct Kept {
    pub(crate) neighbours: Neighbours,
    pub(crate) editors: Registry<Weak<EditorTextView>>,
    pub(crate) editor: EditorState,
    #[cfg(feature = "prediction")]
    pub(crate) predictions: Predictions,
}

impl Kept {
    /// What editors share that show the parts of `neighbours`.
    pub fn beside(neighbours: Neighbours) -> Kept {
        Kept {
            neighbours,
            ..Kept::default()
        }
    }

    /// The editors still open, in every workspace.
    pub fn editors(&self) -> &Registry<Weak<EditorTextView>> {
        &self.editors
    }

    /// The local history of the session, which `make` gives the first time, for the app's [`CopiesHost::history`].
    pub fn local_history(
        &self,
        make: impl FnOnce() -> ide_document::history::History,
    ) -> ide_document::history::History {
        self.editor.local_history.get(make)
    }

    /// What the editors share beside the list of them.
    pub(crate) fn editor(&self) -> &EditorState {
        &self.editor
    }

    /// The copies of unsaved text that are due, and where they go.
    pub(crate) fn copies(&self) -> &RecoveryCopies {
        &self.editor.recovery_copies
    }

    /// The providers of edit prediction and what the editors asked them.
    #[cfg(feature = "prediction")]
    pub fn predictions(&self) -> &Predictions {
        &self.predictions
    }
}

/// The state of the editors beside the list of them.
#[derive(Default)]
pub(crate) struct EditorState {
    #[cfg(feature = "minimap")]
    pub(crate) minimap: UserChoice<bool>,
    /// How many header lines editors hold at most, 0 while Sticky Scroll is off.
    #[cfg(feature = "sticky")]
    pub(crate) sticky: UserChoice<usize>,
    /// Whether editors show diagnostics at the end of their lines.
    #[cfg(feature = "lsp")]
    pub(crate) line_diagnostics: UserChoice<bool>,
    /// Whether editors show the blame of the cursor's line at its end.
    #[cfg(feature = "blame")]
    pub(crate) blame_at_line_end: UserChoice<bool>,
    /// Whether editors use Vim's keys.
    pub(crate) vim: UserChoice<bool>,
    /// Whether new editors wrap long lines.
    pub(crate) wrap: UserChoice<bool>,
    pub(crate) whitespace: UserChoice<bool>,
    /// When editors save without being asked to.
    pub(crate) auto_save: UserChoice<ide_document::auto_save::AutoSave>,
    pub(crate) comparisons: Comparisons,
    pub(crate) recovery_copies: RecoveryCopies,
    pub(crate) local_history: Shared,
    pub(crate) reads: Reads,
    pub(crate) disk_found: Found,
    /// The target of the menu items that open a document in Splat.
    pub(crate) splat_target: std::cell::OnceCell<Retained<objc2::runtime::NSObject>>,
    /// Whether editors draw as with increased contrast.
    #[cfg(all(feature = "selftest", feature = "lsp"))]
    pub(crate) forced_contrast: std::cell::Cell<bool>,
    /// The file the self-test has the next save panel offer.
    #[cfg(feature = "selftest")]
    pub(crate) offered: RefCell<Option<PathBuf>>,
}

/// The open editor of `cx` with `serial`, the number that other threads hold instead of the view.
pub fn find_editor(cx: &State, serial: EditorSerial) -> Option<Retained<EditorTextView>> {
    cx.editors().live().into_iter().find(|v| v.ivars().serial == serial)
}

/// The editor in tab `tab` of `workspace`, if that tab is one.
pub fn editor_of_tab(
    cx: &State,
    workspace: &(impl AsWorkspace + ?Sized),
    tab: TabId,
) -> Option<Retained<EditorTextView>> {
    editors_in(cx, workspace)
        .into_iter()
        .find(|view| view.ivars().tab.get() == Some(tab))
}

/// The live editors of `workspace`.
pub fn editors_in(cx: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Vec<Retained<EditorTextView>> {
    let workspace = workspace.as_workspace();
    cx.editors()
        .live()
        .into_iter()
        .filter(|view| view.ivars().workspace == workspace.id())
        .collect()
}

/// The files whose read for a tab still runs, with what waits for their editor.
#[derive(Default)]
pub(crate) struct Reads {
    pub(crate) running: RefCell<Vec<Read>>,
}

pub(crate) struct Read {
    pub(crate) window: WorkspaceId,
    pub(crate) path: PathBuf,
    pub(crate) waiting: Vec<Then>,
    pub(crate) kept: bool,
}

impl Reads {
    /// Whether the read of `path` in `window` runs; an open that is no preview's while it runs keeps the tab it opens.
    pub(crate) fn join(&self, window: WorkspaceId, path: &Path, preview: bool) -> bool {
        let mut running = self.running.borrow_mut();
        let Some(read) = running.iter_mut().find(|r| r.window == window && r.path == path) else {
            return false;
        };
        read.kept |= !preview;
        true
    }

    pub(crate) fn start(&self, window: WorkspaceId, path: PathBuf, preview: bool) {
        self.running.borrow_mut().push(Read {
            window,
            path,
            waiting: Vec::new(),
            kept: !preview,
        });
    }

    /// Queues `then` for the editor of `path` in `window` if its read runs; gives it back otherwise.
    pub(crate) fn wait(&self, window: WorkspaceId, path: &Path, then: Then) -> Result<(), Then> {
        let mut running = self.running.borrow_mut();
        match running.iter_mut().find(|r| r.window == window && r.path == path) {
            Some(read) => {
                read.waiting.push(then);
                Ok(())
            }
            None => Err(then),
        }
    }

    /// Ends the read of `path` in `window`, with what waited for it and whether its tab is to be kept.
    fn finish(&self, window: WorkspaceId, path: &Path) -> (Vec<Then>, bool) {
        let mut running = self.running.borrow_mut();
        let at = running.iter().position(|r| r.window == window && r.path == path);
        at.map(|at| running.remove(at))
            .map_or((Vec::new(), false), |read| (read.waiting, read.kept))
    }

    /// Ends the read of `path` as [`Reads::finish`] does, for the workspace `open` finds; where `window` closed
    /// meanwhile, what waited is let go of, so that it hears that no editor comes.
    pub(crate) fn finish_in<W>(
        &self,
        window: WorkspaceId,
        path: &Path,
        open: impl FnOnce(WorkspaceId) -> Option<W>,
    ) -> Option<(W, Vec<Then>, bool)> {
        let (waiting, kept) = self.finish(window, path);
        Some((open(window)?, waiting, kept))
    }
}

/// What wants the editor of a file that is still being read.
pub type Then = Box<dyn FnOnce(&EditorTextView)>;

#[cfg(test)]
mod tests {
    use super::*;

    fn then() -> Then {
        Box::new(|_| {})
    }

    #[test]
    fn what_waits_for_a_running_read_comes_with_its_end_and_nothing_waits_for_one_that_does_not_run() {
        let reads = Reads::default();
        let (one, two) = (WorkspaceId::new(1), WorkspaceId::new(2));
        let path = Path::new("/tmp/notes.md");
        assert!(!reads.join(one, path, true));
        assert!(
            reads.wait(one, path, then()).is_err(),
            "no read runs, so the caller runs it now"
        );
        reads.start(one, path.to_path_buf(), true);
        assert!(reads.join(one, path, true));
        assert!(!reads.join(two, path, true), "the read is the window's own");
        assert!(reads.wait(one, path, then()).is_ok());
        assert!(reads.wait(one, path, then()).is_ok());
        assert!(reads.wait(two, path, then()).is_err());
        let (waiting, kept) = reads.finish(one, path);
        assert_eq!((waiting.len(), kept), (2, false));
        assert!(!reads.join(one, path, true));
        assert!(reads.finish(one, path).0.is_empty());
    }

    #[test]
    fn a_window_that_closed_during_the_read_lets_go_of_what_waited() {
        let reads = Reads::default();
        let (closed, open) = (WorkspaceId::new(1), WorkspaceId::new(2));
        let path = Path::new("/tmp/slow.txt");
        let held = Rc::new(());
        for window in [closed, open] {
            reads.start(window, path.to_path_buf(), false);
            let held = Rc::clone(&held);
            assert!(reads.wait(window, path, Box::new(move |_| drop(held))).is_ok());
        }
        let is_open = |window| (window == open).then_some(window);
        assert!(reads.finish_in(closed, path, is_open).is_none());
        assert_eq!(Rc::strong_count(&held), 2, "only the open window's still waits");
        assert!(!reads.join(closed, path, true));
        let ended = reads.finish_in(open, path, is_open);
        assert!(ended.is_some_and(|(window, waiting, kept)| window == open && waiting.len() == 1 && kept));
    }

    #[test]
    fn an_open_that_is_no_previews_while_the_read_runs_keeps_the_tab() {
        let reads = Reads::default();
        let window = WorkspaceId::new(1);
        let path = Path::new("/tmp/index.html");
        reads.start(window, path.to_path_buf(), true);
        assert!(
            reads.join(window, path, false),
            "the double click starts no second read"
        );
        assert!(reads.join(window, path, true));
        assert!(
            reads.finish(window, path).1,
            "a later single click does not make it a preview again"
        );
        reads.start(window, path.to_path_buf(), false);
        assert!(reads.finish(window, path).1);
    }
}
