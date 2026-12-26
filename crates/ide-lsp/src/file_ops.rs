//! Renaming files the user starts: servers whose filters cover a file are asked for the edits that follow it, such as
//! imports, before the rename (`workspace/willRenameFiles`), and told after it (`workspace/didRenameFiles`).

use std::path::{Path, PathBuf};

use lsp_types::{FileOperationFilter, FileOperationPatternKind, Uri, WorkspaceEdit};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::Error;
use crate::file_watch::Glob;
use crate::server::{Server, Ticket};
use crate::state::State;
use crate::uri;

/// A file operation a server can ask to hear about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOperation {
    /// Before a rename, asking for edits.
    WillRename,
    /// After a rename, as news.
    DidRename,
}

impl FileOperation {
    fn method(self) -> &'static str {
        match self {
            FileOperation::WillRename => "workspace/willRenameFiles",
            FileOperation::DidRename => "workspace/didRenameFiles",
        }
    }

    /// The key under `workspace.fileOperations` of the server's capabilities.
    fn key(self) -> &'static str {
        match self {
            FileOperation::WillRename => "willRename",
            FileOperation::DidRename => "didRename",
        }
    }
}

/// One file or folder that moves, from `from` to `to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renamed {
    pub from: PathBuf,
    pub to: PathBuf,
    pub folder: bool,
}

pub fn covered(filters: &[FileOperationFilter], path: &Path, folder: bool) -> bool {
    let target = uri::from_path(path);
    filters.iter().any(|filter| {
        let scheme_fits = filter
            .scheme
            .as_deref()
            .is_none_or(|scheme| target.scheme().is_some_and(|s| s.as_str().eq_ignore_ascii_case(scheme)));
        let kind_fits = match filter.pattern.matches {
            None => true,
            Some(FileOperationPatternKind::File) => !folder,
            Some(FileOperationPatternKind::Folder) => folder,
        };
        let ignore_case = filter.pattern.options.as_ref().and_then(|o| o.ignore_case) == Some(true);
        let text = path.to_string_lossy();
        let fits = if ignore_case {
            Glob::new(&filter.pattern.glob.to_lowercase()).matches(&text.to_lowercase())
        } else {
            Glob::new(&filter.pattern.glob).matches(&text)
        };
        scheme_fits && kind_fits && fits
    })
}

/// The filters a server gave for `operation`, in its capabilities and in registrations.
fn filters(state: &State, operation: FileOperation) -> Vec<FileOperationFilter> {
    let declared = state
        .raw
        .get("workspace")
        .and_then(|w| w.get("fileOperations"))
        .and_then(|f| f.get(operation.key()));
    let registered = state
        .registrations
        .values()
        .filter(|(method, _)| method == operation.method())
        .map(|(_, options)| options);
    declared
        .into_iter()
        .chain(registered)
        .filter_map(|options| options.get("filters"))
        .filter_map(|filters| {
            Vec::<FileOperationFilter>::deserialize(filters)
                .inspect_err(|error| ide_core::diag::report("lsp: unreadable file operation filters", error))
                .ok()
        })
        .flatten()
        .collect()
}

/// The `files` parameter for the renames among `renamed` that `filters` cover.
fn files(filters: &[FileOperationFilter], renamed: &[Renamed]) -> Vec<Value> {
    renamed
        .iter()
        .filter(|r| covered(filters, &r.from, r.folder))
        .map(|r| json!({"oldUri": uri::from_path(&r.from), "newUri": uri::from_path(&r.to)}))
        .collect()
}

impl Server {
    pub fn wants_file_operation(&self, operation: FileOperation, renamed: &[Renamed]) -> bool {
        let filters = filters(&self.inner().lock(), operation);
        !files(&filters, renamed).is_empty()
    }

    /// The edits the server wants made before `renamed` move, such as imports that name them; `None` when it wants
    /// none. Unsupported when its filters cover none of them.
    pub fn will_rename_files(
        &self,
        renamed: &[Renamed],
        reply: impl FnOnce(Result<Option<WorkspaceEdit>, Error>) + Send + 'static,
    ) -> Result<Ticket, Error> {
        let files = files(&filters(&self.inner().lock(), FileOperation::WillRename), renamed);
        if files.is_empty() {
            return Err(Error::Unsupported("workspace/willRenameFiles"));
        }
        let root = uri::from_path(self.root());
        let inner = std::sync::Arc::downgrade(self.inner());
        self.call(
            "workspace/willRenameFiles",
            None,
            |_| Ok(json!({ "files": files })),
            Box::new(move |answer| {
                reply(answer.and_then(|value| {
                    let mut edit: Option<WorkspaceEdit> =
                        serde_json::from_value(value).map_err(|e| Error::Malformed(e.to_string()))?;
                    inner
                        .upgrade()
                        .ok_or(Error::ServerGone)?
                        .mapper()
                        .recount(&root, &mut edit);
                    Ok(edit)
                }));
            }),
        )
    }

    /// Tells the server that `renamed` moved, if its filters cover any of them.
    pub fn did_rename_files(&self, renamed: &[Renamed]) -> Result<(), Error> {
        let state = self.inner().lock();
        let files = files(&filters(&state, FileOperation::DidRename), renamed);
        if files.is_empty() {
            return Ok(());
        }
        state.notify(FileOperation::DidRename.method(), json!({ "files": files }))
    }
}

/// The URIs a workspace edit changes the text of, to tell edits of several servers apart.
pub fn edited_documents(edit: &WorkspaceEdit) -> Vec<Uri> {
    let mut found: Vec<Uri> = edit
        .changes
        .iter()
        .flatten()
        .map(|(uri, _)| uri::normalize(uri))
        .collect();
    match &edit.document_changes {
        Some(lsp_types::DocumentChanges::Edits(edits)) => {
            found.extend(edits.iter().map(|e| uri::normalize(&e.text_document.uri)));
        }
        Some(lsp_types::DocumentChanges::Operations(operations)) => {
            for operation in operations {
                match operation {
                    lsp_types::DocumentChangeOperation::Edit(e) => found.push(uri::normalize(&e.text_document.uri)),
                    lsp_types::DocumentChangeOperation::Op(op) => found.push(uri::normalize(match op {
                        lsp_types::ResourceOp::Create(c) => &c.uri,
                        lsp_types::ResourceOp::Rename(r) => &r.old_uri,
                        lsp_types::ResourceOp::Delete(d) => &d.uri,
                    })),
                }
            }
        }
        None => {}
    }
    found.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    found.dedup();
    found
}

#[cfg(test)]
mod tests {
    use lsp_types::{FileOperationPattern, FileOperationPatternOptions};

    use super::*;

    fn filter(scheme: Option<&str>, glob: &str, matches: Option<FileOperationPatternKind>) -> FileOperationFilter {
        FileOperationFilter {
            scheme: scheme.map(str::to_string),
            pattern: FileOperationPattern {
                glob: glob.into(),
                matches,
                options: None,
            },
        }
    }

    #[test]
    fn a_filter_covers_by_glob_scheme_and_kind() {
        let ts = [filter(Some("file"), "**/*.{ts,tsx}", None)];
        assert!(covered(&ts, Path::new("/p/src/a.ts"), false));
        assert!(covered(&ts, Path::new("/p/src/b.tsx"), false));
        assert!(!covered(&ts, Path::new("/p/src/a.rs"), false));
        let untitled = [filter(Some("untitled"), "**/*", None)];
        assert!(
            !covered(&untitled, Path::new("/p/a.ts"), false),
            "only file URIs come from the tree"
        );
        let folders = [filter(None, "**", Some(FileOperationPatternKind::Folder))];
        assert!(covered(&folders, Path::new("/p/src"), true));
        assert!(!covered(&folders, Path::new("/p/src/a.ts"), false));
        let files_only = [filter(None, "**/*", Some(FileOperationPatternKind::File))];
        assert!(!covered(&files_only, Path::new("/p/src"), true));
        let mut loud = filter(None, "**/*.TS", None);
        assert!(!covered(std::slice::from_ref(&loud), Path::new("/p/a.ts"), false));
        loud.pattern.options = Some(FileOperationPatternOptions {
            ignore_case: Some(true),
        });
        assert!(covered(&[loud], Path::new("/p/a.ts"), false));
        assert!(!covered(&[], Path::new("/p/a.ts"), false));
    }

    #[test]
    fn the_parameter_names_only_the_covered_renames() {
        let ts = [filter(None, "**/*.ts", None)];
        let renamed = [
            Renamed {
                from: "/p/a.ts".into(),
                to: "/p/b.ts".into(),
                folder: false,
            },
            Renamed {
                from: "/p/a.rs".into(),
                to: "/p/b.rs".into(),
                folder: false,
            },
        ];
        let files = files(&ts, &renamed);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0]["oldUri"], "file:///p/a.ts");
        assert_eq!(files[0]["newUri"], "file:///p/b.ts");
    }

    #[test]
    fn the_edited_documents_of_both_shapes_are_named_once() {
        let edit: WorkspaceEdit = serde_json::from_value(json!({
            "changes": {"file:///p/a.ts": [], "file:///p/b.ts": []},
            "documentChanges": [
                {"textDocument": {"uri": "file:///p/a.ts", "version": null}, "edits": []},
                {"kind": "rename", "oldUri": "file:///p/c.ts", "newUri": "file:///p/d.ts"},
            ],
        }))
        .unwrap();
        let named: Vec<String> = edited_documents(&edit).iter().map(|u| u.as_str().to_string()).collect();
        assert_eq!(named, ["file:///p/a.ts", "file:///p/b.ts", "file:///p/c.ts"]);
    }
}
