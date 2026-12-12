//! A workspace's folders and files for the iPhone, inside the project and without secrets (E255), a new file it asks
//! for (E258) and a changed one (E263), in the project folder the caller found: the app in its workspace or a remote
//! workspace's copy, the server in the folder on its own machine (stage 6d).

use std::path::{Path, PathBuf};

use ide_companion::{Detail, Entry, FilePreview, FileText, Listing, MAX_FILE_BYTES, MAX_PREVIEW_BYTES, is_secret_file};
use ide_core::explain::Explained;
use ide_core::small_file::Links;
use ide_project::{Kind, Tree, TreeOptions};
use splat_i18n::t;

use crate::diff::secret_reason;
use crate::git::Here;

/// Why a path from the iPhone was refused.
pub fn outside() -> String {
    t("Der Pfad liegt außerhalb des Projekts.").to_owned()
}

/// Whether `path` lies in a `.git` folder, which the iPhone neither reads nor writes, as its hooks and config run code.
pub fn in_git(path: &Path) -> bool {
    path.components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
}

/// `path` below `root` with links resolved, `None` when it leads out of the project folder, as through a link, or
/// into its `.git` folder.
pub fn inside(root: &Path, path: &str) -> Option<(PathBuf, PathBuf)> {
    let root = root.canonicalize().ok()?;
    if path.is_empty() {
        return Some((root.clone(), root));
    }
    let full = root.join(path).canonicalize().ok()?;
    let within =
        ide_project::files_panel::is_inside(&full, &root) && full.strip_prefix(&root).is_ok_and(|rest| !in_git(rest));
    within.then_some((root, full))
}

/// Whether file `path`, or the file `full` below `root` it leads to, holds keys by its name or folder.
pub fn secret(path: &str, root: &Path, full: &Path) -> bool {
    is_secret_file(path)
        || full
            .strip_prefix(root)
            .is_ok_and(|rest| is_secret_file(&rest.to_string_lossy()))
}

/// The entries of `dir` as the Files panel lists them, without what `.gitignore` excludes; folders first, by name.
pub fn listed(root: &Path, dir: &Path) -> std::io::Result<Vec<ide_project::Entry>> {
    let mut tree = Tree::new(root, TreeOptions { show_ignored: false })?;
    Ok(tree.expand(dir)?.to_vec())
}

/// `entries` as the iPhone lists them: folders first, each group by name.
pub fn entries_of(entries: &[ide_project::Entry]) -> Vec<Entry> {
    let mut out: Vec<Entry> = entries
        .iter()
        .filter(|e| e.kind != Kind::Other)
        .map(|e| Entry {
            name: e.name.clone(),
            folder: e.kind == Kind::Dir,
            size: (e.kind == Kind::File).then(|| e.size()),
        })
        .collect();
    out.sort_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// The entries of folder `path` of the project at `root`; blocks.
pub fn listing(root: &Path, path: String) -> Result<Detail, Explained> {
    let (root, dir) = inside(root, &path).ok_or_else(|| Explained(outside()))?;
    let entries = listed(&root, &dir).map_err(|e| Explained(e.to_string()))?;
    let entries = entries_of(&entries);
    let reason = entries.is_empty().then(|| t("Der Ordner ist leer.").to_owned());
    Ok(Detail::Folder(Listing { path, entries, reason }))
}

/// The text of file `path` of the project at `root`, with the revision a save names only when it is `writable`; blocks.
pub fn file_text(root: &Path, path: &str, writable: bool, here: Here) -> Result<Detail, Explained> {
    let mut text = read(root, path, here)?;
    if !writable {
        text.revision = None;
    }
    Ok(Detail::File(text))
}

/// Writes `bytes` over file `path` of the project at `root` if it still has the content `revision` names, keeping
/// its permissions, such as a script's executable bit.
pub fn write_over(root: &Path, path: &str, bytes: &[u8], revision: &str, here: Here) -> Result<(), Explained> {
    let current = read(root, path, here)?;
    if current.revision.as_deref() != Some(revision) {
        return Err(Explained(here.file_changed().to_owned()));
    }
    let (_, full) = inside(root, path).ok_or_else(|| Explained(outside()))?;
    ide_core::atomic_write::write_keeping_permissions(&full, bytes).map_err(|e| Explained(e.to_string()))
}

/// The fingerprint of a file's content, FNV-1a over its bytes with their length.
pub fn revision_of(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{}-{hash:016x}", bytes.len())
}

/// Writes `bytes` as the new file `path` of the project at `root`, or says why not.
pub fn write_new(root: &Path, path: &str, bytes: &[u8], here: Here) -> Result<(), Explained> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    if name.is_empty() {
        return Err(Explained(t("Die Datei braucht einen Namen.").to_owned()));
    }
    if is_secret_file(path) {
        return Err(Explained(
            t("Dateien für Schlüssel und Zugangsdaten legt das iPhone nicht an.").to_owned(),
        ));
    }
    let (root, folder) = inside(root, folder).ok_or_else(|| Explained(outside()))?;
    if secret(path, &root, &folder.join(name)) {
        return Err(Explained(
            t("Dateien für Schlüssel und Zugangsdaten legt das iPhone nicht an.").to_owned(),
        ));
    }
    if !listed_folder(&root, &folder)? {
        return Err(Explained(excluded(here)));
    }
    match ide_core::atomic_write::create(&folder.join(name), bytes) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(Explained(t("Eine Datei dieses Namens gibt es schon.").to_owned()))
        }
        Err(error) => Err(Explained(error.to_string())),
    }
}

/// The text of file `path` of the project at `root`, or why there is none.
pub fn read(root: &Path, path: &str, here: Here) -> Result<FileText, Explained> {
    let without = |reason: String| FileText {
        path: path.to_owned(),
        reason: Some(reason),
        ..FileText::default()
    };
    if path.is_empty() {
        return Err(Explained(outside()));
    }
    if is_secret_file(path) {
        return Ok(without(secret_reason()));
    }
    let (root, full) = inside(root, path).ok_or_else(|| Explained(outside()))?;
    if secret(path, &root, &full) {
        return Ok(without(secret_reason()));
    }
    if shown(&root, &full)?.is_none() {
        return Ok(without(excluded(here)));
    }
    let limit = u64::try_from(MAX_FILE_BYTES).unwrap_or(u64::MAX);
    let bytes = match ide_core::small_file::read(&full, limit, Links::Follow) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::FileTooLarge => {
            return Ok(without(t("Die Datei ist zu groß für das iPhone.").to_owned()));
        }
        Err(error) => return Err(Explained(error.to_string())),
    };
    let Some(text) = text_of(&bytes) else {
        return Ok(without(t("Die Datei ist binär.").to_owned()));
    };
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    ide_core::redact::redact_lines(&mut lines);
    let shown = lines.join("\n");
    // Masked text written back would replace the secrets with the mask.
    let revision = (shown == text).then(|| revision_of(&bytes));
    Ok(FileText {
        path: path.to_owned(),
        text: shown,
        truncated: false,
        reason: None,
        revision,
    })
}

/// File `full` of the project at `root` as the Files panel lists it, `None` for one it leaves out, as `.gitignore`
/// excludes it; only what it lists is handed out.
pub fn shown(root: &Path, full: &Path) -> Result<Option<ide_project::Entry>, Explained> {
    let parent = full.parent().ok_or_else(|| Explained(outside()))?;
    let entries = listed(root, parent).map_err(|e| Explained(e.to_string()))?;
    Ok(entries.into_iter().find(|e| e.path == full && e.kind == Kind::File))
}

/// Whether folder `dir` of the project at `root` and each folder above it are ones the Files panel lists.
pub fn listed_folder(root: &Path, dir: &Path) -> Result<bool, Explained> {
    let mut dir = dir;
    while dir != root {
        let parent = dir.parent().ok_or_else(|| Explained(outside()))?;
        let entries = listed(root, parent).map_err(|e| Explained(e.to_string()))?;
        if !entries.iter().any(|e| e.path == dir && e.kind == Kind::Dir) {
            return Ok(false);
        }
        dir = parent;
    }
    Ok(true)
}

pub fn excluded(here: Here) -> String {
    match here {
        Here::Mac => t("Die Datei ist ausgeschlossen und bleibt auf dem Mac."),
        Here::Server => t("Die Datei ist ausgeschlossen und bleibt auf dem Server."),
    }
    .to_owned()
}

/// The preview of file `path` of the project at `root` and the file to send with it, or why it goes without (E264).
pub fn prepared(root: &Path, path: &str, here: Here) -> Result<(FilePreview, Option<PathBuf>), Explained> {
    let without = |size: u64, reason: String| {
        let preview = FilePreview {
            path: path.to_owned(),
            size,
            reason: Some(reason),
            local: None,
        };
        Ok((preview, None))
    };
    if path.is_empty() {
        return Err(Explained(outside()));
    }
    if is_secret_file(path) {
        return without(0, secret_reason());
    }
    let (root, full) = inside(root, path).ok_or_else(|| Explained(outside()))?;
    if secret(path, &root, &full) {
        return without(0, secret_reason());
    }
    let Some(entry) = shown(&root, &full)? else {
        return without(0, excluded(here));
    };
    let size = entry.size();
    if size > MAX_PREVIEW_BYTES {
        return without(
            size,
            match here {
                Here::Mac => t("Die Datei ist größer als 20 MB und bleibt auf dem Mac."),
                Here::Server => t("Die Datei ist größer als 20 MB und bleibt auf dem Server."),
            }
            .to_owned(),
        );
    }
    let preview = FilePreview {
        path: path.to_owned(),
        size,
        reason: None,
        local: None,
    };
    Ok((preview, Some(full)))
}

/// `bytes` as text, `None` for a binary file: one with a NUL byte or not UTF-8.
pub fn text_of(bytes: &[u8]) -> Option<&str> {
    if bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests;
