use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ide_core::testing::scratch;
use lsp_types::{
    CreateFile, DocumentChangeOperation, DocumentChanges, OneOf, OptionalVersionedTextDocumentIdentifier, Position,
    Range, RenameFile, ResourceOp, TextDocumentEdit, TextEdit, WorkspaceEdit,
};

use super::*;

mod meanwhile;

/// An editor that shows a file: its text, the version the server knows, and the texts before each undo step.
struct Shown {
    text: String,
    version: i32,
    undo: Vec<String>,
}

#[derive(Default)]
struct Mock {
    shown: HashMap<PathBuf, Shown>,
}

impl Mock {
    fn show(&mut self, path: &Path, text: &str, version: i32) {
        let shown = Shown {
            text: text.into(),
            version,
            undo: vec![],
        };
        self.shown.insert(path.to_path_buf(), shown);
    }

    fn text(&self, path: &Path) -> &str {
        &self.shown[path].text
    }

    fn undo(&mut self, path: &Path) {
        let shown = self.shown.get_mut(path).expect("shown");
        shown.text = shown.undo.pop().expect("an undo step");
    }
}

impl Editors for Mock {
    fn version(&self, path: &Path) -> Option<i32> {
        self.shown.get(path).map(|s| s.version)
    }

    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        let shown = self.shown.get_mut(path)?;
        let mut document = Document::untitled(&shown.text);
        let ranges = edits
            .iter()
            .map(|e| (crate::offsets::range(document.text(), e.range), e.new_text.clone()))
            .collect();
        for (range, text) in back_to_front(ranges) {
            document
                .apply(Edit {
                    range_utf16: range,
                    text,
                })
                .ok()?;
        }
        let before = std::mem::replace(&mut shown.text, document.text().to_string());
        shown.undo.push(before);
        shown.version += 1;
        Some(Ok(()))
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        self.shown = std::mem::take(&mut self.shown)
            .into_iter()
            .map(|(path, shown)| {
                let path = if path.starts_with(from) {
                    rebased(&path, from, to)
                } else {
                    path
                };
                (path, shown)
            })
            .collect();
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        if path.is_dir() {
            return std::fs::remove_dir_all(path).map_err(|error| io(path, error));
        }
        std::fs::remove_file(path).map_err(|error| StepError::Io {
            path: path.to_path_buf(),
            error,
        })
    }
}

fn uri(path: &Path) -> lsp_types::Uri {
    crate::uri::from_path(path)
}

/// Replaces line 0, columns `from..to`, with `text`.
fn replace(from: u32, to: u32, text: &str) -> TextEdit {
    TextEdit::new(Range::new(Position::new(0, from), Position::new(0, to)), text.into())
}

fn change(path: &Path, version: Option<i32>, edits: Vec<TextEdit>) -> DocumentChangeOperation {
    DocumentChangeOperation::Edit(TextDocumentEdit {
        text_document: OptionalVersionedTextDocumentIdentifier {
            uri: uri(path),
            version,
        },
        edits: edits.into_iter().map(OneOf::Left).collect(),
    })
}

fn rename(from: &Path, to: &Path) -> DocumentChangeOperation {
    DocumentChangeOperation::Op(ResourceOp::Rename(RenameFile {
        old_uri: uri(from),
        new_uri: uri(to),
        options: None,
        annotation_id: None,
    }))
}

fn create(path: &Path) -> DocumentChangeOperation {
    DocumentChangeOperation::Op(ResourceOp::Create(CreateFile {
        uri: uri(path),
        options: None,
        annotation_id: None,
    }))
}

fn operations(all: Vec<DocumentChangeOperation>) -> WorkspaceEdit {
    WorkspaceEdit {
        document_changes: Some(DocumentChanges::Operations(all)),
        ..WorkspaceEdit::default()
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| format!("<{e}>"))
}

#[test]
fn an_edit_then_a_rename_edits_the_file_that_is_then_renamed() {
    let dir = scratch("edit-rename");
    let (closed, moved) = (dir.join("closed.rs"), dir.join("moved.rs"));
    let (open, renamed) = (dir.join("open.rs"), dir.join("renamed.rs"));
    std::fs::write(&closed, "old name\n").unwrap();
    std::fs::write(&open, "old text\n").unwrap();
    let mut editors = Mock::default();
    editors.show(&open, "old text\n", 7);
    let edit = operations(vec![
        change(&closed, None, vec![replace(0, 3, "new")]),
        rename(&closed, &moved),
        change(&open, Some(7), vec![replace(0, 3, "new")]),
        rename(&open, &renamed),
    ]);
    assert_eq!(apply(&dir, &edit, &mut editors), Ok(()));
    assert_eq!(read(&moved), "new name\n", "the closed file was edited before it moved");
    assert!(!closed.exists());
    assert_eq!(editors.text(&renamed), "new text\n", "the editor followed its file");
    assert!(!open.exists() && renamed.exists());
}

#[test]
fn a_rename_then_an_edit_finds_the_editor_under_its_new_name() {
    let dir = scratch("rename-edit");
    let (open, renamed) = (dir.join("open.rs"), dir.join("renamed.rs"));
    std::fs::write(&open, "text\n").unwrap();
    let mut editors = Mock::default();
    editors.show(&open, "text\n", 2);
    let edit = operations(vec![
        rename(&open, &renamed),
        change(&renamed, Some(2), vec![replace(0, 0, "more ")]),
    ]);
    assert_eq!(apply(&dir, &edit, &mut editors), Ok(()));
    assert_eq!(editors.text(&renamed), "more text\n");
}

#[test]
fn a_stale_version_drops_the_whole_edit_before_anything_changes() {
    let dir = scratch("stale");
    let (closed, open) = (dir.join("closed.rs"), dir.join("open.rs"));
    std::fs::write(&closed, "closed\n").unwrap();
    std::fs::write(&open, "open\n").unwrap();
    let mut editors = Mock::default();
    editors.show(&open, "typed since\n", 5);
    let edit = operations(vec![
        change(&closed, None, vec![replace(0, 0, "x")]),
        create(&dir.join("new.rs")),
        change(&open, Some(4), vec![replace(0, 0, "x")]),
    ]);
    let failure = apply(&dir, &edit, &mut editors).unwrap_err();
    assert!(
        failure.message.starts_with("Die Datei hat sich inzwischen geändert"),
        "{failure:?}"
    );
    assert_eq!(failure.index, Some(2));
    assert_eq!(read(&closed), "closed\n");
    assert!(!dir.join("new.rs").exists());
    assert_eq!(editors.text(&open), "typed since\n");
    let closed_since = operations(vec![change(&dir.join("closed.rs"), Some(1), vec![replace(0, 0, "x")])]);
    assert!(
        apply(&dir, &closed_since, &mut editors).is_err(),
        "a version for a document no editor shows any longer is stale too"
    );
}

#[test]
fn version_0_of_a_file_no_editor_shows_is_the_file_on_disk() {
    let dir = scratch("version-0");
    let (closed, open) = (dir.join("closed.go"), dir.join("open.go"));
    std::fs::write(&closed, "Add(1, 2)\n").unwrap();
    std::fs::write(&open, "func Add() {}\n").unwrap();
    let mut editors = Mock::default();
    editors.show(&open, "func Add() {}\n", 3);
    let edit = operations(vec![
        change(&open, Some(3), vec![replace(5, 8, "Sum")]),
        change(&closed, Some(0), vec![replace(0, 3, "Sum")]),
    ]);
    assert_eq!(apply(&dir, &edit, &mut editors), Ok(()));
    assert_eq!(editors.text(&open), "func Sum() {}\n");
    assert_eq!(read(&closed), "Sum(1, 2)\n");
}

#[test]
fn a_symlink_out_of_the_folder_drops_the_whole_edit() {
    let dir = scratch("symlink");
    let outside = scratch("symlink-outside");
    std::fs::write(outside.join("target.rs"), "outside\n").unwrap();
    std::fs::write(dir.join("inside.rs"), "inside\n").unwrap();
    std::os::unix::fs::symlink(outside.join("target.rs"), dir.join("link.rs")).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("away")).unwrap();
    let mut editors = Mock::default();
    let first = change(&dir.join("inside.rs"), None, vec![replace(0, 0, "x")]);
    for last in [
        change(&dir.join("link.rs"), None, vec![replace(0, 0, "x")]),
        create(&dir.join("away/new.rs")),
        rename(&dir.join("inside.rs"), &dir.join("away/inside.rs")),
        create(&dir.join("not-there/../../escaped.rs")),
    ] {
        let failure = apply(&dir, &operations(vec![first.clone(), last.clone()]), &mut editors).unwrap_err();
        assert!(
            failure.message.contains("außerhalb des Ordners"),
            "{last:?}: {failure:?}"
        );
        assert_eq!(failure.index, Some(1));
        assert_eq!(
            read(&dir.join("inside.rs")),
            "inside\n",
            "nothing ran before the check failed"
        );
    }
    assert_eq!(read(&outside.join("target.rs")), "outside\n");
    assert!(!outside.join("new.rs").exists() && !outside.join("inside.rs").exists());
}

#[test]
fn after_a_failure_midway_the_message_names_what_changed_and_undo_takes_the_open_file_back() {
    let dir = scratch("partial");
    let (open, written, locked) = (dir.join("open.rs"), dir.join("written.rs"), dir.join("locked.rs"));
    std::fs::write(&open, "open\n").unwrap();
    std::fs::write(&written, "written\n").unwrap();
    std::fs::write(&locked, "locked\n").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o444)).unwrap();
    let mut editors = Mock::default();
    editors.show(&open, "open\n", 1);
    let edit = operations(vec![
        change(&open, Some(1), vec![replace(0, 4, "changed")]),
        change(&written, None, vec![replace(0, 7, "changed")]),
        change(&locked, None, vec![replace(0, 6, "changed")]),
        create(&dir.join("never.rs")),
    ]);
    let failure = apply(&dir, &edit, &mut editors).unwrap_err();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(failure.index, Some(2));
    assert!(failure.message.contains("locked.rs"), "{failure:?}");
    assert!(
        failure.message.contains("Schon geändert: open.rs, written.rs"),
        "{failure:?}"
    );
    assert!(failure.message.contains("widerrufen"), "{failure:?}");
    assert_eq!(read(&written), "changed\n");
    assert_eq!(read(&locked), "locked\n");
    assert!(!dir.join("never.rs").exists(), "nothing runs after the failure");
    assert_eq!(editors.text(&open), "changed\n");
    editors.undo(&open);
    assert_eq!(editors.text(&open), "open\n", "one undo step takes the open file back");
}

#[test]
fn a_closed_file_keeps_its_line_breaks_and_inserts_at_one_place_keep_their_order() {
    let dir = scratch("closed");
    let file = dir.join("crlf.rs");
    std::fs::write(&file, "ab\r\ncd\r\n").unwrap();
    let edits = vec![replace(1, 1, "1"), replace(1, 1, "2"), replace(0, 0, "<")];
    let edit = WorkspaceEdit {
        changes: Some(std::iter::once((uri(&file), edits)).collect()),
        ..WorkspaceEdit::default()
    };
    assert_eq!(apply(&dir, &edit, &mut Mock::default()), Ok(()));
    assert_eq!(read(&file), "<a12b\r\ncd\r\n");
}

#[test]
fn a_create_that_exists_fails_unless_asked_to_ignore_or_overwrite() {
    let dir = scratch("create");
    let file = dir.join("there.rs");
    std::fs::write(&file, "kept\n").unwrap();
    let failure = apply(&dir, &operations(vec![create(&file)]), &mut Mock::default()).unwrap_err();
    assert!(failure.message.contains("gibt es schon"), "{failure:?}");
    let ignoring = DocumentChangeOperation::Op(ResourceOp::Create(CreateFile {
        uri: uri(&file),
        options: Some(lsp_types::CreateFileOptions {
            overwrite: None,
            ignore_if_exists: Some(true),
        }),
        annotation_id: None,
    }));
    assert_eq!(apply(&dir, &operations(vec![ignoring]), &mut Mock::default()), Ok(()));
    assert_eq!(read(&file), "kept\n");
}

#[test]
fn renaming_or_deleting_a_symlink_acts_on_the_link_and_keeps_its_target() {
    let dir = scratch("link-itself");
    let outside = scratch("link-itself-outside");
    std::fs::write(dir.join("target.rs"), "target\n").unwrap();
    std::fs::write(outside.join("away.rs"), "away\n").unwrap();
    for (link, target) in [
        ("gone.rs", dir.join("target.rs")),
        ("moved.rs", dir.join("target.rs")),
        ("out.rs", outside.join("away.rs")),
    ] {
        std::os::unix::fs::symlink(target, dir.join(link)).unwrap();
    }
    let delete = |path: &Path| {
        DocumentChangeOperation::Op(ResourceOp::Delete(lsp_types::DeleteFile {
            uri: uri(path),
            options: None,
        }))
    };
    let all = vec![
        delete(&dir.join("gone.rs")),
        rename(&dir.join("moved.rs"), &dir.join("renamed.rs")),
        delete(&dir.join("out.rs")),
    ];
    assert_eq!(apply(&dir, &operations(all), &mut Mock::default()), Ok(()));
    for gone in ["gone.rs", "moved.rs", "out.rs"] {
        assert!(dir.join(gone).symlink_metadata().is_err(), "{gone} is gone");
    }
    let renamed = dir.join("renamed.rs").symlink_metadata().unwrap();
    assert!(renamed.file_type().is_symlink(), "the link moved, not its target");
    assert_eq!(read(&dir.join("target.rs")), "target\n");
    assert_eq!(read(&outside.join("away.rs")), "away\n");
}

/// A server that keeps its files in the folder itself and notes every change it was asked for.
struct Server {
    lane: ide_core::lane::Lane,
    log: std::sync::Mutex<Vec<String>>,
}

impl Server {
    fn note(&self, what: String) {
        self.log.lock().unwrap().push(what);
    }
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

impl Store for Server {
    fn lane(&self) -> &ide_core::lane::Lane {
        &self.lane
    }

    fn write(
        &self,
        path: &Path,
        bytes: &[u8],
        _expected: Option<ide_document::Checksum>,
    ) -> Result<(), ide_document::StoreError> {
        self.note(format!("write {}", name(path)));
        Ok(std::fs::write(path, bytes)?)
    }

    fn create(&self, path: &Path, new: New<'_>) -> std::io::Result<()> {
        self.note(format!("create {}", name(path)));
        match new {
            New::Folder => std::fs::create_dir(path),
            New::File(bytes) => std::fs::write(path, bytes),
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.note(format!("rename {} {}", name(from), name(to)));
        std::fs::rename(from, to)
    }

    fn delete(&self, path: &Path) -> std::io::Result<()> {
        self.note(format!("delete {}", name(path)));
        std::fs::remove_file(path)
    }

    fn holds(&self, path: &Path) -> bool {
        path.exists()
    }
}

/// Editors of a remote workspace's copy, whose files change only on its server.
struct Remote {
    mock: Mock,
    server: Arc<Server>,
}

impl Editors for Remote {
    fn version(&self, path: &Path) -> Option<i32> {
        self.mock.version(path)
    }

    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        self.mock.edit(path, edits)
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        self.mock.moved(from, to);
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        panic!("{} went to the Trash, which a server has none of", path.display());
    }

    fn store(&self, _path: &Path) -> Option<Arc<dyn Store>> {
        Some(self.server.clone())
    }
}

#[test]
fn in_a_remote_copy_every_file_change_goes_through_its_server() {
    let dir = scratch("remote");
    let (closed, moved) = (dir.join("closed.rs"), dir.join("moved.rs"));
    std::fs::write(&closed, "old\n").unwrap();
    let (made, gone) = (dir.join("new/deep/made.rs"), dir.join("gone.rs"));
    std::fs::write(&gone, "").unwrap();
    let mut editors = Remote {
        mock: Mock::default(),
        server: Arc::new(Server {
            lane: ide_core::lane::Lane::new("test-remote-edits", 1, 8),
            log: std::sync::Mutex::new(Vec::new()),
        }),
    };
    let delete = DocumentChangeOperation::Op(ResourceOp::Delete(lsp_types::DeleteFile {
        uri: uri(&gone),
        options: None,
    }));
    let edit = operations(vec![
        change(&closed, None, vec![replace(0, 3, "new")]),
        rename(&closed, &moved),
        create(&made),
        delete,
    ]);
    apply(dir.path(), &edit, &mut editors).unwrap();
    assert_eq!(read(&moved), "new\n");
    assert!(made.is_file() && !gone.exists());
    assert_eq!(
        *editors.server.log.lock().unwrap(),
        [
            "write closed.rs",
            "rename closed.rs moved.rs",
            "create new",
            "create deep",
            "create made.rs",
            "delete gone.rs",
        ]
    );
}

/// Editors whose folder the user stops trusting after `trusted` more questions.
struct Revoking {
    mock: Mock,
    trusted: std::cell::Cell<usize>,
}

impl Editors for Revoking {
    fn version(&self, path: &Path) -> Option<i32> {
        self.mock.version(path)
    }

    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        self.mock.edit(path, edits)
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        self.mock.moved(from, to);
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        self.mock.trash(path)
    }

    fn permitted(&self, folder: &Path) -> Result<(), StepError> {
        let left = self.trusted.get();
        self.trusted.set(left.saturating_sub(1));
        if left == 0 {
            return Err(StepError::Untrusted(folder.to_path_buf()));
        }
        Ok(())
    }
}

#[test]
fn trust_taken_back_before_the_edit_runs_leaves_every_file_alone() {
    let dir = scratch("untrusted-before");
    let file = dir.join("a.rs");
    std::fs::write(&file, "old\n").unwrap();
    let mut editors = Revoking {
        mock: Mock::default(),
        trusted: std::cell::Cell::new(0),
    };
    let failure = apply(
        &dir,
        &operations(vec![change(&file, None, vec![replace(0, 3, "new")])]),
        &mut editors,
    );
    let failure = failure.unwrap_err();
    assert_eq!(failure.index, None);
    assert!(failure.message.contains("Ordner nicht vertraut"), "{failure:?}");
    assert_eq!(read(&file), "old\n");
}

#[test]
fn trust_taken_back_midway_stops_at_the_next_change_and_names_what_changed() {
    let dir = scratch("untrusted-midway");
    let (first, second) = (dir.join("first.rs"), dir.join("second.rs"));
    std::fs::write(&first, "old\n").unwrap();
    std::fs::write(&second, "old\n").unwrap();
    let mut editors = Revoking {
        mock: Mock::default(),
        trusted: std::cell::Cell::new(2),
    };
    let edit = operations(vec![
        change(&first, None, vec![replace(0, 3, "new")]),
        change(&second, None, vec![replace(0, 3, "new")]),
    ]);
    let failure = apply(&dir, &edit, &mut editors).unwrap_err();
    assert_eq!(failure.index, Some(1));
    assert!(failure.message.contains("Ordner nicht vertraut"), "{failure:?}");
    assert!(failure.message.contains("Schon geändert: first.rs"), "{failure:?}");
    assert_eq!((read(&first).as_str(), read(&second).as_str()), ("new\n", "old\n"));
}

/// Editors whose open file the user types into between the checks and the change.
struct TypedMeanwhile(Mock);

impl Editors for TypedMeanwhile {
    fn version(&self, path: &Path) -> Option<i32> {
        self.0.version(path)
    }

    fn edit(&mut self, path: &Path, _edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        self.0
            .shown
            .contains_key(path)
            .then(|| Err(StepError::Changed(path.to_path_buf())))
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        self.0.moved(from, to);
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        self.0.trash(path)
    }
}

#[test]
fn a_file_typed_into_after_the_checks_keeps_its_text_and_the_edit_ends_there() {
    let dir = scratch("typed-meanwhile");
    let (open, closed) = (dir.join("open.rs"), dir.join("closed.rs"));
    std::fs::write(&open, "old\n").unwrap();
    std::fs::write(&closed, "old\n").unwrap();
    let mut editors = TypedMeanwhile(Mock::default());
    editors.0.show(&open, "typed\n", 4);
    let edit = operations(vec![
        change(&open, Some(4), vec![replace(0, 3, "new")]),
        change(&closed, None, vec![replace(0, 3, "new")]),
    ]);
    let failure = apply(&dir, &edit, &mut editors).unwrap_err();
    assert_eq!(failure.index, Some(0));
    assert!(failure.message.contains("inzwischen geändert"), "{failure:?}");
    assert_eq!(editors.0.text(&open), "typed\n");
    assert_eq!(read(&closed), "old\n", "nothing runs after it");
}

fn delete(path: &Path) -> DocumentChangeOperation {
    DocumentChangeOperation::Op(ResourceOp::Delete(lsp_types::DeleteFile {
        uri: uri(path),
        options: None,
    }))
}

#[test]
fn a_file_in_a_folder_renamed_before_is_edited_under_its_new_name() {
    let dir = scratch("folder-rename");
    let (from, to) = (dir.join("a"), dir.join("b"));
    std::fs::create_dir(&from).unwrap();
    std::fs::write(from.join("closed.rs"), "old\n").unwrap();
    std::fs::write(from.join("open.rs"), "old\n").unwrap();
    let mut editors = Mock::default();
    editors.show(&from.join("open.rs"), "old\n", 3);
    let edit = operations(vec![
        change(&from.join("closed.rs"), None, vec![replace(0, 0, "very ")]),
        rename(&from, &to),
        change(&to.join("closed.rs"), None, vec![replace(0, 0, "a ")]),
        change(&to.join("open.rs"), Some(3), vec![replace(0, 3, "new")]),
    ]);
    assert_eq!(apply(&dir, &edit, &mut editors), Ok(()));
    assert_eq!(read(&to.join("closed.rs")), "a very old\n");
    assert_eq!(editors.text(&to.join("open.rs")), "new\n");

    let under_the_old_name = operations(vec![
        rename(&to, &from),
        change(&to.join("closed.rs"), None, vec![replace(0, 0, "x")]),
    ]);
    let failure = apply(&dir, &under_the_old_name, &mut editors).unwrap_err();
    assert!(failure.message.contains("gibt es nicht"), "{failure:?}");
    assert!(to.is_dir(), "nothing ran");
}

#[test]
fn a_file_of_a_deleted_folder_may_be_made_anew() {
    let dir = scratch("folder-delete");
    let folder = dir.join("gen");
    std::fs::create_dir(&folder).unwrap();
    for name in ["x.rs", "y.rs"] {
        std::fs::write(folder.join(name), "old\n").unwrap();
    }
    let edit = operations(vec![
        delete(&folder),
        create(&folder.join("x.rs")),
        change(&folder.join("x.rs"), None, vec![replace(0, 0, "new\n")]),
    ]);
    assert_eq!(apply(&dir, &edit, &mut Mock::default()), Ok(()));
    assert_eq!(read(&folder.join("x.rs")), "new\n");
    assert!(!folder.join("y.rs").exists());
}

#[test]
fn a_link_in_a_renamed_folder_still_leads_no_edit_out_of_the_folder() {
    let dir = scratch("folder-link");
    let outside = scratch("folder-link-outside");
    std::fs::write(outside.join("target.rs"), "outside\n").unwrap();
    std::fs::create_dir(dir.join("a")).unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.join("a/away")).unwrap();
    let edit = operations(vec![
        rename(&dir.join("a"), &dir.join("b")),
        change(&dir.join("b/away/target.rs"), None, vec![replace(0, 0, "x")]),
    ]);
    let failure = apply(&dir, &edit, &mut Mock::default()).unwrap_err();
    assert!(failure.message.contains("außerhalb des Ordners"), "{failure:?}");
    assert_eq!(read(&outside.join("target.rs")), "outside\n");
    assert!(dir.join("a").is_dir(), "nothing ran");
}

#[test]
fn rewriting_keeps_links_and_permissions_and_replaces_each_file_whole() {
    use std::os::unix::fs::MetadataExt;
    let dir = scratch("rewrite");
    let (real, link) = (dir.join("real.sh"), dir.join("link.sh"));
    std::fs::write(&real, b"\xFFold").unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o750)).unwrap();
    std::os::unix::fs::symlink("real.sh", &link).unwrap();
    let before = real.metadata().unwrap().ino();
    assert_eq!(rewrite(&[&link], |_, _| Some(b"\xFFnew".to_vec())), Ok(()));
    assert_eq!(std::fs::read(&real).unwrap(), b"\xFFnew");
    let after = real.metadata().unwrap();
    assert_ne!(after.ino(), before, "a new file took the old one's place");
    assert_eq!(after.permissions().mode() & 0o777, 0o750);
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
}

#[test]
fn a_rewrite_that_fails_at_one_file_takes_the_others_back_and_says_why() {
    let dir = scratch("rewrite-back");
    let (first, second) = (dir.join("first.rs"), dir.join("second.rs"));
    std::fs::write(&first, "old\n").unwrap();
    std::fs::write(&second, "old\n").unwrap();
    std::fs::set_permissions(&second, std::fs::Permissions::from_mode(0o444)).unwrap();
    let failure = rewrite(&[&first, &second], |_, _| Some(b"new\n".to_vec())).unwrap_err();
    assert_eq!(failure.index, Some(1));
    assert!(failure.message.contains("second.rs"), "{failure:?}");
    assert!(failure.message.contains("schreibgeschützt"), "{failure:?}");
    assert!(!failure.message.contains("first.rs"), "{failure:?}");
    assert_eq!((read(&first).as_str(), read(&second).as_str()), ("old\n", "old\n"));
}

#[test]
fn a_write_of_another_program_amid_a_rewrite_stays_and_the_rest_goes_back() {
    let dir = scratch("rewrite-race");
    let (first, second) = (dir.join("first.rs"), dir.join("second.rs"));
    std::fs::write(&first, "old\n").unwrap();
    std::fs::write(&second, "old\n").unwrap();
    let failure = rewrite(&[&first, &second], |index, _| {
        if index == 1 {
            std::fs::write(&second, "from another program\n").unwrap();
        }
        Some(b"new\n".to_vec())
    })
    .unwrap_err();
    assert!(failure.message.contains("second.rs"), "{failure:?}");
    assert_eq!(read(&first), "old\n");
    assert_eq!(read(&second), "from another program\n");
}

#[test]
fn a_rename_that_changes_only_the_case_of_a_name_is_made() {
    let dir = scratch("workspace-edit-case");
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("Foo.rs"), "x").unwrap();
    if !root.join("foo.rs").exists() {
        return; // The volume tells the two names apart.
    }
    let edit = operations(vec![rename(&root.join("Foo.rs"), &root.join("foo.rs"))]);
    assert_eq!(apply(&root, &edit, &mut Mock::default()), Ok(()));
    let names: Vec<String> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, ["foo.rs"]);
}
