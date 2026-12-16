//! Former command names in the user's `keybindings.json` (E377): renamed commands are carried over to their current
//! names on every load, before the entries are checked, and the file is rewritten once.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Every command id the table ever had, by the revision of the table that brought it. A new command is added under
/// a new revision; a command leaves the table only with an entry in [`RENAMED`] or [`REMOVED`].
pub const SHIPPED: &[(u32, &[&str])] = &[
    (
        1,
        &[
            "app.settings",
            "window.new",
            "window.close",
            "project.open",
            "project.quickOpen",
            "project.search",
            "file.new",
            "file.save",
            "file.saveAs",
            "edit.toggleComment",
            "edit.goToLine",
            "view.wrap",
            "view.whitespace",
            "view.inspector",
            "view.preview",
            "edit.pastePlain",
            "format.bold",
            "format.italic",
            "format.strikethrough",
            "format.code",
            "format.link",
            "format.heading1",
            "format.heading2",
            "format.heading3",
            "tab.new",
            "tab.close",
            "tab.next",
            "tab.previous",
            "sidebar.toggle",
            "panel.files",
            "panel.search",
            "panel.agents",
            "panel.git",
            "panel.tests",
            "panel.debug",
            "panel.ci",
            "panel.containers",
            "panel.leitstand",
            "order.new",
            "order.open",
            "order.board",
            "order.settings",
            "test.runAtCursor",
            "test.rerun",
            "window.nextPanel",
            "pane.splitRight",
            "pane.splitBelow",
            "pane.close",
            "pane.zoom",
            "pane.nextTab",
            "pane.previousTab",
            "terminal.new",
            "terminal.clear",
            "agent.focus",
            "plan.comment",
            "browser.focusAddress",
            "browser.reload",
            "browser.back",
            "browser.forward",
            "code.complete",
            "code.hover",
            "code.definition",
            "code.references",
            "code.symbols",
            "project.symbols",
            "code.callHierarchy",
            "code.rename",
            "code.quickFix",
            "code.format",
            "go.back",
            "go.forward",
            "code.nextProblem",
            "code.previousProblem",
            "edit.fold",
            "edit.unfold",
            "edit.foldAll",
            "edit.unfoldAll",
            "edit.addCaretAbove",
            "edit.addCaretBelow",
            "edit.addNextOccurrence",
            "dictation.toggle",
            "debug.continue",
            "debug.stepOver",
            "debug.stepInto",
            "debug.stepOut",
            "debug.stop",
            "debug.toggleBreakpoint",
            "debug.toggleBreakpoints",
        ],
    ),
    (
        2,
        &[
            "terminal.secureKeyboardEntry",
            "terminal.find",
            "terminal.findNext",
            "terminal.findPrevious",
            "terminal.previousPrompt",
            "terminal.nextPrompt",
            "terminal.selectBlock",
            "terminal.copyOutput",
            "terminal.saveOutput",
            "terminal.blockToAgent",
            "terminal.toggleBlock",
            "terminal.toggleBookmark",
            "terminal.previousBookmark",
            "terminal.nextBookmark",
            "terminal.copyFormatted",
            "terminal.copyMode",
            "terminal.inputField",
        ],
    ),
    (3, &["workspace.new", "workspace.next", "workspace.previous"]),
    (
        4,
        &["view.commandPalette", "edit.expandSelection", "edit.shrinkSelection"],
    ),
];

/// Former command ids and the ids they became.
pub const RENAMED: &[(&str, &str)] = &[];

/// Former command ids that have no successor; their entries stay in the file and are no longer reported.
pub const REMOVED: &[&str] = &[];

/// `entries` with every former name of [`RENAMED`] replaced by its current one, and whether anything changed. When the
/// file names a command under both, the current name wins and the former entry is dropped. Other keys stay as they
/// are, known or not.
pub fn migrate(entries: Map<String, Value>) -> (Map<String, Value>, bool) {
    migrate_with(entries, RENAMED)
}

fn migrate_with(mut entries: Map<String, Value>, renamed: &[(&str, &str)]) -> (Map<String, Value>, bool) {
    let mut changed = false;
    for (former, current) in renamed {
        let Some(value) = entries.remove(*former) else {
            continue;
        };
        changed = true;
        if !entries.contains_key(*current) {
            entries.insert((*current).to_string(), value);
        }
    }
    (entries, changed)
}

/// The entries of the user's file `path`, migrated; the file is rewritten atomically when a name changed. `Ok(None)`
/// without a file, `Err` with the reason when it is no JSON object or could not be rewritten, the latter with the
/// migrated entries.
pub fn read_entries(path: &Path) -> Result<Option<Map<String, Value>>, ReadError> {
    read_entries_with(path, RENAMED)
}

fn read_entries_with(path: &Path, renamed: &[(&str, &str)]) -> Result<Option<Map<String, Value>>, ReadError> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(None);
    };
    let entries = serde_json::from_str::<Map<String, Value>>(&text).map_err(|source| ReadError::NoObject {
        path: path.to_path_buf(),
        source,
    })?;
    let (entries, changed) = migrate_with(entries, renamed);
    if changed && let Err(source) = write_atomically(path, &entries) {
        return Err(ReadError::NotRewritten {
            path: path.to_path_buf(),
            source,
            entries,
        });
    }
    Ok(Some(entries))
}

/// Why the user's `keybindings.json` could not be read or its migration not kept.
#[derive(Debug)]
pub enum ReadError {
    /// The file is no JSON object.
    NoObject { path: PathBuf, source: serde_json::Error },
    /// The migrated entries could not be written back; they hold for this time all the same.
    NotRewritten {
        path: PathBuf,
        source: io::Error,
        entries: Map<String, Value>,
    },
}

impl ReadError {
    /// The entries to use despite the error: the migrated ones of a file that could not be rewritten.
    pub fn migrated(self) -> Option<Map<String, Value>> {
        match self {
            Self::NoObject { .. } => None,
            Self::NotRewritten { entries, .. } => Some(entries),
        }
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoObject { path, source } => write!(f, "{}: {source}", path.display()),
            Self::NotRewritten { path, source, .. } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoObject { source, .. } => Some(source),
            Self::NotRewritten { source, .. } => Some(source),
        }
    }
}

/// Writes `entries` beside the file `path` leads to and renames it into place, so a reader sees the old file or the
/// new one; a link to the file stays a link, and the file keeps its permissions.
fn write_atomically(path: &Path, entries: &Map<String, Value>) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(entries).map_err(io::Error::other)?;
    bytes.push(b'\n');
    let target = fs::canonicalize(path)?;
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let scratch = target.with_file_name(format!(".{name}.{}", std::process::id()));
    let permissions = fs::metadata(&target)?.permissions();
    let written = fs::File::create(&scratch).and_then(|mut file| {
        file.write_all(&bytes)?;
        file.set_permissions(permissions)?;
        file.sync_all()
    });
    match written.and_then(|()| fs::rename(&scratch, &target)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&scratch);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests;
