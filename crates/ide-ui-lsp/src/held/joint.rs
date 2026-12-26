//! The record of a workspace edit over several files, by which it goes back as a whole (E236, E324).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ide_core::memory::held::{Kind, Part};
use ide_document::Text;
use ide_ui_common::text_view::EditorSerial;
use objc2::rc::Retained;
use objc2_foundation::NSObject;

pub(crate) mod delta;
pub(crate) use delta::Delta;

/// An open editor's part of the edit.
pub(crate) struct Open {
    pub(crate) serial: EditorSerial,
    pub(crate) path: PathBuf,
    pub(crate) before: Text,
    pub(crate) after: Text,
    /// Whether its step is undone.
    pub(crate) back: Cell<bool>,
}

/// A file no editor showed, as the edit wrote it.
pub(crate) struct Closed {
    pub(crate) path: PathBuf,
    pub(crate) delta: Arc<Delta>,
}

/// What a workspace edit changed, for undoing it as a whole.
pub(crate) struct Joint {
    pub(crate) open: RefCell<Vec<Open>>,
    pub(crate) closed: RefCell<Vec<Closed>>,
    /// Whether the files no editor showed hold their bytes from before the edit again.
    pub(crate) closed_back: Cell<bool>,
    /// Whether the edit may go back as a whole: it ran in full, changed text only, in at least two files, each read.
    pub(crate) whole: Cell<bool>,
    /// Whether nothing rules the whole out while the edit runs.
    pub(crate) possible: Cell<bool>,
    /// Set while the other steps are undone or redone along with the one the user undid or redid.
    pub(crate) following: Cell<bool>,
    /// Set while the files no editor shows are written back.
    pub(crate) writing: Cell<bool>,
    /// The step undone, or redone when not undoing, while they were written or before the edit ran out, which goes on
    /// once they are.
    pub(crate) queued: Cell<Option<(usize, bool)>>,
    /// Whether the edit ran out; an undo before that waits for it.
    pub(crate) settled: Cell<bool>,
    /// The target of the steps' undo handlers. An undo manager keeps no target alive, and a tab's one outlives the
    /// editors of its panes, while its handlers keep the record and this with it.
    pub(crate) target: Retained<NSObject>,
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
            target: NSObject::new(),
        })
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
    pub(crate) fn closed_editor(&self, serial: EditorSerial) {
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
    pub(crate) fn held(&self, now: impl Fn(EditorSerial) -> Option<Text>) -> Part {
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

    pub(crate) fn closed_files(&self) -> Vec<(PathBuf, Arc<Delta>)> {
        self.closed
            .borrow()
            .iter()
            .map(|file| (file.path.clone(), file.delta.clone()))
            .collect()
    }
}

/// The bytes of `text` in pieces none of `others` shares: a rope snapshot shares the leaves an edit left alone.
pub(crate) fn unshared(text: &Text, others: &[&Text]) -> usize {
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
/// it changed closes, and for the app's account of its memory.
#[derive(Default)]
pub(crate) struct Joints(pub(crate) RefCell<Vec<Weak<Joint>>>);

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
        delta::write_back(&joint.closed_files(), true, &[]).unwrap();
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
