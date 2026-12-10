//! A workspace's folders and files for the iPhone, inside the project and without secrets (E255), and a new file it
//! asks for (E258). For a remote workspace they come from its copy on this Mac, which is only read.

use std::path::{Path, PathBuf};

use ide_companion::{Detail, Entry, FileText, Listing, MAX_FILE_BYTES, is_secret_file, relative_path};
use ide_core::explain::Explained;
use ide_core::small_file::Links;
use ide_project::{Kind, Tree, TreeOptions};
use splat_i18n::t;

use super::answer::{Answer, Off};
use super::commands::{find_controller, no_workspace, not_trusted};
use super::diff::secret_reason;
use super::git::outside;
use crate::context::AppContext;

/// The project folder of workspace `workspace` and the path the iPhone named in it, made safe.
fn place(cx: &AppContext, prefix: &str, workspace: &str, path: &str) -> Result<(PathBuf, String), Explained> {
    let path = relative_path(path).ok_or_else(|| Explained(outside()))?;
    let controller = find_controller(cx, prefix, workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
    let root = controller
        .project_root()
        .ok_or_else(|| Explained(no_workspace().to_owned()))?;
    Ok((root, path))
}

/// `path` below `root` with links resolved, `None` when it leads out of the project folder, as through a link.
fn inside(root: &Path, path: &str) -> Option<(PathBuf, PathBuf)> {
    let root = root.canonicalize().ok()?;
    if path.is_empty() {
        return Some((root.clone(), root));
    }
    let full = root.join(path).canonicalize().ok()?;
    ide_project::files_panel::is_inside(&full, &root).then_some((root, full))
}

/// The entries of `dir` as the Files panel lists them, without what `.gitignore` excludes; folders first, by name.
fn listed(root: &Path, dir: &Path) -> std::io::Result<Vec<ide_project::Entry>> {
    let mut tree = Tree::new(root, TreeOptions { show_ignored: false })?;
    Ok(tree.expand(dir)?.to_vec())
}

/// `entries` as the iPhone lists them: folders first, each group by name.
fn entries_of(entries: &[ide_project::Entry]) -> Vec<Entry> {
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

pub(super) fn folder(cx: &AppContext, prefix: &str, workspace: &str, path: &str, answer: Answer) {
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(cx, Err(why)),
    };
    answer.detail_after(cx, Off::Lane(&ide_core::lane::DISK), move || {
        let (root, dir) = inside(&root, &path).ok_or_else(|| Explained(outside()))?;
        let entries = listed(&root, &dir).map_err(|e| Explained(e.to_string()))?;
        let entries = entries_of(&entries);
        let reason = entries.is_empty().then(|| t("Der Ordner ist leer.").to_owned());
        Ok(Detail::Folder(Listing { path, entries, reason }))
    });
}

pub(super) fn file(cx: &AppContext, prefix: &str, workspace: &str, path: &str, answer: Answer) {
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(cx, Err(why)),
    };
    answer.detail_after(cx, Off::Lane(&ide_core::lane::DISK), move || {
        Ok(Detail::File(read(&root, &path)?))
    });
}

/// Creates file `path` of workspace `workspace` with `text`, in a folder the user trusts and never over a file.
pub(super) fn create(cx: &AppContext, prefix: &str, workspace: &str, path: &str, text: &str, answer: Answer) {
    let Some(controller) = find_controller(cx, prefix, workspace) else {
        return answer.refuse(cx, no_workspace());
    };
    if !controller.is_trusted() {
        return answer.refuse(cx, not_trusted());
    }
    if crate::window::remote_of(&controller).is_some() {
        return answer.refuse(
            cx,
            t("In einem entfernten Arbeitsbereich legt das iPhone keine Dateien an."),
        );
    }
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(cx, Err(why)),
    };
    if text.len() > MAX_FILE_BYTES {
        return answer.refuse(cx, t("Der Text ist zu lang für eine Datei vom iPhone."));
    }
    let bytes = text.as_bytes().to_vec();
    answer.after(
        cx,
        Off::Lane(&ide_core::lane::DISK),
        move || write_new(&root, &path, &bytes),
        |cx, written, answer| answer.done(cx, written),
    );
}

/// Writes `bytes` as the new file `path` of the project at `root`, or says why not.
fn write_new(root: &Path, path: &str, bytes: &[u8]) -> Result<(), Explained> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    if name.is_empty() {
        return Err(Explained(t("Die Datei braucht einen Namen.").to_owned()));
    }
    if is_secret_file(path) {
        return Err(Explained(
            t("Dateien für Schlüssel und Zugangsdaten legt das iPhone nicht an.").to_owned(),
        ));
    }
    let (_, folder) = inside(root, folder).ok_or_else(|| Explained(outside()))?;
    match ide_core::atomic_write::create(&folder.join(name), bytes) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(Explained(t("Eine Datei dieses Namens gibt es schon.").to_owned()))
        }
        Err(error) => Err(Explained(error.to_string())),
    }
}

/// The text of file `path` of the project at `root`, or why there is none.
fn read(root: &Path, path: &str) -> Result<FileText, Explained> {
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
    let parent = full.parent().ok_or_else(|| Explained(outside()))?;
    // Only what the Files panel lists is handed out, which leaves out what `.gitignore` excludes.
    let shown = listed(&root, parent)
        .map_err(|e| Explained(e.to_string()))?
        .iter()
        .any(|e| e.path == full && e.kind == Kind::File);
    if !shown {
        return Ok(without(
            t("Die Datei ist ausgeschlossen und bleibt auf dem Mac.").to_owned(),
        ));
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
    Ok(FileText {
        path: path.to_owned(),
        text: lines.join("\n"),
        truncated: false,
        reason: None,
    })
}

/// `bytes` as text, `None` for a binary file: one with a NUL byte or not UTF-8.
fn text_of(bytes: &[u8]) -> Option<&str> {
    if bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_text_without_nul_bytes_in_utf8() {
        assert_eq!(text_of(b"fn main() {}\n"), Some("fn main() {}\n"));
        assert_eq!(text_of(b"a\0b"), None);
        assert_eq!(text_of(&[0xff, 0xfe]), None);
    }

    #[test]
    fn paths_and_links_stay_inside_the_project() {
        let scratch = std::env::temp_dir().join(format!("companion-files-{}", std::process::id()));
        let root = scratch.join("project");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(scratch.join("secret.txt"), "outside").unwrap();
        std::os::unix::fs::symlink(scratch.join("secret.txt"), root.join("link.txt")).unwrap();
        assert!(inside(&root, "src/main.rs").is_some());
        assert!(inside(&root, "").is_some());
        assert!(inside(&root, "link.txt").is_none());
        assert!(inside(&root, "missing.rs").is_none());
        let text = read(&root, "src/main.rs").unwrap();
        assert_eq!(text.text, "fn main() {}\n");
        assert!(read(&root, "link.txt").is_err());
        std::fs::write(root.join(".env"), "KEY=1").unwrap();
        assert!(read(&root, ".env").unwrap().reason.is_some());
        let entries = entries_of(&listed(&root.canonicalize().unwrap(), &root.canonicalize().unwrap()).unwrap());
        assert_eq!(entries[0].name, "src");
        assert!(entries[0].folder);
        write_new(&root, "src/new.md", b"# New\n").unwrap();
        assert_eq!(std::fs::read(root.join("src/new.md")).unwrap(), b"# New\n");
        assert!(write_new(&root, "src/new.md", b"again").is_err());
        assert!(write_new(&root, "missing/new.md", b"x").is_err());
        assert!(write_new(&root, ".env.local", b"KEY=1").is_err());
        std::fs::create_dir_all(scratch.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(scratch.join("elsewhere"), root.join("out")).unwrap();
        assert!(write_new(&root, "out/escape.md", b"x").is_err());
        assert!(!scratch.join("elsewhere/escape.md").exists());
        std::fs::remove_dir_all(scratch).unwrap();
    }
}
