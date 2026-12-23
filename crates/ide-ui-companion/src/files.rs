//! A workspace's folders and files for the iPhone, inside the project and without secrets (E255), a new file it asks
//! for (E258) and a changed one (E263). For a remote workspace they come from its copy on this Mac, which is only read.

use std::path::{Path, PathBuf};

pub(super) use ide_agent_host::files::in_git;
use ide_agent_host::files::{file_text, listing, prepared, write_new, write_over};
use ide_agent_host::git::Here;
use ide_companion::{Detail, MAX_FILE_BYTES, relative_path};
use ide_core::explain::Explained;
use splat_i18n::t;

use super::answer::{Answer, Off};
use super::commands::{find_workspace, no_workspace, not_trusted};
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

pub(super) fn folder(cx: &State, prefix: &str, workspace: &str, path: &str, answer: Answer) {
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Lane(&ide_core::lane::READS), move || listing(&root, path));
}

pub(super) fn file(cx: &State, prefix: &str, workspace: &str, path: &str, answer: Answer) {
    let writable = writable(cx, prefix, workspace).is_ok();
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Lane(&ide_core::lane::READS), move || {
        file_text(&root, &path, writable, Here::Mac)
    });
}

/// Why the iPhone may not write into workspace `workspace`: one the user does not trust, or a remote one, whose copy
/// only `ide-mirror` writes (E207).
fn writable(cx: &State, prefix: &str, workspace: &str) -> Result<(), &'static str> {
    let workspace = find_workspace(cx, prefix, workspace).ok_or_else(no_workspace)?;
    if !workspace.is_trusted() {
        return Err(not_trusted());
    }
    if crate::host::places_host().remote(workspace).is_some() {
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
        move || write_new(&root, &path, &bytes, Here::Mac),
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
    let unsaved = crate::host::summaries_host().unsaved_below(&root);
    if unsaved.contains(&root.join(&path)) {
        return answer.refuse(open_unsaved());
    }
    let bytes = text.as_bytes().to_vec();
    let revision = revision.to_owned();
    answer.after(
        Off::Lane(&ide_core::lane::DISK),
        move || {
            if is_among(&root.join(&path), &unsaved) {
                return Err(Explained(open_unsaved().to_owned()));
            }
            write_over(&root, &path, &bytes, &revision, Here::Mac)
        },
        |_, written, answer| answer.done(written),
    );
}

fn open_unsaved() -> &'static str {
    t("Die Datei ist auf dem Mac mit ungesicherten Änderungen geöffnet.")
}

/// Whether `file` is one of `open`, also by another name that links lead to it.
fn is_among(file: &Path, open: &[PathBuf]) -> bool {
    ide_core::main_guard::blocking("looking for a file among the open ones");
    let real = file.canonicalize().ok();
    (open.iter()).any(|open| open == file || real.is_some() && open.canonicalize().ok() == real)
}

pub(super) fn preview(cx: &State, prefix: &str, workspace: &str, path: &str, answer: Answer) {
    let (root, path) = match place(cx, prefix, workspace, path) {
        Ok(place) => place,
        Err(why) => return answer.done(Err(why)),
    };
    answer.preview_after(move || {
        let (preview, file) = prepared(&root, &path, Here::Mac)?;
        Ok((Detail::Preview(preview), file))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
