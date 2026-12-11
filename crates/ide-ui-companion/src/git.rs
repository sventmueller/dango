//! A workspace's branch and working copy for the iPhone, a file's diff, commit and push (E252). git runs where the
//! Git panel runs it, on the server for a remote workspace (E212), and only reads in a folder the user does not trust.

use std::path::{Path, PathBuf};

use ide_companion::{Change, Detail, FileChange, GitView, MAX_LINES, is_secret_file, relative_path};
use ide_core::explain::{Explain, Explained};
#[cfg(feature = "secrets")]
use ide_git::SecretScan;
use ide_git::{EntryKind, FileState, Policy, Repository, StatusEntry, StatusOptions, Untracked};
use splat_i18n::{t, tf};

use super::answer::{Answer, Off};
use super::commands::{find_workspace, no_workspace, not_trusted};
use super::diff;
use crate::State;
use ide_ui_common::workspace_host::Trust;

/// How many changed files the diff that counts their lines covers at most.
const COUNTED_FILES: usize = 200;

/// Where git reaches a workspace's repository, read on the main thread.
pub struct At {
    root: PathBuf,
    place: ide_git::Where,
    policy: Policy,
    trusted: bool,
}

impl At {
    /// The repository of workspace `workspace`, as its Git panel reaches it.
    pub fn of(cx: &State, prefix: &str, workspace: &str) -> Result<At, Explained> {
        let workspace = find_workspace(cx, prefix, workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
        let root = workspace
            .project_root()
            .ok_or_else(|| Explained(no_workspace().to_owned()))?;
        let trusted = workspace.is_trusted();
        Ok(At::of_folder(root, trusted))
    }

    /// The repository of folder `root`, such as the one an agent tab works in; on the main thread.
    pub fn of_folder(root: PathBuf, trusted: bool) -> At {
        let place = ide_ui_git::place(&root);
        // A remote workspace's git runs on its server once the user let it run there, which is its trust (E209).
        let policy = if trusted || place.is_remote() {
            Policy::Trusted
        } else {
            Policy::Untrusted
        };
        At {
            root,
            place,
            policy,
            trusted,
        }
    }

    /// The folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The repository; blocks, so on a worker thread.
    pub fn repo(&self) -> Result<Repository, Explained> {
        let git = ide_ui_git::git().ok_or_else(|| Explained::of(&ide_git::Error::GitMissing))?;
        let git = git.at(&self.place).ok_or_else(|| {
            Explained(t("Der entfernte Arbeitsbereich darf auf dem Server noch nichts ausführen.").to_owned())
        })?;
        git.discover(&self.root, self.policy).map_err(|e| Explained::of(&e))
    }

    /// The HEAD commit, `""` before the first commit or outside a repository; blocks.
    pub fn head(&self) -> String {
        self.repo().map(|repo| head_of(&repo)).unwrap_or_default()
    }
}

/// The HEAD commit of `repo`, `""` before the first commit.
fn head_of(repo: &Repository) -> String {
    repo.head().ok().flatten().map(|c| c.to_string()).unwrap_or_default()
}

/// Why a command that names a state the iPhone saw was refused (E249).
pub fn stale() -> String {
    t("Der Stand hat sich auf dem Mac geändert. Bitte neu laden.").to_owned()
}

/// Why a path from the iPhone was refused.
pub fn outside() -> String {
    t("Der Pfad liegt außerhalb des Projekts.").to_owned()
}

pub(super) fn status(cx: &State, prefix: &str, workspace: &str, answer: Answer) {
    let at = match At::of(cx, prefix, workspace) {
        Ok(at) => at,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Lane(&ide_core::lane::WORK), move || {
        Ok(Detail::Git(read_status(&at)))
    });
}

fn read_status(at: &At) -> GitView {
    let failed = |why: String| GitView {
        trusted: at.trusted,
        reason: Some(why),
        ..GitView::default()
    };
    let repo = match at.repo() {
        Ok(repo) => repo,
        Err(why) => return failed(why.0),
    };
    let status = match repo.status(StatusOptions {
        untracked: Untracked::All,
        ignored: false,
    }) {
        Ok(status) => status,
        Err(error) => return failed(error.explain()),
    };
    let (ahead, behind) = status.branch.ahead_behind.unwrap_or((0, 0));
    let repository = match &at.place {
        ide_git::Where::Here => Some(ide_ui_common::panel::display_path(repo.root())),
        ide_git::Where::There(server) => server.there(repo.root()).map(|path| path.display().to_string()),
        ide_git::Where::Waits => None,
    };
    GitView {
        repository,
        branch: status.branch.head.clone(),
        head: status.branch.commit.map(|c| c.to_string()).unwrap_or_default(),
        upstream: status.branch.upstream.clone(),
        ahead,
        behind,
        files: files_of(&repo, &status.entries),
        trusted: at.trusted,
        reason: None,
    }
}

/// The changed files of `entries`, with their line counts from one diff against HEAD while there are few.
fn files_of(repo: &Repository, entries: &[StatusEntry]) -> Vec<FileChange> {
    let mut files: Vec<FileChange> = entries
        .iter()
        .filter(|e| e.kind != EntryKind::Ignored)
        .take(MAX_LINES)
        .map(|e| FileChange {
            path: e.path.to_string_lossy().into_owned(),
            change: change_of(e),
            added: None,
            removed: None,
        })
        .collect();
    if files.len() <= COUNTED_FILES
        && let Ok(diffs) = repo.diff::<&Path>(ide_git::DiffSource::AgainstHead, &[])
    {
        for counted in diffs.iter().map(diff::change_of) {
            if let Some(file) = files.iter_mut().find(|f| f.path == counted.path) {
                file.added = counted.added;
                file.removed = counted.removed;
            }
        }
    }
    files
}

/// How a status entry changed, as the iPhone names it.
fn change_of(entry: &StatusEntry) -> Change {
    let either = |state: FileState| entry.index == state || entry.worktree == state;
    match entry.kind {
        EntryKind::Untracked => Change::Untracked,
        EntryKind::Renamed { .. } | EntryKind::Copied { .. } => Change::Renamed,
        _ if either(FileState::Added) => Change::Added,
        _ if either(FileState::Deleted) => Change::Deleted,
        _ => Change::Modified,
    }
}

pub(super) fn diff(cx: &State, prefix: &str, workspace: &str, file: &str, answer: Answer) {
    let Some(path) = relative_path(file).filter(|p| !p.is_empty() && !super::files::in_git(Path::new(p))) else {
        return answer.refuse(outside());
    };
    let at = match At::of(cx, prefix, workspace) {
        Ok(at) => at,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Lane(&ide_core::lane::WORK), move || {
        if is_secret_file(&path) {
            return Ok(Detail::Diff(diff::view(&path, None)));
        }
        let repo = at.repo()?;
        let status = repo
            .status(StatusOptions {
                untracked: Untracked::All,
                ignored: false,
            })
            .map_err(|e| Explained::of(&e))?;
        let entry = status.entries.iter().find(|e| e.path == Path::new(&path));
        let found = match entry {
            Some(entry) => repo
                .diff_entry(entry, ide_git::DiffSource::AgainstHead)
                .map_err(|e| Explained::of(&e))?,
            None => None,
        };
        Ok(Detail::Diff(diff::view(&path, found.as_ref())))
    });
}

pub(super) fn commit(cx: &State, prefix: &str, workspace: &str, message: &str, head: &str, answer: Answer) {
    let at = match At::of(cx, prefix, workspace) {
        Ok(at) => at,
        Err(why) => return answer.done(Err(why)),
    };
    if !at.trusted {
        return answer.refuse(not_trusted());
    }
    let message = message.trim().to_owned();
    if message.is_empty() {
        return answer.refuse(t("Die Commit-Nachricht fehlt."));
    }
    let head = head.to_owned();
    let work = move || commit_all(&at, &message, &head);
    answer.after(Off::Thread("companion-commit"), work, refreshed(prefix, workspace));
}

/// Stages every change and commits it with `message` once HEAD is still `head` and the secrets check found nothing;
/// an index the user prepared on the Mac is left alone.
fn commit_all(at: &At, message: &str, head: &str) -> Result<(), Explained> {
    let repo = at.repo()?;
    if head_of(&repo) != head {
        return Err(Explained(stale()));
    }
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::No,
            ignored: false,
        })
        .map_err(|e| Explained::of(&e))?;
    if status.entries.iter().any(|e| e.index != FileState::Unmodified) {
        return Err(Explained(
            t("Auf dem Mac sind schon Änderungen vorgemerkt. Bitte dort committen.").to_owned(),
        ));
    }
    repo.stage_all().map_err(|e| Explained::of(&e))?;
    if let Err(why) = checked(&repo) {
        let _ = repo.unstage_all();
        return Err(why);
    }
    repo.commit(message, ide_git::CommitOptions::default())
        .map(drop)
        .map_err(|e| Explained::of(&e))
}

/// Goes on when the secrets check of what `repo` stages found nothing; without gitleaks, or built without the check,
/// only when no staged file's name says it holds keys, as no one on the Mac sees what the iPhone commits.
fn checked(repo: &Repository) -> Result<(), Explained> {
    #[cfg(feature = "secrets")]
    if scanned(repo.scan_staged())? {
        return Ok(());
    }
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::No,
            ignored: false,
        })
        .map_err(|e| Explained::of(&e))?;
    match secret_files(&status.entries) {
        0 => Ok(()),
        found => Err(Explained(tf(
            "Die Secrets-Prüfung hat {} mögliche Secrets gefunden. Bitte auf dem Mac ansehen.",
            &[&found.to_string()],
        ))),
    }
}

/// How many of the staged `entries` add or change a file whose name says it holds keys.
fn secret_files(entries: &[StatusEntry]) -> usize {
    (entries.iter())
        .filter(|e| !matches!(e.index, FileState::Unmodified | FileState::Deleted))
        .filter(|e| is_secret_file(&e.path.to_string_lossy()))
        .count()
}

/// Whether the secrets check ran and found nothing; false when gitleaks is missing, as the Git panel then goes on
/// without asking.
#[cfg(feature = "secrets")]
fn scanned(scan: ide_git::Result<SecretScan>) -> Result<bool, Explained> {
    match scan {
        Ok(SecretScan::Clean) => Ok(true),
        Ok(SecretScan::NotInstalled) => Ok(false),
        Ok(SecretScan::Found(findings)) => Err(Explained(tf(
            "Die Secrets-Prüfung hat {} mögliche Secrets gefunden. Bitte auf dem Mac ansehen.",
            &[&findings.len().to_string()],
        ))),
        Err(error) => Err(Explained(tf(
            "Die Secrets-Prüfung ist fehlgeschlagen: {}",
            &[&ide_git::panel::problem(&error).message],
        ))),
    }
}

pub(super) fn push(cx: &State, prefix: &str, workspace: &str, head: &str, answer: Answer) {
    let at = match At::of(cx, prefix, workspace) {
        Ok(at) => at,
        Err(why) => return answer.done(Err(why)),
    };
    if !at.trusted {
        return answer.refuse(not_trusted());
    }
    let head = head.to_owned();
    let work = move || push_branch(&at, &head);
    answer.after(Off::Thread("companion-push"), work, refreshed(prefix, workspace));
}

/// Pushes the branch once HEAD is still `head` and the commits it sends passed the secrets check; one without an
/// upstream goes to `origin`, or the only remote, and gets it as its upstream, as the Git panel pushes.
fn push_branch(at: &At, head: &str) -> Result<(), Explained> {
    let repo = at.repo()?;
    if head_of(&repo) != head {
        return Err(Explained(stale()));
    }
    #[cfg(feature = "secrets")]
    scanned(repo.scan_unpushed())?;
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::No,
            ignored: false,
        })
        .map_err(|e| Explained::of(&e))?;
    let mut options = ide_git::PushOptions::default();
    if status.branch.upstream.is_none() {
        let remotes = repo.remotes().map_err(|e| Explained::of(&e))?;
        let remote = remotes
            .iter()
            .find(|r| r.name == "origin")
            .or_else(|| remotes.first())
            .ok_or_else(|| Explained(t("Das Repository hat kein Remote.").to_owned()))?;
        options = ide_git::PushOptions {
            remote: Some(remote.name.clone()),
            refspec: Some("HEAD".into()),
            set_upstream: true,
        };
    }
    repo.push(&options, &mut |_| {}, &ide_git::Cancel::new())
        .map(drop)
        .map_err(|e| Explained::of(&e))
}

/// Answers how a commit or push went and has the workspace's Git panel read again.
fn refreshed(prefix: &str, workspace: &str) -> impl FnOnce(&State, Result<(), Explained>, Answer) + Send + 'static {
    let (prefix, workspace) = (prefix.to_owned(), workspace.to_owned());
    move |cx, result, answer| {
        if let Some(workspace) = find_workspace(cx, &prefix, &workspace) {
            ide_ui_git::refresh(&workspace);
        }
        answer.done(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: EntryKind, index: FileState, worktree: FileState) -> StatusEntry {
        StatusEntry {
            path: PathBuf::from("a"),
            kind,
            index,
            worktree,
            submodule: None,
        }
    }

    #[test]
    fn status_entries_name_their_change() {
        use FileState::{Added, Deleted, Modified, Unmodified};
        assert_eq!(
            change_of(&entry(EntryKind::Untracked, Unmodified, Unmodified)),
            Change::Untracked
        );
        assert_eq!(change_of(&entry(EntryKind::Ordinary, Added, Modified)), Change::Added);
        assert_eq!(
            change_of(&entry(EntryKind::Ordinary, Unmodified, Deleted)),
            Change::Deleted
        );
        assert_eq!(
            change_of(&entry(EntryKind::Ordinary, Modified, Unmodified)),
            Change::Modified
        );
        let renamed = EntryKind::Renamed {
            from: PathBuf::from("b"),
            score: 90,
        };
        assert_eq!(
            change_of(&entry(renamed, FileState::Renamed, Unmodified)),
            Change::Renamed
        );
    }

    #[test]
    fn staged_key_files_count_unless_they_are_deleted() {
        let staged = |path: &str, index: FileState| StatusEntry {
            path: PathBuf::from(path),
            ..entry(EntryKind::Ordinary, index, FileState::Unmodified)
        };
        let entries = [
            staged(".env", FileState::Added),
            staged("deploy/.aws/credentials", FileState::Modified),
            staged("old.pem", FileState::Deleted),
            staged("src/main.rs", FileState::Added),
            staged("id_rsa", FileState::Unmodified),
        ];
        assert_eq!(secret_files(&entries), 2);
    }

    #[cfg(feature = "secrets")]
    #[test]
    fn a_failed_or_finding_secrets_check_refuses() {
        assert_eq!(scanned(Ok(SecretScan::Clean)).ok(), Some(true));
        assert_eq!(scanned(Ok(SecretScan::NotInstalled)).ok(), Some(false));
        assert!(scanned(Ok(SecretScan::Found(Vec::new()))).is_err());
        assert!(scanned(Err(ide_git::Error::GitMissing)).is_err());
    }
}
