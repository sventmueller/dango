//! "Link zur Zeile kopieren" and "Link zum Commit kopieren" (E364): a link into the web pages of the remote a branch
//! of which holds the commit, the upstream's remote, else `origin`; a link to lines needs the upstream branch to hold
//! it. Where a link would show other text than the editor, or nothing yet, a sheet says why instead.

use std::path::{Path, PathBuf};

use ide_git::{CommitId, Published};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::constant;
use ide_ui_common::util::ns;
use ide_ui_common::workspace_host::Workspace;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use splat_i18n::{t, tf};

use crate::access;
use crate::host::host;
use crate::work;

/// The lines a link points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    /// The lines `first` to `last`, counted from 1, of the file in the commit.
    At { first: usize, last: usize },
    /// Some of the lines are new or changed since the commit, so no link shows them.
    Changed,
}

/// Why no link was copied.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Gap {
    Changed,
    NoRemote,
    NoUpstream,
    NotPushed(String),
    /// The remote is at this address, whose service has no known pages.
    Unknown(String),
    Failed(String),
}

/// Copies the link to `lines` of `file`, an absolute path, as the commit `head` holds them.
pub fn copy_line_link(workspace: Workspace, file: &Path, head: CommitId, lines: Lines) {
    let Lines::At { first, last } = lines else {
        return tell(workspace, &Gap::Changed);
    };
    copy(workspace, file.to_path_buf(), head, Some((first, last)));
}

/// Copies the link to `commit` of the repository `root` lies in.
pub fn copy_commit_link(workspace: Workspace, root: &Path, commit: CommitId) {
    copy(workspace, root.to_path_buf(), commit, None);
}

/// Reads on the git lane where `commit` is published and copies the link to it, or to `lines` of `path` there.
fn copy(workspace: Workspace, path: PathBuf, commit: CommitId, lines: Option<(usize, usize)>) {
    let policy = access::policy_of(&workspace, &path);
    let at = access::at(policy, &path);
    let queued = work::local(
        move || locate(&at, &path, &commit, lines),
        move |found| {
            let found = found.unwrap_or_else(|| Err(Gap::Failed(t("Git ist unerwartet abgebrochen.").to_string())));
            match found.and_then(|(url, commit, file)| link(&url, &commit, file.as_deref(), lines)) {
                Ok(link) => put_on_clipboard(&link),
                Err(gap) => tell(workspace, &gap),
            }
        },
    );
    if !queued {
        objc2_app_kit::NSBeep();
    }
}

/// The remote's address, the commit, and `path` relative to the repository's root where lines are asked for.
fn locate(
    at: &work::At,
    path: &Path,
    commit: &CommitId,
    lines: Option<(usize, usize)>,
) -> Result<(String, CommitId, Option<String>), Gap> {
    let failed = |error: ide_git::Error| Gap::Failed(crate::text::problem(&error).message);
    let repo = at.discover(path).map_err(failed)?;
    let file = match lines {
        Some(_) => Some(
            relative(repo.root(), path).ok_or(Gap::Failed(t("Die Datei liegt nicht im Repository.").to_string()))?,
        ),
        None => None,
    };
    let published = match lines {
        Some(_) => ide_git::on_upstream(&repo, commit),
        None => ide_git::published(&repo, commit),
    };
    match published.map_err(failed)? {
        Published::Yes { url, .. } => Ok((url, commit.clone(), file)),
        Published::NoRemote => Err(Gap::NoRemote),
        Published::NoUpstream => Err(Gap::NoUpstream),
        Published::NotPushed { remote } => Err(Gap::NotPushed(remote)),
    }
}

/// `path` relative to `root`, with `/` between its folders, also where one of them goes through a link.
fn relative(root: &Path, path: &Path) -> Option<String> {
    ide_core::main_guard::blocking("looking for a file in its repository");
    let inside = path.strip_prefix(root).map(Path::to_path_buf).or_else(|_| {
        let real = path.canonicalize().map_err(drop)?;
        let root = root.canonicalize().map_err(drop)?;
        real.strip_prefix(root).map(Path::to_path_buf).map_err(drop)
    });
    let inside = inside.ok()?;
    let parts: Option<Vec<&str>> = inside.components().map(|part| part.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

/// Puts `text` on the clipboard.
pub(crate) fn put_on_clipboard(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(&ns(text), constant!(NSPasteboardTypeString));
}

fn link(url: &str, commit: &CommitId, file: Option<&str>, lines: Option<(usize, usize)>) -> Result<String, Gap> {
    let to = match (file, lines) {
        (Some(file), Some((first, last))) => Some((file, first, last)),
        _ => None,
    };
    host()
        .web_link(url, commit.as_str(), to)
        .ok_or_else(|| Gap::Unknown(url.to_string()))
}

/// Why no link was copied, as a sheet on the workspace's window says it.
fn reason(gap: &Gap) -> String {
    match gap {
        Gap::Changed => {
            t("Die Zeilen sind seit dem letzten Commit neu oder geändert; ein Link zeigte anderen Text.").to_string()
        }
        Gap::NoRemote => t("Der Branch hat keinen Upstream, und es gibt kein Remote „origin“.").to_string(),
        Gap::NoUpstream => {
            t("Der Branch hat keinen Upstream; ein Link zu Zeilen zeigt sie nur auf seinem Upstream.").to_string()
        }
        Gap::NotPushed(remote) => tf(
            "Der Commit ist noch nicht auf {} veröffentlicht. Nach einem Push lässt sich der Link kopieren.",
            &[remote],
        ),
        Gap::Unknown(url) => tf(
            "Wie die Webseiten von {} aufgebaut sind, ist nicht bekannt. Für einen eigenen GitHub-, GitLab-, Forgejo- oder Gitea-Server hilft eine Host-Regel in den CI-Einstellungen.",
            &[url],
        ),
        Gap::Failed(message) => message.clone(),
    }
}

fn tell(workspace: Workspace, gap: &Gap) {
    let Some(window) = workspace.window() else {
        return objc2_app_kit::NSBeep();
    };
    Alert::new(workspace.mtm(), t("Kein Link kopiert"))
        .informative(&reason(gap))
        .button(t("OK"), Role::Plain)
        .sheet(&window, |_| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_from_the_repository_s_root_with_slashes() {
        assert_eq!(
            relative(Path::new("/r"), Path::new("/r/src/a b.rs")).as_deref(),
            Some("src/a b.rs")
        );
        assert_eq!(relative(Path::new("/r"), Path::new("/elsewhere/a.rs")), None);
    }

    #[test]
    fn every_gap_says_why_no_link_was_copied() {
        for gap in [
            Gap::Changed,
            Gap::NoRemote,
            Gap::NotPushed("origin".into()),
            Gap::Unknown("https://git.example.com/a/b.git".into()),
        ] {
            assert!(!reason(&gap).is_empty(), "{gap:?}");
        }
        assert!(reason(&Gap::NotPushed("fork".into())).contains("fork"));
    }
}
