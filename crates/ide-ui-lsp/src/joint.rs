//! One undo for a workspace edit over several files (E236). Each open editor keeps the edit as an undo step of its
//! own; undoing one of them undoes the others along and writes the files no editor showed back, as long as every file
//! is still as the edit left it, and otherwise only that step goes back. Redoing works the same way forward. The
//! edit's record lives in the undo handlers of its steps, and the steps' undo groups carry its mark, so that only its
//! own steps are undone along.
//!
//! The record is compact (E324): an open editor's texts before and after are rope snapshots that share what the edit
//! left unchanged, a closed file's part is a [`Delta`].

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use block2::RcBlock;
use dispatch2::MainThreadBound;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::util::{guarded, main_soon};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::NSTextView;
use objc2_foundation::{NSNumber, NSObjectProtocol, NSString, NSUndoManager};

use ide_core::memory::held::{Kind, Part};
use ide_document::Text;

use crate::editor::Editor;
use crate::host as editor;

mod delta;
pub(crate) use delta::Delta;

/// An open editor's part of the edit.
struct Open {
    serial: EditorSerial,
    path: PathBuf,
    before: Text,
    after: Text,
    /// Whether its step is undone.
    back: Cell<bool>,
}

/// A file no editor showed, as the edit wrote it.
struct Closed {
    path: PathBuf,
    delta: Arc<Delta>,
}

/// Who waits for a take-back to end, until it is told.
type Waiting = Rc<RefCell<Option<Box<dyn FnOnce(bool)>>>>;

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
    /// The step undone, or redone when not undoing, while they were written or before the edit ran out, which goes on
    /// once they are.
    queued: Cell<Option<(usize, bool)>>,
    /// Whether the edit ran out; an undo before that waits for it.
    settled: Cell<bool>,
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
            settled: Cell::new(false),
        })
    }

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

    /// A file no editor showed was written as `delta` says, `None` when its bytes could not be read.
    pub(crate) fn written(&self, path: &Path, delta: Option<Delta>) {
        match delta {
            Some(delta) => self.closed.borrow_mut().push(Closed {
                path: path.to_path_buf(),
                delta: Arc::new(delta),
            }),
            None => self.possible.set(false),
        }
    }

    /// The editor `serial` closed: when it took part, the edit can no longer go back as a whole, so the texts and
    /// changes kept for that go.
    fn closed_editor(&self, serial: EditorSerial) {
        let took_part = self.open.borrow().iter().any(|step| step.serial == serial);
        if !took_part {
            return;
        }
        self.whole.set(false);
        self.possible.set(false);
        for step in self.open.borrow_mut().iter_mut() {
            step.before = Text::default();
            step.after = Text::default();
        }
        self.closed.borrow_mut().clear();
    }

    /// What the record holds beyond the documents' texts, measured where the reading is taken: the closed files'
    /// changes, and the parts of each open file's snapshots shared neither with each other nor with `now`, the text its
    /// editor shows now, absent for an editor that closed.
    fn held(&self, now: impl Fn(EditorSerial) -> Option<Text>) -> Part {
        let closed: usize = self.closed.borrow().iter().map(|file| file.delta.held()).sum();
        let open: Vec<(Text, Text, Option<Text>)> = self
            .open
            .borrow()
            .iter()
            .map(|step| (step.before.clone(), step.after.clone(), now(step.serial)))
            .collect();
        Part::later(Kind::Editors, move || {
            let snapshots: usize = open
                .iter()
                .map(|(before, after, now)| {
                    unshared(before, &[after]) + now.as_ref().map_or(0, |now| unshared(after, &[before, now]))
                })
                .sum();
            (closed + snapshots) as u64
        })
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
            self.queued.set(None);
        }
    }

    fn closed_files(&self) -> Vec<(PathBuf, Arc<Delta>)> {
        self.closed
            .borrow()
            .iter()
            .map(|file| (file.path.clone(), file.delta.clone()))
            .collect()
    }

    /// Takes the whole edit back, as when what it was made for failed after it ran: each editor's step is undone and
    /// the files no editor shows are written back, each only while it is as the edit left it; `then` hears whether
    /// all of it went back.
    pub(crate) fn take_back(self: &Rc<Self>, mtm: MainThreadMarker, then: impl FnOnce(bool) + 'static) {
        if !self.possible.get() || self.writing.get() {
            return then(false);
        }
        // Each step's undo stays apart from now on, as redoing the edit alone would name what is not there.
        self.whole.set(false);
        let open_back = (0..self.open.borrow().len()).all(|index| self.undo_step(index));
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
                    let written = written == Some(true);
                    if written {
                        joint.closed_back.set(true);
                    }
                    if let Some(then) = waiting.borrow_mut().take() {
                        then(open_back && written);
                    }
                });
            },
        );
        if queued.is_err() {
            self.writing.set(false);
            if let Some(then) = waiting.borrow_mut().take() {
                then(false);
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

/// The bytes of `text` in pieces none of `others` shares: a rope snapshot shares the leaves an edit left alone.
fn unshared(text: &Text, others: &[&Text]) -> usize {
    let shared: HashSet<*const u8> = others
        .iter()
        .flat_map(|other| other.rope().chunks().map(str::as_ptr))
        .collect();
    text.rope()
        .chunks()
        .filter(|chunk| !shared.contains(&chunk.as_ptr()))
        .map(str::len)
        .sum()
}

/// The workspace edits whose undo may still go back as a whole, for letting go of what an edit keeps once an editor
/// it changed closes, and for the app's account of its memory (E315).
#[derive(Default)]
pub(crate) struct Joints(RefCell<Vec<Weak<Joint>>>);

impl Joints {
    /// Follows `joint` while its undo steps keep it.
    pub(crate) fn add(&self, joint: &Rc<Joint>) {
        let mut all = self.0.borrow_mut();
        all.retain(|joint| joint.strong_count() > 0);
        all.push(Rc::downgrade(joint));
    }

    pub(crate) fn closed(&self, serial: EditorSerial) {
        let live: Vec<Rc<Joint>> = self.0.borrow().iter().filter_map(Weak::upgrade).collect();
        for joint in live {
            joint.closed_editor(serial);
        }
    }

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

#[cfg(test)]
mod tests {
    use ide_document::{Document, Edit};

    use super::{Delta, Joint, delta, unshared};

    #[test]
    fn the_files_no_editor_showed_go_back_as_the_record_has_them() {
        let scratch = ide_core::testing::scratch("joint-take-back");
        let (a, b) = (scratch.join("a.ts"), scratch.join("b.ts"));
        let joint = Joint::new(true);
        for (path, before, after) in [(&a, "import './old';\n", "import './new';\n"), (&b, "x\n", "y\n")] {
            std::fs::write(path, after).unwrap();
            joint.written(path, Some(Delta::between(before.as_bytes(), after.as_bytes())));
        }
        assert!(delta::write_back(&joint.closed_files(), true, &[]));
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "import './old';\n");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "x\n");
    }

    #[test]
    fn the_snapshots_of_an_open_file_hold_little_beyond_its_text() {
        let line = "let value = compute(input, other_input);\n";
        let mut document = Document::untitled(&line.repeat(25_000));
        let full = document.text().to_string().len();
        let before = document.text().clone();
        for at in [40, 500_000, 990_000] {
            let edit = Edit {
                range_utf16: at..at + 5,
                text: "renamed".into(),
            };
            document.apply(edit).unwrap();
        }
        let after = document.text().clone();
        assert_eq!(after.to_string().len(), full + 6);
        let kept = unshared(&before, &[&after]);
        assert!(kept < 16 * 1024, "{kept} of {full} bytes kept apart");
        assert_eq!(
            unshared(&after, &[&before, &after]),
            0,
            "the document shares the text after"
        );
        assert_eq!(unshared(&before, &[]), full);
    }
}
