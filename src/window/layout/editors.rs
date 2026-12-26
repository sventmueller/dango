//! Clean file tabs restored from their paths. Only the documents in front need an editor; the others load once they
//! show or something needs them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_document::{Document, recovery::RecoveryId};
use objc2::rc::Weak;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSText, NSTextField, NSView};
use splat_i18n::tf;

use super::Restoring;
use crate::editor::EditorTextView;
use crate::util::{FlagGuard, activate, main_after, main_soon, ns};
use crate::window::{TabId, TabKind, tabs, tabs::TabWindow};

type Ready = Box<dyn FnOnce(&EditorTextView)>;
type Needed = Box<dyn FnOnce(Option<&EditorTextView>)>;

/// A file whose tab is open and whose editor is not.
struct File {
    path: PathBuf,
    recovery: RecoveryId,
    font_size: f64,
    loading: bool,
    /// Whether its Markdown preview opens with it.
    preview: bool,
    /// Whether the user opened its closed tab again, which gives way to the one closed before if the file is gone.
    reopened: bool,
    ready: Vec<Ready>,
    needed: Vec<Needed>,
}

/// The restored files that have no editor yet.
#[derive(Default)]
pub(super) struct Editors {
    /// Whether a layout is being put back, before which no file loads.
    restoring: Cell<bool>,
    pending: RefCell<HashMap<TabId, File>>,
}

impl Editors {
    pub(super) fn is_restoring(&self) -> bool {
        self.restoring.get()
    }

    /// Lets no file load until the guard drops.
    fn hold_back(&self) -> FlagGuard<'_> {
        FlagGuard::raise(&self.restoring)
    }

    fn expect(&self, id: TabId, path: &Path, font_size: f64) {
        let file = File {
            path: path.to_owned(),
            recovery: RecoveryId::new(),
            font_size,
            loading: false,
            preview: false,
            reopened: false,
            ready: Vec::new(),
            needed: Vec::new(),
        };
        self.pending.borrow_mut().insert(id, file);
    }

    fn forget(&self, id: TabId) {
        let file = self.pending.borrow_mut().remove(&id);
        drop(file);
    }

    fn record(&self, id: TabId) -> Option<(PathBuf, RecoveryId)> {
        let pending = self.pending.borrow();
        let file = pending.get(&id)?;
        Some((file.path.clone(), file.recovery.clone()))
    }

    fn waiting(&self) -> Vec<(TabId, PathBuf)> {
        let pending = self.pending.borrow();
        pending.iter().map(|(id, file)| (*id, file.path.clone())).collect()
    }

    fn allow_preview(&self, id: TabId) {
        if let Some(file) = self.pending.borrow_mut().get_mut(&id) {
            file.preview = true;
        }
    }

    fn reopened(&self, id: TabId) {
        if let Some(file) = self.pending.borrow_mut().get_mut(&id) {
            file.reopened = true;
        }
    }

    /// Whether the tab of `id`, whose file was read with `result`, came back for a file that is gone.
    fn is_skipped<T>(&self, id: TabId, result: &io::Result<T>) -> bool {
        let gone = |error: &io::Error| {
            matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::IsADirectory
            )
        };
        result.as_ref().is_err_and(gone) && self.pending.borrow().get(&id).is_some_and(|file| file.reopened)
    }

    /// Runs `ready` once the file of `id` has its editor, or gives it back if the file does not wait.
    fn when_ready<F: FnOnce(&EditorTextView) + 'static>(&self, id: TabId, ready: F) -> Result<(), F> {
        match self.pending.borrow_mut().get_mut(&id) {
            Some(file) => {
                file.ready.push(Box::new(ready));
                Ok(())
            }
            None => Err(ready),
        }
    }

    /// Lets `answer` know the editor of `id` once it loaded, or that its load was refused.
    fn need(&self, id: TabId, answer: impl FnOnce(Option<&EditorTextView>) + 'static) {
        if let Some(file) = self.pending.borrow_mut().get_mut(&id) {
            file.needed.push(Box::new(answer));
        }
    }

    /// Whether files in front may load now.
    fn may_load(&self) -> bool {
        !self.is_restoring() && !self.pending.borrow().is_empty()
    }

    /// Counts the file of `id` as loading; its path, unless it loads already or does not wait.
    fn start(&self, id: TabId) -> Option<PathBuf> {
        let mut pending = self.pending.borrow_mut();
        let file = pending.get_mut(&id).filter(|file| !file.loading)?;
        file.loading = true;
        Some(file.path.clone())
    }

    /// The load of `id` was refused: it waits again, and who needed it gets told.
    fn refused(&self, id: TabId) -> Vec<Needed> {
        self.pending.borrow_mut().get_mut(&id).map_or_else(Vec::new, |file| {
            file.loading = false;
            std::mem::take(&mut file.needed)
        })
    }

    /// Takes the loaded file of `id` out for its editor. A file no longer in `front` that nothing asked for goes on
    /// waiting without one.
    fn take_loaded(&self, id: TabId, front: bool) -> Option<File> {
        let mut pending = self.pending.borrow_mut();
        if !front
            && let Some(file) = pending
                .get_mut(&id)
                .filter(|file| file.ready.is_empty() && file.needed.is_empty())
        {
            file.loading = false;
            return None;
        }
        pending.remove(&id)
    }
}

impl Restoring<'_> {
    /// Brings back the complete layout before selecting which clean files to load.
    pub(crate) fn restore_editor_tabs(&self, restore: impl FnOnce()) {
        let tabs = self.controller.tabs();
        let before = tabs.current();
        {
            let _held = self.state.editors.hold_back();
            restore();
        }
        if let Some(tab) = tabs.current() {
            tabs.count_as_current(before);
            tabs.bring_forward(&tab);
        }
    }

    /// Runs `restore`, which opens documents in tabs behind the one in front, which stays in front.
    pub(super) fn restore_behind(&self, restore: impl FnOnce()) {
        let tabs = self.controller.tabs();
        let before = tabs.current();
        {
            let _held = self.state.editors.hold_back();
            restore();
        }
        tabs.count_as_current(before);
    }

    /// Whether the window is putting back the documents of its folder's layout or of the last run.
    pub(crate) fn is_restoring(&self) -> bool {
        self.state.editors.is_restoring()
    }

    /// Opens a tab for the file at `path`, which loads once it shows; none for a file that is gone.
    pub(crate) fn restore_editor(&self, path: &Path, font_size: f64) -> Option<TabId> {
        if ide_ui_common::disk::file_gone(path) {
            return None;
        }
        let title = crate::editor::tab_title(path);
        let view = NSView::new(self.controller.mtm());
        let key = Some(path.to_string_lossy().into_owned());
        let id = self.controller.tabs().add(TabKind::Editor, key, &title, view);
        self.state.editors.expect(id, path, font_size);
        Some(id)
    }

    pub(super) fn restored_editor_record(&self, id: TabId) -> Option<(Option<PathBuf>, RecoveryId)> {
        let (path, recovery) = self.state.editors.record(id)?;
        Some((Some(path), recovery))
    }

    pub(in crate::window) fn forget_editor(&self, id: TabId) {
        self.state.editors.forget(id);
    }

    pub(super) fn allow_restored_preview(&self, id: TabId) {
        self.state.editors.allow_preview(id);
    }

    /// Lets the tab `id`, which the user opened again, give way to the one closed before if its file turns out to be gone.
    pub(super) fn skip_when_gone(&self, id: TabId) {
        self.state.editors.reopened(id);
    }

    /// Runs `ready` once the restored file at `path` has its editor, or gives it back if no such file waits.
    pub(crate) fn when_restored_editor<F>(&self, path: &Path, ready: F) -> Result<(), F>
    where
        F: FnOnce(&EditorTextView) + 'static,
    {
        match self.controller.tabs().with_key(&path.to_string_lossy()) {
            Some(id) => self.state.editors.when_ready(id, ready),
            None => Err(ready),
        }
    }

    /// Loads the restored files in front of the panes of `tab`, the active pane's first.
    pub(in crate::window) fn load_editors_of(&self, tab: &TabWindow) {
        if !self.state.editors.may_load() {
            return;
        }
        let active = tab.panes.active();
        for pane in std::iter::once(active).chain(tab.panes.all().into_iter().filter(|&pane| pane != active)) {
            if let Some(document) = tab.panes.front(pane) {
                self.load_restored_editor(document.id);
            }
        }
    }

    /// The restored tabs that wait to load their file until they show, with the path of each.
    pub(in crate::window) fn pending_editors(&self) -> Vec<(TabId, PathBuf)> {
        self.state.editors.waiting()
    }

    /// Loads the editor of the restored tab `id` now, in front or not. A refused load answers with `None`.
    pub(in crate::window) fn load_editor_now(&self, id: TabId, answer: impl FnOnce(Option<&EditorTextView>) + 'static) {
        self.state.editors.need(id, answer);
        self.load_restored_editor(id);
    }

    fn load_restored_editor(&self, id: TabId) {
        let Some(path) = self.state.editors.start(id) else {
            return;
        };
        let window = MainThreadBound::new(Weak::from(self.controller), self.controller.mtm());
        let queued = ide_core::lane::READS.ask(crate::editor::read_of(path), move |result| {
            main_soon(move || {
                if let Some(controller) = MainThreadMarker::new().and_then(|mtm| window.get(mtm).load()) {
                    controller.restoring().finish_restored_editor(id, result);
                }
            });
        });
        if queued.is_err() {
            self.finish_restored_editor(id, None);
        }
    }

    fn finish_restored_editor(&self, id: TabId, result: Option<io::Result<Document>>) {
        let Some(result) = result else {
            return self.load_refused(id);
        };
        let tabs = self.controller.tabs();
        if self.state.editors.is_skipped(id, &result) {
            return tabs.skip_reopened(id);
        }
        let Some((tab, document)) = tabs.find(id) else {
            return;
        };
        let front = tabs.current().is_some_and(|current| Rc::ptr_eq(&current, &tab))
            && tab
                .panes
                .of_document(id)
                .and_then(|pane| tab.panes.front(pane))
                .is_some_and(|doc| doc.id == id);
        let Some(file) = self.state.editors.take_loaded(id, front) else {
            return;
        };
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(error) => {
                crate::diag::report("reopening a file", &error);
                return self.say_unreadable(&document, &file.path);
            }
        };
        let view = crate::editor::attach_restored(
            self.controller,
            id,
            &document.view,
            loaded,
            file.font_size,
            file.recovery,
        );
        let focused = tabs.selected() == Some(id);
        if focused {
            take_focus(&view, &document.view);
        }
        if focused && file.preview && tab.documents().len() == 1 {
            crate::window::markdown::opened(&view);
        }
        for ready in file.ready {
            ready(&view);
        }
        for answer in file.needed {
            answer(Some(&view));
        }
    }

    /// The load of `id` was refused, as too many wait: whoever needs it knows, and what is in front tries again soon.
    fn load_refused(&self, id: TabId) {
        for answer in self.state.editors.refused(id) {
            answer(None);
        }
        let window = MainThreadBound::new(Weak::from(self.controller), self.controller.mtm());
        main_after(Duration::from_millis(50), move || {
            if let Some(controller) = MainThreadMarker::new().and_then(|mtm| window.get(mtm).load())
                && let Some(tab) = controller.tabs().current()
            {
                controller.restoring().load_editors_of(&tab);
            }
        });
    }

    /// Says in the place of the editor of `document` that the file at `path` cannot be opened.
    fn say_unreadable(&self, document: &tabs::Document, path: &Path) {
        let label = NSTextField::labelWithString(
            &ns(&tf(
                "„{}“ lässt sich nicht öffnen.",
                &[&crate::editor::display_name(path)],
            )),
            self.controller.mtm(),
        );
        ide_ui_common::ui_size::set_system_font(&label, ide_ui_common::style::BODY);
        label.setTranslatesAutoresizingMaskIntoConstraints(false);
        document.view.addSubview(&label);
        activate([
            label
                .centerXAnchor()
                .constraintEqualToAnchor(&document.view.centerXAnchor()),
            label
                .centerYAnchor()
                .constraintEqualToAnchor(&document.view.centerYAnchor()),
        ]);
    }
}

/// Gives the keyboard focus to `editor`, which filled the document's view `host`, unless the user is elsewhere.
fn take_focus(editor: &EditorTextView, host: &NSView) {
    let Some(window) = editor.window() else { return };
    let free = window
        .firstResponder()
        .and_then(|responder| responder.downcast::<NSView>().ok())
        .is_none_or(|focus| {
            // AppKit gives a window that shows for the first time its first text field, the sidebar's search.
            let in_field = focus.downcast_ref::<NSText>().is_some_and(NSText::isFieldEditor);
            in_field || !focus.acceptsFirstResponder() || focus.isDescendantOf(host)
        });
    if free {
        window.makeFirstResponder(Some(editor));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: TabId = TabId::new(3);

    fn one() -> Editors {
        let editors = Editors::default();
        editors.expect(ID, Path::new("/p/a.rs"), 13.0);
        editors
    }

    #[test]
    fn a_file_loads_once_and_again_only_after_a_refused_load() {
        let editors = one();
        assert_eq!(editors.start(ID).as_deref(), Some(Path::new("/p/a.rs")));
        assert_eq!(editors.start(ID), None);
        assert!(editors.refused(ID).is_empty());
        assert!(editors.start(ID).is_some());
        assert_eq!(editors.start(TabId::new(9)), None);
    }

    #[test]
    fn a_refused_load_tells_each_who_needs_it_once() {
        let editors = one();
        let told = Rc::new(Cell::new(0));
        let count = Rc::clone(&told);
        editors.need(ID, move |view| {
            assert!(view.is_none());
            count.set(count.get() + 1);
        });
        for answer in editors.refused(ID).into_iter().chain(editors.refused(ID)) {
            answer(None);
        }
        assert_eq!(told.get(), 1);
    }

    #[test]
    fn a_file_that_left_the_front_waits_on_unless_something_asked_for_it() {
        let editors = one();
        editors.start(ID);
        assert!(editors.take_loaded(ID, false).is_none());
        assert!(editors.start(ID).is_some());
        assert!(editors.when_ready(ID, |_| {}).is_ok());
        assert!(editors.take_loaded(ID, false).is_some());
        assert!(editors.waiting().is_empty());
        assert!(editors.when_ready(ID, |_| {}).is_err());
    }

    #[test]
    fn a_file_in_front_is_taken_with_what_it_opens_with() {
        let editors = one();
        editors.allow_preview(ID);
        let record = editors.record(ID);
        let file = editors.take_loaded(ID, true).unwrap();
        assert!(file.preview);
        assert_eq!(record, Some((file.path, file.recovery)));
        assert_eq!(editors.record(ID), None);
    }

    #[test]
    fn only_a_reopened_tab_gives_way_when_its_file_is_gone() {
        let editors = one();
        let read = |kind: io::ErrorKind| Err::<(), _>(io::Error::from(kind));
        assert!(!editors.is_skipped(ID, &read(io::ErrorKind::NotFound)), "of a layout");
        editors.reopened(ID);
        editors.start(ID);
        assert!(editors.is_skipped(ID, &read(io::ErrorKind::NotFound)));
        assert!(!editors.is_skipped(ID, &read(io::ErrorKind::PermissionDenied)));
        assert!(!editors.is_skipped(ID, &Ok(())));
        editors.forget(ID);
        assert!(!editors.is_skipped(ID, &read(io::ErrorKind::NotFound)));
    }

    #[test]
    fn nothing_loads_while_a_layout_comes_back_or_when_nothing_waits() {
        let editors = one();
        assert!(editors.may_load());
        {
            let _held = editors.hold_back();
            assert!(editors.is_restoring() && !editors.may_load());
        }
        editors.forget(ID);
        assert!(!editors.may_load());
    }
}
