//! Moving a file or folder for an agent as the file list does (E371): the servers whose filters cover it name the edits
//! that follow, such as imports, which run first and with the move as one change. Unlike there the agent's request starts
//! the servers it needs, and a remote workspace's files move on its server.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_agent_core::language::{Cancellation, Changed, LanguageError, Reply};
use ide_lsp::lsp_types::{DocumentChangeOperation, DocumentChanges, RenameFile, ResourceOp, WorkspaceEdit};
use ide_lsp::{FileOperation, Renamed, Server, uri};
use ide_project::open_files::rebased;
use ide_ui_common::util::spawn_with;

use super::change::{Change, touched, unsaved};
use super::{Inner, ready};
use crate::LspState;
use crate::file_rename::{check, conflict, merge, running};
use crate::held::commands::Asked;
use ide_lsp::agent::Gather;

/// One move of an agent.
struct Moving {
    inner: Arc<Inner>,
    /// The window's folder it is in.
    folder: PathBuf,
    /// The move by the paths the window has.
    renamed: Renamed,
    /// Where the file is, by its real path.
    real: PathBuf,
    cancel: Cancellation,
    notes: Vec<String>,
}

/// A server's label and what it wants changed.
type Answer = (String, Result<Option<WorkspaceEdit>, ide_lsp::Error>);

/// Moves the file or folder `from` to `to`, both by their real paths.
pub(super) fn file(
    inner: &Arc<Inner>,
    state: &LspState,
    (from, to): (PathBuf, PathBuf),
    cancel: &Cancellation,
    reply: Reply<Changed>,
) {
    let paths = &inner.paths;
    let (source, target) = (paths.to_window(&from), paths.to_window(&to));
    if let Some(why) = refusal(&paths.root, &source, &target) {
        reply(Err(why));
        return;
    }
    let Some(folder) = ready::folder_of(state, &paths.root, &source) else {
        let why = "nothing moved: the user has not trusted this project in the app".into();
        reply(Err(LanguageError::Failed(why)));
        return;
    };
    let moving = Moving {
        inner: inner.clone(),
        folder,
        renamed: Renamed {
            from: source,
            to: target,
            folder: false,
        },
        real: from,
        cancel: cancel.clone(),
        notes: Vec::new(),
    };
    let way = state.way();
    let started = spawn_with("lsp-agent-move", reply, move |reply| {
        let looked = moving.renamed.from.symlink_metadata();
        way.soon(move |state| match looked {
            Ok(meta) => {
                let mut moving = moving;
                moving.renamed.folder = meta.is_dir();
                moving.ready(state, reply);
            }
            Err(error) => reply(Err(LanguageError::Failed(error.to_string()))),
        });
    });
    if let Err((reply, why)) = started {
        reply(Err(LanguageError::Failed(why.0)));
    }
}

/// Why `source` cannot become `target` in the project at `root`, all as the window names them.
fn refusal(root: &Path, source: &Path, target: &Path) -> Option<LanguageError> {
    let outside = [source, target]
        .into_iter()
        .find(|path| !path.starts_with(root) || *path == root);
    if let Some(path) = outside {
        return Some(LanguageError::Outside(path.to_path_buf()));
    }
    target
        .starts_with(source)
        .then(|| LanguageError::Failed("nothing moved: the new path is the old one or lies in it".into()))
}

impl Moving {
    /// Gets the servers ready that know the file or, for a folder, the project, then asks them.
    fn ready(self, state: &LspState, reply: Reply<Changed>) {
        let (inner, cancel) = (self.inner.clone(), self.cancel.clone());
        if self.renamed.folder {
            return ready::project(&inner, state, &cancel, move |state, project| match project {
                Ok(project) => {
                    let starting = project.ready.starting;
                    ready::seeded(state, &project.plan, &project.ready.servers, move |state| {
                        self.ask(state, starting, reply);
                    });
                }
                Err(LanguageError::NoServer) => self.ask(state, false, reply),
                Err(error) => reply(Err(error)),
            });
        }
        let shown = self.renamed.from.clone();
        ready::file(&inner, state, &shown, &cancel, move |state, ready| match ready {
            Ok(_) => ready::read(state, self.real.clone(), move |state, read| {
                // TypeScript's server knows only the projects of files that are open on it.
                if let Err(error) = self.inner.open(state, &self.real, read.as_deref()) {
                    ide_ui_common::diag::report("opening a file an agent moves", format!("{error:?}"));
                }
                self.ask(state, false, reply);
            }),
            Err(LanguageError::NoServer) => self.ask(state, false, reply),
            Err(error) => reply(Err(error)),
        });
    }

    /// Asks the running servers for the edits that follow the move; some others may still be `starting`.
    fn ask(mut self, state: &LspState, starting: bool, reply: Reply<Changed>) {
        let mut servers = running(state, &self.folder);
        servers.retain(|server| {
            server.wants_file_operation(FileOperation::WillRename, std::slice::from_ref(&self.renamed))
        });
        if starting {
            self.notes
                .push("A language server was still starting, so look for imports it would have changed.".into());
        } else if servers.is_empty() {
            self.notes
                .push("No language server updates what names this path; search for the old one.".into());
        }
        let asked = Asked::now();
        let (way, renamed, cancel) = (state.way(), self.renamed.clone(), self.cancel.clone());
        let gather = Gather::new(servers.len(), move |answers: Vec<Answer>| {
            way.soon(move |state| self.answered(state, answers, asked, reply));
        });
        for server in servers {
            let (answered, label) = (gather.clone(), server.label().to_string());
            let asking = server.will_rename_files(std::slice::from_ref(&renamed), move |answer| {
                answered.add((label, answer));
            });
            match asking {
                Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
                Err(error) => gather.add((server.label().to_string(), Err(error))),
            }
        }
    }

    /// The servers gave `answers`: their edits and the move become one change, with the editors as they were `asked`.
    fn answered(mut self, state: &LspState, answers: Vec<Answer>, asked: Asked, reply: Reply<Changed>) {
        if self.cancel.is_cancelled() {
            reply(Err(LanguageError::Cancelled));
            return;
        }
        let merged = match self.merged(answers) {
            Ok(merged) => merged,
            Err(error) => {
                reply(Err(error));
                return;
            }
        };
        let servers = running(state, &self.folder);
        let change = Change {
            folder: self.folder.clone(),
            servers: servers.clone(),
            found: None,
            held: Vec::new(),
            asked,
        };
        let edited = merged.as_ref().map(touched).unwrap_or_default();
        let edit = with_move(merged, &self.renamed);
        let (inner, cancel) = (self.inner.clone(), self.cancel.clone());
        change.apply(&inner, &edit, &cancel, move |applied| {
            reply(applied.map(|_| {
                self.tell(&servers);
                let files: Vec<(PathBuf, usize)> = edited
                    .into_iter()
                    .filter_map(|(uri, count)| Some((self.now(&uri::to_path(&uri)?), count)))
                    .collect();
                Changed {
                    unsaved: unsaved(&self.inner.paths, &files),
                    files,
                    notes: self.notes,
                    ..Changed::default()
                }
            }));
        });
    }

    /// The edits in `answers` as one; those that do not fit a move are left out and noted.
    fn merged(&mut self, answers: Vec<Answer>) -> Result<Option<WorkspaceEdit>, LanguageError> {
        let mut edits = Vec::new();
        for (label, answer) in answers {
            let edit = match answer {
                Ok(Some(edit)) => check(&edit, &self.folder).map(|()| edit).map_err(|why| why.to_string()),
                Ok(None) => continue,
                Err(error) => Err(error.to_string()),
            };
            match edit {
                Ok(edit) => edits.push((label, edit)),
                Err(why) => self
                    .notes
                    .push(format!("What {label} would have changed was left out: {why}.")),
            }
        }
        if let Some((first, second, uri)) = conflict(&edits) {
            return Err(LanguageError::Failed(format!(
                "nothing moved: the language servers {first} and {second} both want to change {}",
                uri::to_path(&uri).map_or_else(|| uri.as_str().to_string(), |path| path.display().to_string())
            )));
        }
        Ok(merge(edits.into_iter().map(|(_, edit)| edit)))
    }

    /// Tells `servers` that the move happened.
    fn tell(&self, servers: &[Server]) {
        let old = uri::from_path(&self.renamed.from);
        for server in servers {
            server.close_borrowed(&old);
            if let Err(error) = server.did_rename_files(std::slice::from_ref(&self.renamed)) {
                ide_ui_common::diag::report("telling a language server about a rename", error);
            }
        }
    }

    /// The real path that `path`, as the window named it before the move, has now.
    fn now(&self, path: &Path) -> PathBuf {
        let moved = rebased(path, &self.renamed.from, &self.renamed.to);
        self.inner.paths.to_real(&moved.unwrap_or_else(|| path.to_path_buf()))
    }
}

/// The text edits of `merged`, then the move `renamed`, which never takes another file's place.
fn with_move(merged: Option<WorkspaceEdit>, renamed: &Renamed) -> WorkspaceEdit {
    let edits = match merged.and_then(|edit| edit.document_changes) {
        Some(DocumentChanges::Edits(edits)) => edits,
        _ => Vec::new(),
    };
    let mut operations: Vec<DocumentChangeOperation> = edits.into_iter().map(DocumentChangeOperation::Edit).collect();
    operations.push(DocumentChangeOperation::Op(ResourceOp::Rename(RenameFile {
        old_uri: uri::from_path(&renamed.from),
        new_uri: uri::from_path(&renamed.to),
        options: None,
        annotation_id: None,
    })));
    WorkspaceEdit {
        document_changes: Some(DocumentChanges::Operations(operations)),
        ..WorkspaceEdit::default()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::{LIB, inner, project, replies};
    use super::*;

    fn moving(root: &Path) -> Moving {
        Moving {
            inner: inner(root, 1),
            folder: root.to_path_buf(),
            renamed: Renamed {
                from: root.join("src"),
                to: root.join("lib"),
                folder: true,
            },
            real: root.join("src"),
            cancel: Cancellation::new(),
            notes: Vec::new(),
        }
    }

    fn change(path: &Path) -> WorkspaceEdit {
        let range = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}});
        let uri = uri::from_path(path);
        serde_json::from_value(json!({"changes": {uri.as_str(): [{"range": range, "newText": "b"}]}})).unwrap()
    }

    #[test]
    fn a_move_stays_in_the_project_and_out_of_itself() {
        let refusal = |from: &str, to: &str| refusal(Path::new("/w"), Path::new(from), Path::new(to));
        assert_eq!(refusal("/w/a.ts", "/w/src/a.ts"), None);
        assert_eq!(
            refusal("/w/a.ts", "/x/a.ts"),
            Some(LanguageError::Outside("/x/a.ts".into()))
        );
        assert_eq!(refusal("/w", "/w/a"), Some(LanguageError::Outside("/w".into())));
        assert!(matches!(refusal("/w/a", "/w/a/b"), Some(LanguageError::Failed(_))));
        assert!(matches!(refusal("/w/a", "/w/a"), Some(LanguageError::Failed(_))));
    }

    #[test]
    fn the_servers_edits_run_before_the_move_which_overwrites_nothing() {
        let root = Path::new("/w");
        let mut moving = moving(root);
        let merged = moving
            .merged(vec![
                ("ts".into(), Ok(Some(change(&root.join("main.ts"))))),
                ("css".into(), Ok(None)),
            ])
            .unwrap();
        let edit = with_move(merged, &moving.renamed);
        let Some(DocumentChanges::Operations(operations)) = edit.document_changes else {
            panic!("no operations");
        };
        assert!(matches!(
            operations.as_slice(),
            [
                DocumentChangeOperation::Edit(_),
                DocumentChangeOperation::Op(ResourceOp::Rename(RenameFile { options: None, .. }))
            ]
        ));
        assert!(moving.notes.is_empty());
    }

    #[test]
    fn edits_that_do_not_fit_are_left_out_with_a_note_and_a_conflict_stops_the_move() {
        let root = Path::new("/w");
        let mut moving = moving(root);
        let outside = ("ts".to_string(), Ok(Some(change(Path::new("/x/a.ts")))));
        let failed = ("css".to_string(), Err(ide_lsp::Error::NotRunning));
        assert_eq!(moving.merged(vec![outside, failed]), Ok(None));
        assert_eq!(moving.notes.len(), 2);
        let same = |label: &str| (label.to_string(), Ok(Some(change(&root.join("a.ts")))));
        assert!(moving.merged(vec![same("ts"), same("eslint")]).is_err());
    }

    #[test]
    fn a_file_changed_before_the_move_is_named_where_it_is_now() {
        let (_scratch, root, real) = project("agent-move-now", LIB);
        let moving = moving(&root);
        let real_root = real.parent().and_then(Path::parent).unwrap();
        assert_eq!(moving.now(&root.join("src/lib.rs")), real_root.join("lib/lib.rs"));
        assert_eq!(moving.now(&root.join("main.rs")), real_root.join("main.rs"));
    }

    #[test]
    fn nothing_moves_in_a_folder_nobody_trusts() {
        let (_scratch, root, _) = project("agent-move-untrusted", LIB);
        let outside = root.parent().unwrap().join("elsewhere");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("a.rs"), LIB).unwrap();
        let (reply, heard) = replies();
        let names = (outside.join("a.rs"), outside.join("b.rs"));
        file(
            &inner(&outside, 1),
            &LspState::default(),
            names,
            &Cancellation::new(),
            reply,
        );
        assert!(matches!(heard.try_recv(), Ok(Err(LanguageError::Failed(_)))));
        assert!(outside.join("a.rs").exists());
    }
}
