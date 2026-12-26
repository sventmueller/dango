//! One undo for a workspace edit over several files (E236). Each open editor keeps the edit as an undo step of its
//! own; undoing one of them undoes the others along and writes the files no editor showed back, as long as every file
//! is still as the edit left it, and otherwise only that step goes back. Redoing works the same way forward. The
//! edit's record lives in the undo handlers of its steps, and the steps' undo groups carry its mark, so that only its
//! own steps are undone along.
//!
//! The record is compact (E324): an open editor's texts before and after are rope snapshots that share what the edit
//! left unchanged, a closed file's part is a [`Delta`].

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use block2::RcBlock;
use dispatch2::MainThreadBound;
use ide_ui_common::util::{guarded, main_soon};
use ide_ui_common::workspace_host::{Notices, Workspace};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::NSTextView;
use objc2_foundation::{NSNumber, NSObjectProtocol, NSString, NSUndoManager};
use splat_i18n::tf;

use ide_core::explain::Explained;
use ide_core::memory::held::Part;
use ide_document::Text;

use crate::editor::Editor;
use crate::held::joint::{Joint, Joints, Open, delta};
use crate::host as editor;

/// What a take-back came to: all of it went back, or not, with the reason where there is one to tell.
pub(crate) type TakenBack = Result<(), Option<Explained>>;

/// Who waits for a take-back to end, until it is told.
type Waiting = Rc<RefCell<Option<Box<dyn FnOnce(TakenBack)>>>>;

fn mark_key() -> Retained<NSString> {
    NSString::from_str("ide-workspace-edit")
}

/// Whether `manager` can mark its undo groups, which macOS 14 cannot; there each step goes back on its own.
fn marks(manager: &NSUndoManager) -> bool {
    manager.respondsToSelector(sel!(setActionUserInfoValue:forKey:))
}

impl Joint {
    fn mark(self: &Rc<Self>) -> Retained<NSNumber> {
        NSNumber::new_usize(Rc::as_ptr(self) as usize)
    }

    /// `view` took its part of the edit and changed from `before`; called inside the edit's undo group of `view`.
    pub(crate) fn opened(self: &Rc<Self>, view: &dyn Editor, before: Text) {
        let manager = view.undoManager().filter(|manager| marks(manager));
        let path = view.document().path().map(Path::to_path_buf);
        let serial = view.serial();
        let (Some(manager), Some(path)) = (manager, path) else {
            self.possible.set(false);
            return;
        };
        let mut open = self.open.borrow_mut();
        if open.iter().any(|step| step.serial == serial) {
            self.possible.set(false);
            return;
        }
        open.push(Open {
            serial,
            path,
            before,
            after: view.document().text().clone(),
            back: Cell::new(false),
        });
        let index = open.len() - 1;
        drop(open);
        self.register(&manager, view, index);
    }

    /// The edit ran out, in full when `ran` is true.
    pub(crate) fn settle(self: &Rc<Self>, ran: bool) {
        let files = self.open.borrow().len() + self.closed.borrow().len();
        self.whole.set(ran && self.possible.get() && files > 1);
        self.settled.set(true);
        let early = self.queued.take().filter(|_| self.whole.get());
        if let (Some((index, undoing)), Some(mtm)) = (early, MainThreadMarker::new()) {
            self.go_whole(mtm, index, undoing);
        }
    }

    /// Puts the handler of step `index` into the undo group `manager` builds, with the edit's mark.
    fn register(self: &Rc<Self>, manager: &NSUndoManager, view: &dyn Editor, index: usize) {
        let joint = self.clone();
        let handler = RcBlock::new(move |_: NonNull<AnyObject>| {
            guarded((), || joint.ran(index));
        });
        let text_view: &NSTextView = view;
        let target: &AnyObject = text_view.as_ref();
        // SAFETY: The target is the editor's text view, which the handler does not use; the handler is a block that
        // takes it as an object, as the method expects.
        unsafe { manager.registerUndoWithTarget_handler(target, &handler) };
        let mark = self.mark();
        // SAFETY: The value is an `NSNumber`, which the user info holds as any object.
        unsafe { manager.setActionUserInfoValue_forKey(Some(&mark), &mark_key()) };
    }

    /// Step `index` was undone or redone.
    fn ran(self: &Rc<Self>, index: usize) {
        let Some(serial) = self.open.borrow().get(index).map(|step| step.serial) else {
            return;
        };
        let Some(view) = editor::find_editor(serial) else {
            return;
        };
        let Some(manager) = view.undoManager() else { return };
        let undoing = manager.isUndoing();
        if let Some(step) = self.open.borrow().get(index) {
            step.back.set(undoing);
        }
        self.register(&manager, &*view, index);
        if self.following.get() {
            return;
        }
        if !self.settled.get() {
            self.queued.set(Some((index, undoing)));
            return;
        }
        if !self.whole.get() {
            return;
        }
        if self.writing.get() {
            self.queued.set(Some((index, undoing)));
            return;
        }
        self.go_whole(manager.mtm(), index, undoing);
    }

    /// Takes the rest of the edit along with step `index`, back when `undoing`, if nothing changed it since.
    fn go_whole(self: &Rc<Self>, mtm: MainThreadMarker, index: usize, undoing: bool) {
        if !self.others_as_left(index, undoing) {
            return;
        }
        let files = self.closed_files();
        if files.is_empty() {
            self.follow_soon(index, undoing);
            return;
        }
        let dirty = dirty_paths();
        self.writing.set(true);
        let joint = MainThreadBound::new(self.clone(), mtm);
        let queued = ide_core::lane::DISK.ask(
            move || delta::write_back(&files, undoing, &dirty),
            move |written| {
                main_soon(move || {
                    let Some(mtm) = ide_core::main_thread::marker() else {
                        return;
                    };
                    let joint = joint.get(mtm);
                    joint.writing.set(false);
                    match written {
                        Some(Ok(())) => {
                            joint.closed_back.set(undoing);
                            joint.follow_soon(index, undoing);
                        }
                        Some(Err(why)) => joint.tell_left(index, &why),
                        None => joint.tell_left(index, &Explained::of(&ide_document::store::refused())),
                    }
                    if let Some((index, undoing)) = joint.queued.take() {
                        joint.go_whole(mtm, index, undoing);
                    }
                });
            },
        );
        if queued.is_err() {
            self.writing.set(false);
            self.queued.set(None);
            self.tell_left(index, &Explained::of(&ide_document::store::refused()));
        }
    }

    /// Tells the user, where step `index` went back or forward alone, why the edit's other files did not.
    fn tell_left(&self, index: usize, why: &Explained) {
        let serial = self.open.borrow().get(index).map(|step| step.serial);
        let workspace = serial
            .and_then(editor::find_editor)
            .and_then(|view| view.workspace_id());
        if let Some(workspace) = workspace {
            Workspace::new(workspace).show_notice(&tf(
                "Die anderen Dateien der Änderung ließen sich nicht mitnehmen: {}",
                &[&why.0],
            ));
        }
    }

    /// Takes the whole edit back, as when what it was made for failed after it ran: each editor's step is undone and
    /// the files no editor shows are written back, each only while it is as the edit left it; `then` hears whether
    /// all of it went back.
    pub(crate) fn take_back(self: &Rc<Self>, mtm: MainThreadMarker, then: impl FnOnce(TakenBack) + 'static) {
        if !self.possible.get() || self.writing.get() {
            return then(Err(None));
        }
        // Each step's undo stays apart from now on, as redoing the edit alone would name what is not there.
        self.whole.set(false);
        // Editors that share an undo manager, as the panes of a tab do, have the edit's last step on top.
        let mut open_back = true;
        for index in (0..self.open.borrow().len()).rev() {
            open_back &= self.undo_step(index);
        }
        let open_back = if open_back { Ok(()) } else { Err(None) };
        let files = self.closed_files();
        if files.is_empty() {
            return then(open_back);
        }
        let dirty = dirty_paths();
        self.writing.set(true);
        let waiting: Waiting = Rc::new(RefCell::new(Some(Box::new(then))));
        let after = MainThreadBound::new((self.clone(), waiting.clone()), mtm);
        let queued = ide_core::lane::DISK.ask(
            move || delta::write_back(&files, true, &dirty),
            move |written| {
                main_soon(move || {
                    let Some(mtm) = ide_core::main_thread::marker() else {
                        return;
                    };
                    let (joint, waiting) = after.into_inner(mtm);
                    joint.writing.set(false);
                    let written = written.unwrap_or_else(|| Err(Explained::of(&ide_document::store::refused())));
                    if written.is_ok() {
                        joint.closed_back.set(true);
                    }
                    if let Some(then) = waiting.borrow_mut().take() {
                        then(written.map_err(Some).and(open_back));
                    }
                });
            },
        );
        if queued.is_err() {
            self.writing.set(false);
            if let Some(then) = waiting.borrow_mut().take() {
                then(Err(Some(Explained::of(&ide_document::store::refused()))));
            }
        }
    }

    /// Undoes step `index` in its editor if its text is as the edit left it and the edit's step is on top of its undo
    /// stack; whether the step is back.
    fn undo_step(self: &Rc<Self>, index: usize) -> bool {
        let Some((serial, path, after, back)) = self
            .open
            .borrow()
            .get(index)
            .map(|step| (step.serial, step.path.clone(), step.after.clone(), step.back.get()))
        else {
            return false;
        };
        if back {
            return true;
        }
        let Some(view) = editor::find_editor(serial) else {
            return false;
        };
        let as_left = {
            let document = view.document();
            document.path() == Some(path.as_path()) && *document.text() == after
        };
        let Some(manager) = view.undoManager().filter(|_| as_left) else {
            return false;
        };
        let mark = self.mark().as_usize();
        let ours = manager
            .undoActionUserInfoValueForKey(&mark_key())
            .and_then(|value| value.downcast::<NSNumber>().ok())
            .is_some_and(|value| value.as_usize() == mark);
        if !ours || manager.groupingLevel() != 0 {
            return false;
        }
        self.following.set(true);
        manager.undo();
        self.following.set(false);
        self.open.borrow().get(index).is_some_and(|step| step.back.get())
    }

    /// Undoes, or redoes when not `undoing`, the other steps of the edit on a later turn: the undo manager refuses to
    /// undo while it undoes.
    fn follow_soon(self: &Rc<Self>, index: usize, undoing: bool) {
        if self.open.borrow().len() < 2 {
            return;
        }
        let Some(mtm) = ide_core::main_thread::marker() else {
            return;
        };
        let joint = MainThreadBound::new(self.clone(), mtm);
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                joint.get(mtm).follow(index, undoing);
            }
        });
    }

    /// Whether every open part of the edit but step `index` is as the edit left it, or as its undo did when not
    /// `undoing`, and the closed files were last written the other way; whether they still hold that, and no editor
    /// with unsaved changes shows one, is for the disk lane to tell.
    fn others_as_left(&self, index: usize, undoing: bool) -> bool {
        let open = self.open.borrow();
        let open_left = open.iter().enumerate().filter(|(i, _)| *i != index).all(|(_, step)| {
            let expected = if undoing { &step.after } else { &step.before };
            step.back.get() != undoing
                && editor::find_editor(step.serial).is_some_and(|view| {
                    let document = view.document();
                    document.path() == Some(step.path.as_path()) && document.text() == expected
                })
        });
        open_left && (self.closed.borrow().is_empty() || self.closed_back.get() != undoing)
    }

    /// Undoes, or redoes when not `undoing`, the steps of the edit other than `index` in their editors.
    fn follow(self: &Rc<Self>, index: usize, undoing: bool) {
        if self
            .open
            .borrow()
            .get(index)
            .is_none_or(|step| step.back.get() != undoing)
        {
            return;
        }
        self.following.set(true);
        let mark = self.mark();
        let count = self.open.borrow().len();
        for other in (0..count).filter(|other| *other != index) {
            let Some(serial) = self.open.borrow().get(other).map(|step| step.serial) else {
                continue;
            };
            let Some(manager) = editor::find_editor(serial).and_then(|view| view.undoManager()) else {
                continue;
            };
            for _ in 0..count {
                let on_top = if undoing {
                    manager.undoActionUserInfoValueForKey(&mark_key())
                } else {
                    manager.redoActionUserInfoValueForKey(&mark_key())
                };
                let ours = on_top
                    .and_then(|value| value.downcast::<NSNumber>().ok())
                    .is_some_and(|value| value.as_usize() == mark.as_usize());
                let done = self
                    .open
                    .borrow()
                    .get(other)
                    .is_none_or(|step| step.back.get() == undoing);
                // An open group would be undone first, with whatever it holds.
                if done || !ours || manager.groupingLevel() != 0 {
                    break;
                }
                if undoing {
                    manager.undo();
                } else {
                    manager.redo();
                }
            }
        }
        self.following.set(false);
    }
}

/// The files that open editors with unsaved changes show, which a write back must leave alone.
fn dirty_paths() -> Vec<PathBuf> {
    editor::all_editors()
        .iter()
        .filter(|view| view.document().is_dirty())
        .filter_map(|view| view.document().path().map(Path::to_path_buf))
        .collect()
}

impl Joints {
    /// What the workspace edits' records hold, one part each.
    pub(crate) fn held(&self) -> Vec<Part> {
        let live: Vec<Rc<Joint>> = self.0.borrow().iter().filter_map(Weak::upgrade).collect();
        let now = |serial| editor::find_editor(serial).map(|view| view.document().text().clone());
        live.iter().map(|joint| joint.held(now)).collect()
    }
}

/// What the records of workspace edits whose undo may go back as a whole hold, for the app's account of its memory.
pub fn held(state: &crate::LspState) -> Vec<Part> {
    state.joints.held()
}
