//! A workspace's folders and files for the iPhone, inside the project and without secrets (E255), a new file it asks
//! for (E258) and a changed one (E263). For a remote workspace they come from its copy on this Mac, which is only read.

use std::path::{Path, PathBuf};

use ide_companion::{
    Detail, Entry, FilePreview, FileText, Listing, MAX_FILE_BYTES, MAX_PREVIEW_BYTES, is_secret_file, relative_path,
};
use ide_core::explain::Explained;
use ide_core::small_file::Links;
use ide_project::{Kind, Tree, TreeOptions};
use splat_i18n::t;

use super::answer::{Answer, Off};
use super::commands::{find_workspace, no_workspace, not_trusted};
use super::diff::secret_reason;
use super::git::outside;
use crate::State;
use ide_ui_common::workspace_host::Trust;

/// The project folder of workspace `workspace` and the path the iPhone named in it, made safe.
fn place(cx: &State, prefix: &str, workspace: &str, path: &str) -> Result<(PathBuf, String), Explained> {
    let path = relative_path(path)
        .filter(|path| !in_git(Path::new(path)))
        .ok_or_else(|| Explained(outside()))?;
    let workspace = find_workspace(cx, prefix, workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
    let root = workspace
        .project_root()
        .ok_or_else(|| Explained(no_workspace().to_owned()))?;
    Ok((root, path))
}

/// Whether `path` lies in a `.git` folder, which the iPhone neither reads nor writes, as its hooks and config run code.
pub(super) fn in_git(path: &Path) -> bool {
    path.components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
}

/// `path` below `root` with links resolved, `None` when it leads out of the project folder, as through a link, or
/// into its `.git` folder.
fn inside(root: &Path, path: &str) -> Option<(PathBuf, PathBuf)> {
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
fn secret(path: &str, root: &Path, full: &Path) -> bool {
    is_secret_file(path)
        || full
            .strip_prefix(root)
            .is_ok_and(|rest| is_secret_file(&rest.to_string_lossy()))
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

pub(super) fn folder(cx: &State, prefix: &str, workspace: &str, path: &str, answer: Answer) {
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Lane(&ide_core::lane::DISK), move || listing(&root, path));
}

/// The entries of folder `path` of the project at `root`; blocks.
fn listing(root: &Path, path: String) -> Result<Detail, Explained> {
    let (root, dir) = inside(root, &path).ok_or_else(|| Explained(outside()))?;
    let entries = listed(&root, &dir).map_err(|e| Explained(e.to_string()))?;
    let entries = entries_of(&entries);
    let reason = entries.is_empty().then(|| t("Der Ordner ist leer.").to_owned());
    Ok(Detail::Folder(Listing { path, entries, reason }))
}

pub(super) fn file(cx: &State, prefix: &str, workspace: &str, path: &str, answer: Answer) {
    let writable = writable(cx, prefix, workspace).is_ok();
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Lane(&ide_core::lane::DISK), move || {
        file_text(&root, &path, writable)
    });
}

/// The text of file `path` of the project at `root`, with the revision a save names only when it is `writable`; blocks.
fn file_text(root: &Path, path: &str, writable: bool) -> Result<Detail, Explained> {
    let mut text = read(root, path)?;
    if !writable {
        text.revision = None;
    }
    Ok(Detail::File(text))
}

/// Why the iPhone may not write into workspace `workspace`: one the user does not trust, or a remote one, whose copy
/// only `ide-mirror` writes (E207).
fn writable(cx: &State, prefix: &str, workspace: &str) -> Result<(), &'static str> {
    let workspace = find_workspace(cx, prefix, workspace).ok_or_else(no_workspace)?;
    if !workspace.is_trusted() {
        return Err(not_trusted());
    }
    if crate::host().remote(workspace).is_some() {
        return Err(t(
            "In einem entfernten Arbeitsbereich schreibt das iPhone keine Dateien.",
        ));
    }
    Ok(())
}

/// Creates file `path` of workspace `workspace` with `text`, in a folder the user trusts and never over a file.
pub(super) fn create(cx: &State, prefix: &str, workspace: &str, path: &str, text: &str, answer: Answer) {
    if let Err(why) = writable(cx, prefix, workspace) {
        return answer.refuse(why);
    }
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(Err(why)),
    };
    if text.len() > MAX_FILE_BYTES {
        return answer.refuse(t("Der Text ist zu lang für eine Datei vom iPhone."));
    }
    let bytes = text.as_bytes().to_vec();
    answer.after(
        Off::Lane(&ide_core::lane::DISK),
        move || write_new(&root, &path, &bytes),
        |_, written, answer| answer.done(written),
    );
}

/// Replaces the text of file `path` of workspace `workspace` with `text`, when it still has the content `revision`
/// names and no editor on this Mac holds unsaved changes of it.
pub(super) fn save(
    cx: &State,
    prefix: &str,
    workspace: &str,
    path: &str,
    (text, revision): (&str, &str),
    answer: Answer,
) {
    if let Err(why) = writable(cx, prefix, workspace) {
        return answer.refuse(why);
    }
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(Err(why)),
    };
    if text.len() > MAX_FILE_BYTES {
        return answer.refuse(t("Der Text ist zu lang für eine Datei vom iPhone."));
    }
    let file = root.join(&path);
    let same = |p: &Path| p == file || p.canonicalize().ok() == file.canonicalize().ok();
    if crate::host().unsaved_below(&root).iter().any(|p| same(p)) {
        return answer.refuse(t("Die Datei ist auf dem Mac mit ungesicherten Änderungen geöffnet."));
    }
    let bytes = text.as_bytes().to_vec();
    let revision = revision.to_owned();
    answer.after(
        Off::Lane(&ide_core::lane::DISK),
        move || write_over(&root, &path, &bytes, &revision),
        |_, written, answer| answer.done(written),
    );
}

/// Writes `bytes` over file `path` of the project at `root` if it still has the content `revision` names, keeping
/// its permissions, such as a script's executable bit.
fn write_over(root: &Path, path: &str, bytes: &[u8], revision: &str) -> Result<(), Explained> {
    let current = read(root, path)?;
    if current.revision.as_deref() != Some(revision) {
        return Err(Explained(
            t("Die Datei hat sich auf dem Mac geändert. Lade sie neu und ändere sie dann.").to_owned(),
        ));
    }
    let (_, full) = inside(root, path).ok_or_else(|| Explained(outside()))?;
    ide_core::atomic_write::write_keeping_permissions(&full, bytes).map_err(|e| Explained(e.to_string()))
}

/// The fingerprint of a file's content, FNV-1a over its bytes with their length.
fn revision_of(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{}-{hash:016x}", bytes.len())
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
    let (root, folder) = inside(root, folder).ok_or_else(|| Explained(outside()))?;
    if secret(path, &root, &folder.join(name)) {
        return Err(Explained(
            t("Dateien für Schlüssel und Zugangsdaten legt das iPhone nicht an.").to_owned(),
        ));
    }
    if !listed_folder(&root, &folder)? {
        return Err(Explained(excluded()));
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
    if secret(path, &root, &full) {
        return Ok(without(secret_reason()));
    }
    if shown(&root, &full)?.is_none() {
        return Ok(without(excluded()));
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
fn shown(root: &Path, full: &Path) -> Result<Option<ide_project::Entry>, Explained> {
    let parent = full.parent().ok_or_else(|| Explained(outside()))?;
    let entries = listed(root, parent).map_err(|e| Explained(e.to_string()))?;
    Ok(entries.into_iter().find(|e| e.path == full && e.kind == Kind::File))
}

/// Whether folder `dir` of the project at `root` and each folder above it are ones the Files panel lists.
fn listed_folder(root: &Path, dir: &Path) -> Result<bool, Explained> {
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

fn excluded() -> String {
    t("Die Datei ist ausgeschlossen und bleibt auf dem Mac.").to_owned()
}

pub(super) fn preview(cx: &State, prefix: &str, workspace: &str, path: &str, answer: Answer) {
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(Err(why)),
    };
    answer.preview_after(move || {
        let (preview, file) = prepared(&root, &path)?;
        Ok((Detail::Preview(preview), file))
    });
}

/// The preview of file `path` of the project at `root` and the file to send with it, or why it goes without (E264).
fn prepared(root: &Path, path: &str) -> Result<(FilePreview, Option<PathBuf>), Explained> {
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
        return without(0, excluded());
    };
    let size = entry.size();
    if size > MAX_PREVIEW_BYTES {
        return without(
            size,
            t("Die Datei ist größer als 20 MB und bleibt auf dem Mac.").to_owned(),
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
        let revision = read(&root, "src/new.md").unwrap().revision.unwrap();
        assert!(write_over(&root, "src/new.md", b"# Changed\n", "0-0").is_err());
        write_over(&root, "src/new.md", b"# Changed\n", &revision).unwrap();
        assert_eq!(std::fs::read(root.join("src/new.md")).unwrap(), b"# Changed\n");
        assert!(
            write_over(&root, "src/new.md", b"# Again\n", &revision).is_err(),
            "the file changed since"
        );
        std::fs::write(
            root.join("keys.txt"),
            "token = ghp_abcdefghijklmnopqrstuvwxyz0123456789\n",
        )
        .unwrap();
        assert_eq!(
            read(&root, "keys.txt").unwrap().revision,
            None,
            "masked text is never written back"
        );
        std::fs::create_dir_all(scratch.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(scratch.join("elsewhere"), root.join("out")).unwrap();
        assert!(write_new(&root, "out/escape.md", b"x").is_err());
        assert!(!scratch.join("elsewhere/escape.md").exists());
        std::fs::write(root.join("shot.png"), [0x89, b'P', b'N', b'G', 0]).unwrap();
        let (preview, file) = prepared(&root, "shot.png").unwrap();
        assert_eq!((preview.size, preview.reason), (5, None));
        assert_eq!(file, Some(root.canonicalize().unwrap().join("shot.png")));
        let (secret, file) = prepared(&root, ".env").unwrap();
        assert!(secret.reason.is_some() && file.is_none());
        assert!(prepared(&root, "link.txt").is_err());
        std::fs::remove_dir_all(scratch).unwrap();
    }

    #[test]
    fn the_git_folder_links_to_keys_and_unlisted_folders_stay_closed() {
        let scratch = std::env::temp_dir().join(format!("companion-git-{}", std::process::id()));
        let root = scratch.join("project");
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(root.join(".git/config"), "[core]\n").unwrap();
        std::fs::write(root.join(".env"), "KEY=1").unwrap();
        std::os::unix::fs::symlink(root.join(".env"), root.join("notes.txt")).unwrap();
        std::os::unix::fs::symlink(root.join(".git/config"), root.join("config.txt")).unwrap();
        assert!(in_git(Path::new(".git/hooks/pre-commit")) && in_git(Path::new("sub/.GIT/config")));
        assert!(!in_git(Path::new(".github/workflows/ci.yml")) && !in_git(Path::new(".gitignore")));
        assert!(inside(&root, ".git/config").is_none());
        assert!(inside(&root, ".git").is_none());
        assert!(read(&root, "config.txt").is_err());
        assert!(write_new(&root, ".git/hooks/pre-commit", b"#!/bin/sh\n").is_err());
        assert!(!root.join(".git/hooks/pre-commit").exists());
        assert!(write_new(&root, "target/debug/x.md", b"x").is_err());
        write_new(&root, "docs/x.md", b"x").unwrap();
        assert!(read(&root, "notes.txt").unwrap().reason.is_some());
        let (preview, file) = prepared(&root, "notes.txt").unwrap();
        assert!(preview.reason.is_some() && file.is_none());
        std::fs::remove_dir_all(scratch).unwrap();
    }

    #[test]
    fn a_folder_lists_its_entries_folders_first_and_says_when_it_is_empty() {
        let root = crate::testing::scratch("files-listing");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::write(root.join("B.md"), "b").unwrap();
        std::fs::write(root.join("a.txt"), "aa").unwrap();
        let Detail::Folder(top) = listing(&root, String::new()).unwrap() else {
            panic!("a listing")
        };
        let names: Vec<(&str, bool, Option<u64>)> = (top.entries.iter())
            .map(|e| (e.name.as_str(), e.folder, e.size))
            .collect();
        assert_eq!(
            names,
            [
                ("empty", true, None),
                ("src", true, None),
                ("a.txt", false, Some(2)),
                ("B.md", false, Some(1))
            ]
        );
        assert_eq!((top.path.as_str(), top.reason), ("", None));
        let Detail::Folder(empty) = listing(&root, "empty".into()).unwrap() else {
            panic!("a listing")
        };
        assert!(empty.entries.is_empty() && empty.reason.is_some());
        assert_eq!(listing(&root, "missing".into()), Err(Explained(outside())));
    }

    #[test]
    fn a_file_names_its_revision_only_where_the_iphone_may_save_it() {
        let root = crate::testing::scratch("files-text");
        std::fs::write(root.join("a.txt"), "text\n").unwrap();
        let Detail::File(writable) = file_text(&root, "a.txt", true).unwrap() else {
            panic!("a file")
        };
        assert_eq!(writable.text, "text\n");
        assert_eq!(writable.revision, Some(revision_of(b"text\n")));
        let Detail::File(read_only) = file_text(&root, "a.txt", false).unwrap() else {
            panic!("a file")
        };
        assert_eq!((read_only.text, read_only.revision), ("text\n".to_owned(), None));
        assert!(file_text(&root, "", true).is_err());
        std::fs::write(root.join("blob.bin"), [1, 0, 2]).unwrap();
        let Detail::File(binary) = file_text(&root, "blob.bin", true).unwrap() else {
            panic!("a file")
        };
        assert!(binary.text.is_empty() && binary.reason.is_some());
    }

    #[test]
    fn a_revision_changes_with_the_content_and_its_length() {
        assert_eq!(revision_of(b""), "0-cbf29ce484222325");
        assert_ne!(revision_of(b"a"), revision_of(b"b"));
        assert!(revision_of(b"abc").starts_with("3-"));
    }

    #[test]
    fn the_iphone_writes_only_into_a_trusted_local_workspace() {
        use crate::testing::{Room, id_of, stage};
        let root = crate::testing::scratch("files-writable");
        let stage = stage(vec![
            Room::new(1, Some(&root)),
            Room::new(2, Some(&root)).untrusted(),
            Room::new(3, Some(&root)).remote(),
        ]);
        let (cx, _) = stage.linked("mac");
        let writable = |room: u64| writable(&cx, "mac", &id_of(&cx, "mac", room));
        assert_eq!(writable(1), Ok(()));
        assert_eq!(writable(2), Err(not_trusted()));
        assert!(writable(3).is_err());
        assert_eq!(writable(4), Err(no_workspace()));
        assert_eq!(
            place(&cx, "mac", &id_of(&cx, "mac", 1), "src/a.rs"),
            Ok((root.clone(), "src/a.rs".to_owned()))
        );
        assert_eq!(
            place(&cx, "mac", &id_of(&cx, "mac", 1), ".git/config"),
            Err(Explained(outside()))
        );
        assert_eq!(
            place(&cx, "mac", "mac-missing", "a.txt"),
            Err(Explained(no_workspace().to_owned()))
        );
    }

    #[test]
    fn commands_on_files_are_refused_before_they_touch_the_disk() {
        use crate::testing::{Room, answer, id_of, stage};
        use ide_companion::Forwarded;
        let root = crate::testing::scratch("files-refused");
        std::fs::write(root.join("open.txt"), "x").unwrap();
        let stage = stage(vec![
            Room::new(1, Some(&root)).unsaved(&root.join("open.txt")),
            Room::new(2, Some(&root)).untrusted(),
        ]);
        let (cx, _) = stage.linked("mac");
        let (trusted, untrusted) = (id_of(&cx, "mac", 1), id_of(&cx, "mac", 2));
        let long = "x".repeat(MAX_FILE_BYTES + 1);
        let refusal = |run: &dyn Fn(Answer)| {
            let (sent, got) = answer();
            run(sent);
            got.try_recv().ok()
        };
        let refused = |why: &str| Some(Forwarded::refused(why));
        let gone = refused(no_workspace());
        assert_eq!(refusal(&|a| folder(&cx, "mac", "mac-missing", "", a)), gone);
        assert_eq!(refusal(&|a| file(&cx, "mac", "mac-missing", "a.txt", a)), gone);
        assert_eq!(refusal(&|a| preview(&cx, "mac", "mac-missing", "a.png", a)), gone);
        let outside = refused(&outside());
        assert_eq!(refusal(&|a| folder(&cx, "mac", &trusted, "../", a)), outside);
        assert_eq!(refusal(&|a| file(&cx, "mac", &trusted, ".git/config", a)), outside);
        assert_eq!(refusal(&|a| preview(&cx, "mac", &trusted, "../a.png", a)), outside);
        assert_eq!(
            refusal(&|a| create(&cx, "mac", &untrusted, "b.txt", "b", a)),
            refused(not_trusted())
        );
        assert_eq!(refusal(&|a| create(&cx, "mac", &trusted, "../b.txt", "b", a)), outside);
        let too_long = refused(t("Der Text ist zu lang für eine Datei vom iPhone."));
        assert_eq!(refusal(&|a| create(&cx, "mac", &trusted, "b.txt", &long, a)), too_long);
        let saved = |path: &str, text: &str| refusal(&|a| save(&cx, "mac", &trusted, path, (text, "0-0"), a));
        assert_eq!(
            refusal(&|a| save(&cx, "mac", &untrusted, "open.txt", ("y", "0-0"), a)),
            refused(not_trusted())
        );
        assert_eq!(saved("../open.txt", "y"), outside);
        assert_eq!(saved("open.txt", &long), too_long);
        assert_eq!(
            saved("open.txt", "y"),
            refused(t("Die Datei ist auf dem Mac mit ungesicherten Änderungen geöffnet."))
        );
        assert_eq!(std::fs::read(root.join("open.txt")).unwrap(), b"x");
    }
}
