//! Renaming a file or folder in the file list of a folder of this Mac (E371): the servers whose filters cover it are
//! asked for the edits that follow it, such as imports that name it, before it moves. Their edits run as one undo step
//! over every file they touch (E236) through the same path as any workspace edit; the rename stays a step of its own.
//! Two servers that want to change the same file stop the rename, as their edits were made without each other. A
//! rename that fails after the edits takes them back. The servers hear of the rename once it happened.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_core::explain::Explained;
use ide_core::lane::READS;
use ide_lsp::lsp_types::{
    DocumentChangeOperation, DocumentChanges, OneOf, OptionalVersionedTextDocumentIdentifier, TextDocumentEdit, Uri,
    WorkspaceEdit,
};
use ide_lsp::{FileOperation, Renamed, Server, Ticket, uri};
use ide_ui_common::util::{main_after, main_soon};
use objc2::MainThreadMarker;
use splat_i18n::tf;

use crate::held::commands::Asked;
use crate::held::joint::Joint;
use crate::held::servers::State;
use crate::servers::workspace;
use crate::{LspState, host};

/// How long the servers have to answer before the rename goes ahead with the edits that came.
const WAIT: Duration = Duration::from_secs(3);

/// Carries out the rename itself, on the main thread.
pub type Rename = Box<dyn FnOnce() -> io::Result<()>>;
/// Hears how the rename went, on the main thread.
pub type Done = Box<dyn FnOnce(io::Result<()>)>;

/// One rename waiting for the servers' edits.
struct Pending {
    state: Rc<LspState>,
    root: PathBuf,
    renamed: Vec<Renamed>,
    rename: Rename,
    done: Done,
    /// The open editors as the servers were asked.
    asked: Asked,
    /// Each asked server's label and its edit, once it answered with one.
    edits: Vec<(String, WorkspaceEdit)>,
    waiting: usize,
    tickets: Vec<Ticket>,
}

type Shared = Rc<RefCell<Option<Pending>>>;

/// Renames `from` to `to` below the window folder `root` with `rename`, after the edits the servers of `root` in
/// `state` want for it, and tells `done`.
pub fn rename_following(state: &Rc<LspState>, root: &Path, from: &Path, to: &Path, rename: Rename, done: Done) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let (state, root) = (state.clone(), root.to_path_buf());
    let (from, to) = (from.to_path_buf(), to.to_path_buf());
    ide_ui_common::disk::asked_here(
        mtm,
        &READS,
        "looking at what is renamed",
        move || Renamed {
            folder: from.is_dir(),
            from,
            to,
        },
        move |renamed| rename_with_edits(&state, &root, vec![renamed], rename, done),
    );
}

/// Renames `renamed` with `rename` after the edits the servers want for it, and tells `done`.
fn rename_with_edits(state: &Rc<LspState>, root: &Path, renamed: Vec<Renamed>, rename: Rename, done: Done) {
    let servers = running(state, root);
    let asked: Vec<Server> = servers
        .into_iter()
        .filter(|server| server.wants_file_operation(FileOperation::WillRename, &renamed))
        .collect();
    let Some(mtm) = MainThreadMarker::new().filter(|_| !asked.is_empty() && host::copy_of(root).is_none()) else {
        return rename_now(state, root, &renamed, rename, done);
    };
    let shared: Shared = Rc::new(RefCell::new(Some(Pending {
        state: state.clone(),
        root: root.to_path_buf(),
        renamed: renamed.clone(),
        rename,
        done,
        asked: Asked::now(),
        edits: Vec::new(),
        waiting: asked.len(),
        tickets: Vec::new(),
    })));
    for server in asked {
        let label = server.label().to_string();
        let bound = MainThreadBound::new(shared.clone(), mtm);
        let asking = server.will_rename_files(&renamed, move |answer| {
            main_soon(move || {
                if let Some(mtm) = MainThreadMarker::new() {
                    answered(bound.get(mtm), label, answer.ok().flatten());
                }
            });
        });
        match asking {
            Ok(ticket) => {
                if let Some(pending) = shared.borrow_mut().as_mut() {
                    pending.tickets.push(ticket);
                }
            }
            Err(error) => {
                ide_ui_common::diag::report("asking a language server about a rename", error);
                answered(&shared, String::new(), None);
            }
        }
    }
    let bound = MainThreadBound::new(shared, mtm);
    main_after(WAIT, move || {
        if let Some(mtm) = MainThreadMarker::new() {
            go_on(bound.get(mtm));
        }
    });
}

/// The running servers of the window folder `root`.
fn running(state: &LspState, root: &Path) -> Vec<Server> {
    let Some(workspace) = workspace(state, root) else {
        return Vec::new();
    };
    let slots = workspace.slots.borrow();
    slots
        .iter()
        .filter_map(|slot| match &*slot.state.borrow() {
            State::Running(server) => Some(server.clone()),
            _ => None,
        })
        .collect()
}

/// A server answered, with an edit or without; the last answer lets the rename go on.
fn answered(shared: &Shared, label: String, edit: Option<WorkspaceEdit>) {
    let last = {
        let mut held = shared.borrow_mut();
        let Some(pending) = held.as_mut() else { return };
        if let Some(edit) = edit {
            pending.edits.push((label, edit));
        }
        pending.waiting = pending.waiting.saturating_sub(1);
        pending.waiting == 0
    };
    if last {
        go_on(shared);
    }
}

/// Goes on with the edits that came, once; the servers still asked are told to stop.
fn go_on(shared: &Shared) {
    let Some(pending) = shared.borrow_mut().take() else {
        return;
    };
    for ticket in &pending.tickets {
        ticket.cancel();
    }
    let Pending {
        state,
        root,
        renamed,
        rename,
        done,
        asked,
        edits,
        ..
    } = pending;
    let edits: Vec<(String, WorkspaceEdit)> = edits
        .into_iter()
        .filter(|(label, edit)| match check(edit, &root) {
            Ok(()) => true,
            Err(why) => {
                ide_ui_common::diag::report("a language server's edits for a rename", format!("{label}: {why}"));
                false
            }
        })
        .collect();
    if let Some((first, second, uri)) = conflict(&edits) {
        let file = uri::to_path(&uri).map_or_else(|| uri.as_str().to_string(), |p| p.display().to_string());
        let why = tf(
            "Die Sprachserver {} und {} wollen beide {} ändern.",
            &[&first, &second, &file],
        );
        return done(Err(io::Error::other(why)));
    }
    let Some(merged) = merge(edits.into_iter().map(|(_, edit)| edit)) else {
        return rename_now(&state, &root, &renamed, rename, done);
    };
    // Taking applied edits back can fail, so the rename must be able to follow them before they run.
    let list = renamed.clone();
    when_movable(&list, done, move |done| {
        edit_then_rename(&state, &root, renamed, (&merged, asked), rename, done)
    });
}

/// Applies `merged`, the servers' edits for `renamed` with the editors as they were `asked`, then renames with `rename`; when the rename fails, the edits go
/// back, and the error names the files they changed only if that did not work.
fn edit_then_rename(
    state: &Rc<LspState>,
    root: &Path,
    renamed: Vec<Renamed>,
    (merged, asked): (&WorkspaceEdit, Asked),
    rename: Rename,
    done: Done,
) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let edited = changed_files(merged, root);
    let after = MainThreadBound::new((state.clone(), root.to_path_buf(), renamed, rename, done), mtm);
    crate::edits::apply_kept(state, root, merged, true, Some(asked), move |applied, joint| {
        let Some(mtm) = ide_core::main_thread::marker() else {
            return;
        };
        let (state, root, renamed, rename, done) = after.into_inner(mtm);
        match applied {
            Ok(()) => rename_now(
                &state,
                &root,
                &renamed,
                rename,
                Box::new(move |result: io::Result<()>| match result {
                    Ok(()) => done(Ok(())),
                    Err(error) => take_back(joint, error, edited, done),
                }),
            ),
            Err(failure) => done(Err(io::Error::other(failure.message))),
        }
    });
}

/// The rename failed with `error` after the servers' edits, recorded in `joint`, changed `edited`: the edits go back,
/// and `done` hears the error, naming the files when they stay changed.
fn take_back(joint: Option<Rc<Joint>>, error: io::Error, edited: String, done: Done) {
    let still_changed = move |error: io::Error, why: Option<Explained>| {
        let note = tf("Die Sprachserver haben diese Dateien schon angepasst: {}", &[&edited]);
        let why = why.map(|why| format!("\n{why}")).unwrap_or_default();
        io::Error::new(error.kind(), format!("{error} {note}{why}"))
    };
    let (Some(joint), Some(mtm)) = (joint, MainThreadMarker::new()) else {
        return done(Err(still_changed(error, None)));
    };
    joint.take_back(mtm, move |back| {
        done(Err(match back {
            Ok(()) => error,
            Err(why) => still_changed(error, why),
        }));
    });
}

/// Runs `then` with `done` on the main thread once the disk lane found that the renames of `renamed` can work, or
/// tells `done` why not.
fn when_movable(renamed: &[Renamed], done: Done, then: impl FnOnce(Done) + 'static) {
    type Waiting = Rc<RefCell<Option<(Done, Box<dyn FnOnce(Done)>)>>>;
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let waiting: Waiting = Rc::new(RefCell::new(Some((done, Box::new(then)))));
    let bound = MainThreadBound::new(waiting.clone(), mtm);
    let renamed = renamed.to_vec();
    let queued = ide_core::lane::DISK.ask(
        move || movable(&renamed),
        move |result| {
            main_soon(move || {
                let Some(mtm) = ide_core::main_thread::marker() else {
                    return;
                };
                let Some((done, then)) = bound.get(mtm).borrow_mut().take() else {
                    return;
                };
                match result {
                    Some(Ok(())) => then(done),
                    Some(Err(error)) => done(Err(error)),
                    None => done(Err(ide_document::store::refused())),
                }
            });
        },
    );
    let refused = queued.is_err().then(|| waiting.borrow_mut().take()).flatten();
    if let Some((done, _)) = refused {
        done(Err(ide_document::store::refused()));
    }
}

/// Why the renames of `renamed` cannot work now: a source is gone, or something else lies at a target already, which
/// the rename would replace without a word.
fn movable(renamed: &[Renamed]) -> io::Result<()> {
    ide_core::main_guard::blocking("looking whether a rename can work");
    use std::os::unix::fs::MetadataExt;
    for Renamed { from, to, .. } in renamed {
        let source = from.symlink_metadata()?;
        match to.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            // Only the case of a name changes, on a file system that ignores it.
            Ok(target) if (target.dev(), target.ino()) == (source.dev(), source.ino()) => {}
            Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        }
    }
    Ok(())
}

/// The files `edit` changes, relative to `root`, for the user to read.
fn changed_files(edit: &WorkspaceEdit, root: &Path) -> String {
    let names: Vec<String> = ide_lsp::edited_documents(edit)
        .iter()
        .filter_map(uri::to_path)
        .map(|path| path.strip_prefix(root).unwrap_or(&path).display().to_string())
        .collect();
    names.join(", ")
}

/// Renames, once nothing lies at the new name, and tells the running servers of `root` after it worked.
fn rename_now(state: &Rc<LspState>, root: &Path, renamed: &[Renamed], rename: Rename, done: Done) {
    let (state, root, list) = (state.clone(), root.to_path_buf(), renamed.to_vec());
    when_movable(renamed, done, move |done| {
        let result = rename();
        if result.is_ok() {
            for server in running(&state, &root) {
                if let Err(error) = server.did_rename_files(&list) {
                    ide_ui_common::diag::report("telling a language server about a rename", error);
                }
            }
        }
        done(result);
    });
}

/// Why `edit` is no edit to make before a rename below `root`: it changes text only, of files inside `root`.
fn check(edit: &WorkspaceEdit, root: &Path) -> Result<(), Unfit> {
    if let Some(DocumentChanges::Operations(operations)) = &edit.document_changes
        && operations.iter().any(|o| matches!(o, DocumentChangeOperation::Op(_)))
    {
        return Err(Unfit::FileOperations);
    }
    for document in ide_lsp::edited_documents(edit) {
        match uri::to_path(&document) {
            Some(path) if path.starts_with(root) && !path.components().any(|c| c.as_os_str() == "..") => {}
            _ => return Err(Unfit::Outside(document)),
        }
    }
    Ok(())
}

/// Why a server's edit is left out of a rename, for the log.
#[derive(Debug)]
enum Unfit {
    FileOperations,
    /// It changes the document outside the folder.
    Outside(Uri),
}

impl std::fmt::Display for Unfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FileOperations => f.write_str("it creates, renames or deletes files"),
            Self::Outside(document) => write!(f, "it changes {} outside the folder", document.as_str()),
        }
    }
}

/// Two servers whose edits change the same document, with it.
fn conflict(edits: &[(String, WorkspaceEdit)]) -> Option<(String, String, Uri)> {
    let mut seen: Vec<(Uri, &str)> = Vec::new();
    for (label, edit) in edits {
        for document in ide_lsp::edited_documents(edit) {
            if let Some((_, other)) = seen.iter().find(|(uri, _)| *uri == document) {
                return Some((other.to_string(), label.clone(), document));
            }
            seen.push((document, label));
        }
    }
    None
}

/// The edits of `edits`, which change different documents, as one edit by document; `None` when none changes anything.
fn merge(edits: impl IntoIterator<Item = WorkspaceEdit>) -> Option<WorkspaceEdit> {
    let mut changes: Vec<TextDocumentEdit> = Vec::new();
    for edit in edits {
        match edit.document_changes {
            Some(DocumentChanges::Edits(edits)) => changes.extend(edits),
            Some(DocumentChanges::Operations(operations)) => {
                changes.extend(operations.into_iter().filter_map(|o| match o {
                    DocumentChangeOperation::Edit(edit) => Some(edit),
                    DocumentChangeOperation::Op(_) => None,
                }));
            }
            None => {
                let mut by_uri: Vec<_> = edit.changes.unwrap_or_default().into_iter().collect();
                by_uri.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
                changes.extend(by_uri.into_iter().map(|(uri, edits)| TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier { uri, version: None },
                    edits: edits.into_iter().map(OneOf::Left).collect(),
                }));
            }
        }
    }
    changes.retain(|change| !change.edits.is_empty());
    (!changes.is_empty()).then(|| WorkspaceEdit {
        document_changes: Some(DocumentChanges::Edits(changes)),
        ..WorkspaceEdit::default()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn edit(value: serde_json::Value) -> WorkspaceEdit {
        serde_json::from_value(value).unwrap()
    }

    fn change(uri: &str) -> serde_json::Value {
        json!({uri: [{"range": {"start": {"line": 0, "character": 8}, "end": {"line": 0, "character": 9}}, "newText": "b"}]})
    }

    #[test]
    fn an_edit_may_change_text_inside_the_folder_only() {
        let root = Path::new("/p");
        assert!(check(&edit(json!({"changes": change("file:///p/src/main.ts")})), root).is_ok());
        assert!(check(&edit(json!({"changes": change("file:///elsewhere/a.ts")})), root).is_err());
        assert!(check(&edit(json!({"changes": change("file:///p/../etc/a.ts")})), root).is_err());
        let operation = edit(json!({"documentChanges": [{"kind": "delete", "uri": "file:///p/a.ts"}]}));
        assert!(
            check(&operation, root).is_err(),
            "the rename is the only file operation"
        );
    }

    #[test]
    fn two_servers_changing_the_same_file_conflict_and_different_files_do_not() {
        let a = ("ts".to_string(), edit(json!({"changes": change("file:///p/a.ts")})));
        let b = ("eslint".to_string(), edit(json!({"changes": change("file:///p/b.ts")})));
        assert!(conflict(&[a.clone(), b.clone()]).is_none());
        let same = (
            "eslint".to_string(),
            edit(
                json!({"documentChanges": [{"textDocument": {"uri": "file:///p/a.ts", "version": null}, "edits": []}]}),
            ),
        );
        let (first, second, uri) = conflict(&[a, b, same]).unwrap();
        assert_eq!(
            (first.as_str(), second.as_str(), uri.as_str()),
            ("ts", "eslint", "file:///p/a.ts")
        );
    }

    #[test]
    fn the_edits_of_several_servers_merge_into_one_by_document() {
        let a = edit(json!({"changes": change("file:///p/a.ts")}));
        let b = edit(json!({"documentChanges": [
            {"textDocument": {"uri": "file:///p/b.ts", "version": 3}, "edits": [
                {"range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 0}}, "newText": "x"}
            ]},
        ]}));
        let Some(DocumentChanges::Edits(merged)) = merge([a, b]).and_then(|m| m.document_changes) else {
            panic!("nothing merged");
        };
        let uris: Vec<&str> = merged.iter().map(|c| c.text_document.uri.as_str()).collect();
        assert_eq!(uris, ["file:///p/a.ts", "file:///p/b.ts"]);
        assert_eq!(merged[1].text_document.version, Some(3));
        assert!(merge([edit(json!({"changes": {}}))]).is_none());
    }

    #[test]
    fn a_rename_goes_ahead_only_onto_a_free_name() {
        let scratch = ide_core::testing::scratch("file-rename-movable");
        let (from, to) = (scratch.join("a.ts"), scratch.join("b.ts"));
        std::fs::write(&from, "export const a = 1;\n").unwrap();
        let renamed = |to: &Path| {
            vec![Renamed {
                from: from.clone(),
                to: to.to_path_buf(),
                folder: false,
            }]
        };
        assert!(movable(&renamed(&to)).is_ok());
        std::fs::write(&to, "export const b = 2;\n").unwrap();
        assert_eq!(
            movable(&renamed(&to)).map_err(|e| e.kind()),
            Err(io::ErrorKind::AlreadyExists),
            "a file that appeared at the target is not replaced"
        );
        let case_only = scratch.join("A.ts");
        if case_only.exists() {
            assert!(movable(&renamed(&case_only)).is_ok(), "only the case changes");
        }
        std::fs::remove_file(&from).unwrap();
        assert!(movable(&renamed(&scratch.join("c.ts"))).is_err());
    }

    #[test]
    fn the_files_an_edit_changes_are_named_inside_the_folder() {
        let both = edit(json!({"changes": {
            "file:///p/src/a.ts": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "newText": "x"}],
        }}));
        assert_eq!(changed_files(&both, Path::new("/p")), "src/a.ts");
    }
}
