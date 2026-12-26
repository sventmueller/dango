//! Edits that meet what the checks could not see: files only the server has, text changed since the server was asked,
//! and saves that run while a file moves.

use ide_document::{Checksum, SaveJob, StoreError};
use lsp_types::CreateFileOptions;

use super::*;

/// A server that holds a file its copy lacks, as one too large, ignored by Git or made there a moment ago.
struct Ahead {
    lane: ide_core::lane::Lane,
    held: std::sync::Mutex<Vec<u8>>,
}

impl Store for Ahead {
    fn lane(&self) -> &ide_core::lane::Lane {
        &self.lane
    }

    fn write(&self, _: &Path, bytes: &[u8], _: Option<Checksum>) -> Result<(), StoreError> {
        *self.held.lock().unwrap() = bytes.to_vec();
        Ok(())
    }

    fn create(&self, _: &Path, _: New<'_>) -> std::io::Result<()> {
        Err(std::io::ErrorKind::AlreadyExists.into())
    }

    fn rename(&self, _: &Path, _: &Path) -> std::io::Result<()> {
        Ok(())
    }

    fn delete(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }

    fn holds(&self, _: &Path) -> bool {
        false
    }
}

struct AheadEditors(Mock, Arc<Ahead>);

impl Editors for AheadEditors {
    fn version(&self, path: &Path) -> Option<i32> {
        self.0.version(path)
    }

    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        self.0.edit(path, edits)
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        self.0.moved(from, to);
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        self.0.trash(path)
    }

    fn store(&self, _: &Path) -> Option<Arc<dyn Store>> {
        Some(self.1.clone())
    }
}

#[test]
fn a_create_empties_a_file_only_the_server_has_only_when_asked_to_overwrite() {
    let dir = scratch("remote-ahead");
    for (overwrite, ignore, succeeds, held) in [
        (false, false, false, "kept\n"),
        (false, true, true, "kept\n"),
        (true, false, true, ""),
        (true, true, true, ""),
    ] {
        let server = Arc::new(Ahead {
            lane: ide_core::lane::Lane::new("test-remote-ahead", 1, 8),
            held: std::sync::Mutex::new(b"kept\n".to_vec()),
        });
        let mut editors = AheadEditors(Mock::default(), server.clone());
        let create = DocumentChangeOperation::Op(ResourceOp::Create(CreateFile {
            uri: uri(&dir.join("there.rs")),
            options: Some(CreateFileOptions {
                overwrite: Some(overwrite),
                ignore_if_exists: Some(ignore),
            }),
            annotation_id: None,
        }));
        let result = apply(dir.path(), &operations(vec![create]), &mut editors);
        let case = format!("overwrite {overwrite}, ignore {ignore}: {result:?}");
        assert_eq!(result.is_ok(), succeeds, "{case}");
        assert_eq!(*server.held.lock().unwrap(), held.as_bytes(), "{case}");
    }
}

/// Editors of which one was typed into after the server was asked for the edit.
struct ChangedSince(Mock, PathBuf);

impl Editors for ChangedSince {
    fn version(&self, path: &Path) -> Option<i32> {
        self.0.version(path)
    }

    fn unchanged(&self, path: &Path) -> bool {
        path != self.1
    }

    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        self.0.edit(path, edits)
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        self.0.moved(from, to);
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        self.0.trash(path)
    }
}

#[test]
fn an_edit_without_versions_is_dropped_whole_when_a_text_changed_since_it_was_asked_for() {
    let dir = scratch("changed-since");
    let root = dir.path().canonicalize().unwrap();
    let (typed, other) = (root.join("typed.rs"), root.join("other.rs"));
    std::fs::write(&typed, "old\n").unwrap();
    std::fs::write(&other, "old\n").unwrap();
    let mut editors = ChangedSince(Mock::default(), typed.clone());
    editors.0.show(&typed, "typed\nold\n", 4);
    let edit = |paths: &[&PathBuf]| WorkspaceEdit {
        changes: Some(
            paths
                .iter()
                .map(|path| (uri(path), vec![replace(0, 3, "new")]))
                .collect(),
        ),
        ..WorkspaceEdit::default()
    };
    let failure = apply(&root, &edit(&[&typed, &other]), &mut editors).unwrap_err();
    assert!(failure.message.contains("inzwischen geändert"), "{failure:?}");
    assert_eq!(editors.0.text(&typed), "typed\nold\n");
    assert_eq!(read(&other), "old\n", "nothing of the edit runs");

    apply(&root, &edit(&[&other]), &mut editors).unwrap();
    assert_eq!(read(&other), "new\n", "a change elsewhere stops nothing");
    let versioned = operations(vec![change(&typed, Some(4), vec![replace(0, 5, "new")])]);
    apply(&root, &versioned, &mut editors).unwrap();
    assert_eq!(
        editors.0.text(&typed),
        "new\nold\n",
        "a version the server names decides"
    );
}

/// An editor whose save has not been written yet when its file is to move.
struct Saving {
    document: Document,
    job: Option<SaveJob>,
}

impl Editors for Saving {
    fn version(&self, _: &Path) -> Option<i32> {
        None
    }

    fn edit(&mut self, _: &Path, _: &[TextEdit]) -> Option<Result<(), StepError>> {
        None
    }

    fn moving(&mut self, from: &Path) {
        assert_eq!(self.document.path(), Some(from));
        let saved = self.job.take().unwrap().run().unwrap();
        assert!(self.document.end_save(saved));
    }

    fn moved(&mut self, _: &Path, to: &Path) {
        self.document.set_path(to.to_path_buf());
    }

    fn trash(&mut self, _: &Path) -> Result<(), StepError> {
        Ok(())
    }
}

#[test]
fn a_file_moves_only_once_its_editors_finished_writing_it() {
    let dir = scratch("rename-saving");
    let root = dir.path().canonicalize().unwrap();
    let (old, new) = (root.join("old.rs"), root.join("new.rs"));
    std::fs::write(&old, "a\n").unwrap();
    let mut document = Document::open(&old).unwrap();
    document
        .apply(Edit {
            range_utf16: 0..0,
            text: "x".into(),
        })
        .unwrap();
    let job = document.begin_save(ide_document::ChangedOnDisk::Refuse, None).unwrap();
    let mut editors = Saving {
        document,
        job: Some(job),
    };
    apply(&root, &operations(vec![rename(&old, &new)]), &mut editors).unwrap();
    assert!(!old.exists(), "the save does not bring the old file back");
    assert_eq!(read(&new), "xa\n");
    assert_eq!(editors.document.path(), Some(new.as_path()));
    assert!(!editors.document.is_dirty());
}
