//! One undo for a workspace edit over several files (E236). Each open editor keeps the edit as an undo step of its
//! own; undoing one of them undoes the others along and writes the files no editor showed back, as long as every file
//! is still as the edit left it, and otherwise only that step goes back. Redoing works the same way forward. The
//! edit's record lives in the undo handlers of its steps, and the steps' undo groups carry its mark, so that only its
//! own steps are undone along.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use dispatch2::MainThreadBound;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::util::{guarded, main_soon};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::NSTextView;
use objc2_foundation::{NSNumber, NSObjectProtocol, NSString, NSUndoManager};

use crate::editor::Editor;
use crate::edits::names;
use crate::host as editor;

/// An open editor's part of the edit.
struct Open {
    serial: EditorSerial,
    path: PathBuf,
    before: String,
    after: String,
    /// Whether its step is undone.
    back: Cell<bool>,
}

/// A file no editor showed, as the edit wrote it.
struct Closed {
    path: PathBuf,
    before: Vec<u8>,
    after: Vec<u8>,
}

/// What a workspace edit changed, for undoing it as a whole.
pub(crate) struct Joint {
    open: RefCell<Vec<Open>>,
    closed: RefCell<Vec<Closed>>,
    /// Whether the files no editor showed hold their bytes from before the edit again.
    closed_back: Cell<bool>,
    /// Whether the edit may go back as a whole: it ran in full, changed text only, in at least two files, each read.
    whole: Cell<bool>,
    /// Whether nothing rules the whole out while the edit runs.
    possible: Cell<bool>,
    /// Set while the other steps are undone or redone along with the one the user undid or redid.
    following: Cell<bool>,
    /// Set while the files no editor shows are written back.
    writing: Cell<bool>,
    /// The step undone, or redone when not undoing, while they were written, which goes on once they are.
    queued: Cell<Option<(usize, bool)>>,
}

fn mark_key() -> Retained<NSString> {
    NSString::from_str("ide-workspace-edit")
}

/// Whether `manager` can mark its undo groups, which macOS 14 cannot; there each step goes back on its own.
fn marks(manager: &NSUndoManager) -> bool {
    manager.respondsToSelector(sel!(setActionUserInfoValue:forKey:))
}

impl Joint {
    /// The record of an edit about to run; `possible` is false for an edit that also creates, renames or deletes files.
    pub(crate) fn new(possible: bool) -> Rc<Joint> {
        Rc::new(Joint {
            open: RefCell::default(),
            closed: RefCell::default(),
            closed_back: Cell::new(false),
            whole: Cell::new(false),
            possible: Cell::new(possible),
            following: Cell::new(false),
            writing: Cell::new(false),
            queued: Cell::new(None),
        })
    }

    fn mark(self: &Rc<Self>) -> Retained<NSNumber> {
        NSNumber::new_usize(Rc::as_ptr(self) as usize)
    }

    /// `view` took its part of the edit and changed from `before`; called inside the edit's undo group of `view`.
    pub(crate) fn opened(self: &Rc<Self>, view: &dyn Editor, before: String) {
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
            after: view.document().text().to_string(),
            back: Cell::new(false),
        });
        let index = open.len() - 1;
        drop(open);
        self.register(&manager, view, index);
    }

    /// A file no editor showed was written, with `bytes` before and after unless they could not be read.
    pub(crate) fn written(&self, path: &Path, bytes: Option<(Vec<u8>, Vec<u8>)>) {
        match bytes {
            Some((before, after)) => self.closed.borrow_mut().push(Closed {
                path: path.to_path_buf(),
                before,
                after,
            }),
            None => self.possible.set(false),
        }
    }

    /// The edit ran out, in full when `ran` is true.
    pub(crate) fn settle(&self, ran: bool) {
        let files = self.open.borrow().len() + self.closed.borrow().len();
        self.whole.set(ran && self.possible.get() && files > 1);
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
        if !self.whole.get() || self.following.get() {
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
        let writes: Vec<(PathBuf, Vec<u8>, Vec<u8>)> = self
            .closed
            .borrow()
            .iter()
            .map(|file| {
                let (found, wanted) = if undoing {
                    (&file.after, &file.before)
                } else {
                    (&file.before, &file.after)
                };
                (file.path.clone(), found.clone(), wanted.clone())
            })
            .collect();
        if writes.is_empty() {
            self.follow_soon(index, undoing);
            return;
        }
        self.writing.set(true);
        let joint = MainThreadBound::new(self.clone(), mtm);
        let queued = ide_core::lane::DISK.ask(
            move || ide_lsp::workspace_edit::write_back(&writes),
            move |written| {
                main_soon(move || {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    let joint = joint.get(mtm);
                    joint.writing.set(false);
                    if written == Some(true) {
                        joint.closed_back.set(undoing);
                        joint.follow_soon(index, undoing);
                    }
                    if let Some((index, undoing)) = joint.queued.take() {
                        joint.go_whole(mtm, index, undoing);
                    }
                });
            },
        );
        if queued.is_err() {
            self.writing.set(false);
        }
    }

    /// Undoes, or redoes when not `undoing`, the other steps of the edit on a later turn: the undo manager refuses to
    /// undo while it undoes.
    fn follow_soon(self: &Rc<Self>, index: usize, undoing: bool) {
        if self.open.borrow().len() < 2 {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else { return };
        let joint = MainThreadBound::new(self.clone(), mtm);
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                joint.get(mtm).follow(index, undoing);
            }
        });
    }

    /// Whether every part of the edit but step `index` is as the edit left it, or as its undo did when not `undoing`.
    fn others_as_left(&self, index: usize, undoing: bool) -> bool {
        let open = self.open.borrow();
        let open_left = open.iter().enumerate().filter(|(i, _)| *i != index).all(|(_, step)| {
            let expected = if undoing { &step.after } else { &step.before };
            step.back.get() != undoing
                && editor::find_editor(step.serial).is_some_and(|view| {
                    let document = view.document();
                    document.path() == Some(step.path.as_path()) && document.text().to_string() == *expected
                })
        });
        let closed = self.closed.borrow();
        let untouched = || {
            let shown = editor::all_editors();
            closed.iter().all(|file| {
                !shown.iter().any(|view| {
                    let document = view.document();
                    document.is_dirty() && document.path().is_some_and(|shown| names(shown, &file.path))
                })
            })
        };
        open_left && (closed.is_empty() || self.closed_back.get() != undoing) && untouched()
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
