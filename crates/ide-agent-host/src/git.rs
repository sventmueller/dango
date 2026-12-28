//! A workspace's branch and working copy for the iPhone, a file's diff, commit and push (E252), on a repository the
//! caller found: the app through its Git panel, the server in the folder on its own machine (stage 6d).

use std::path::Path;

use ide_companion::{Change, Detail, FileChange, GitSummary, GitView, MAX_LINES, is_secret_file};
use ide_core::explain::{Explain, Explained};
#[cfg(feature = "secrets")]
use ide_git::SecretScan;
use ide_git::{EntryKind, FileState, Repository, StatusEntry, StatusOptions, Untracked};
use splat_i18n::{t, tf};

use crate::diff;

/// How many changed files the diff that counts their lines covers at most.
const COUNTED_FILES: usize = 200;

/// Where the work runs, which the reasons name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Here {
    Mac,
    Server,
}

impl Here {
    /// Why a command that names a state the iPhone saw was refused.
    pub fn stale(self) -> &'static str {
        match self {
            Here::Mac => t("Der Stand hat sich auf dem Mac geändert. Bitte neu laden."),
            Here::Server => t("Der Stand hat sich auf dem Server geändert. Bitte neu laden."),
        }
    }

    /// Why a save of a file that changed since the iPhone read it was refused.
    pub fn file_changed(self) -> &'static str {
        match self {
            Here::Mac => t("Die Datei hat sich auf dem Mac geändert. Lade sie neu und ändere sie dann."),
            Here::Server => t("Die Datei hat sich auf dem Server geändert. Lade sie neu und ändere sie dann."),
        }
    }

    fn staged_already(self) -> &'static str {
        match self {
            Here::Mac => t("Auf dem Mac sind schon Änderungen vorgemerkt. Bitte dort committen."),
            Here::Server => t("Im Repository sind schon Änderungen vorgemerkt. Bitte sie zuerst committen."),
        }
    }

    fn secrets_found(self, found: usize) -> String {
        let found = found.to_string();
        match self {
            Here::Mac => tf(
                "Die Secrets-Prüfung hat {} mögliche Secrets gefunden. Bitte auf dem Mac ansehen.",
                &[&found],
            ),
            Here::Server => tf(
                "Die Secrets-Prüfung hat {} mögliche Secrets gefunden. Bitte im Repository ansehen.",
                &[&found],
            ),
        }
    }
}

/// The HEAD commit of `repo`, `""` before the first commit.
pub fn head_of(repo: &Repository) -> Result<String, Explained> {
    let head = repo.head().map_err(|e| Explained::of(&e))?;
    Ok(head.map(|c| c.to_string()).unwrap_or_default())
}

/// The branch and working copy of `repo`, which the user trusts or not, shown as `repository`; `repo` is the reason
/// when there is none.
pub fn status(repo: Result<Repository, Explained>, trusted: bool, repository: Option<String>) -> GitView {
    let failed = |why: String| GitView {
        trusted,
        reason: Some(why),
        ..GitView::default()
    };
    let repo = match repo {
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
    GitView {
        repository,
        branch: status.branch.head.clone(),
        head: status.branch.commit.map(|c| c.to_string()).unwrap_or_default(),
        upstream: status.branch.upstream.clone(),
        ahead,
        behind,
        files: files_of(&repo, &status.entries),
        trusted,
        reason: None,
    }
}

/// The branch line of `repo` as a workspace in the iPhone's list shows it, with the lines changed while few files did;
/// `None`, reported, when git could not tell.
pub fn summary(repo: &Repository) -> Option<GitSummary> {
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::All,
            ignored: false,
        })
        .inspect_err(|error| ide_core::diag::report("reading a workspace's git status for the iPhone", error))
        .ok()?;
    let (ahead, behind) = status.branch.ahead_behind.unwrap_or((0, 0));
    let files = files_of(repo, &status.entries);
    let counted = files
        .iter()
        .all(|file| file.added.is_some() || file.change == Change::Untracked);
    let lines = counted.then(|| {
        (files.iter()).fold((0u32, 0u32), |(added, removed), file| {
            (
                added.saturating_add(file.added.unwrap_or(0)),
                removed.saturating_add(file.removed.unwrap_or(0)),
            )
        })
    });
    Some(GitSummary {
        branch: status.branch.head.clone(),
        changes: u32::try_from(files.len()).unwrap_or(u32::MAX),
        ahead,
        behind,
        lines,
    })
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
    if files.len() > COUNTED_FILES {
        return files;
    }
    let diffs = match repo.diff::<&Path>(ide_git::DiffSource::AgainstHead, &[]) {
        Ok(diffs) => diffs,
        Err(error) => {
            ide_core::diag::report("counting the changed lines for the iPhone", error);
            return files;
        }
    };
    for counted in diffs.iter().map(diff::change_of) {
        if let Some(file) = files.iter_mut().find(|f| f.path == counted.path) {
            file.added = counted.added;
            file.removed = counted.removed;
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

/// The diff of file `path` against HEAD; blocks.
pub fn file_diff(repo: &Repository, path: &str) -> Result<Detail, Explained> {
    if is_secret_file(path) {
        return Ok(Detail::Diff(diff::view(path, None)));
    }
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::All,
            ignored: false,
        })
        .map_err(|e| Explained::of(&e))?;
    let entry = status.entries.iter().find(|e| e.path == Path::new(path));
    let found = match entry {
        Some(entry) => repo
            .diff_entry(entry, ide_git::DiffSource::AgainstHead)
            .map_err(|e| Explained::of(&e))?,
        None => None,
    };
    Ok(Detail::Diff(diff::view(path, found.as_ref())))
}

/// Stages every change and commits it with `message` once HEAD is still `head` and the secrets check found nothing;
/// an index the user prepared is left alone.
pub fn commit(repo: &Repository, message: &str, head: &str, here: Here) -> Result<(), Explained> {
    if head_of(repo)? != head {
        return Err(Explained(here.stale().to_owned()));
    }
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::No,
            ignored: false,
        })
        .map_err(|e| Explained::of(&e))?;
    if status.entries.iter().any(|e| e.index != FileState::Unmodified) {
        return Err(Explained(here.staged_already().to_owned()));
    }
    repo.stage_all().map_err(|e| Explained::of(&e))?;
    let committed = checked(repo, here).and_then(|()| {
        repo.commit(message, ide_git::CommitOptions::default())
            .map(drop)
            .map_err(|e| Explained::of(&e))
    });
    if committed.is_err()
        && let Err(error) = repo.unstage_all()
    {
        ide_core::diag::report("unstaging what the iPhone's refused commit had staged", error);
    }
    committed
}

/// Goes on when the secrets check of what `repo` stages found nothing; without gitleaks, or built without the check,
/// only when no staged file's name says it holds keys, as no one sees what the iPhone commits.
fn checked(repo: &Repository, here: Here) -> Result<(), Explained> {
    #[cfg(feature = "secrets")]
    if scanned(repo.scan_staged(), here)? {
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
        found => Err(Explained(here.secrets_found(found))),
    }
}

/// How many of the staged `entries` add or change a file whose name says it holds keys.
pub fn secret_files(entries: &[StatusEntry]) -> usize {
    (entries.iter())
        .filter(|e| !matches!(e.index, FileState::Unmodified | FileState::Deleted))
        .filter(|e| is_secret_file(&e.path.to_string_lossy()))
        .count()
}

/// Whether the secrets check ran and found nothing; false when gitleaks is missing, as the Git panel then goes on
/// without asking.
#[cfg(feature = "secrets")]
fn scanned(scan: ide_git::Result<SecretScan>, here: Here) -> Result<bool, Explained> {
    match scan {
        Ok(SecretScan::Clean) => Ok(true),
        Ok(SecretScan::NotInstalled) => Ok(false),
        Ok(SecretScan::Found(findings)) => Err(Explained(here.secrets_found(findings.len()))),
        Err(error) => Err(Explained(tf(
            "Die Secrets-Prüfung ist fehlgeschlagen: {}",
            &[&ide_git::panel::problem(&error).message],
        ))),
    }
}

/// Pushes the branch once HEAD is still `head` and the commits it sends passed the secrets check; one without an
/// upstream goes to `origin`, or the only remote, and gets it as its upstream, as the Git panel pushes.
pub fn push(repo: &Repository, head: &str, here: Here) -> Result<(), Explained> {
    if head_of(repo)? != head {
        return Err(Explained(here.stale().to_owned()));
    }
    #[cfg(feature = "secrets")]
    scanned(repo.scan_unpushed(), here)?;
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::No,
            ignored: false,
        })
        .map_err(|e| Explained::of(&e))?;
    let mut options = ide_git::PushOptions::default();
    if status.branch.upstream.is_none() {
        let remotes = repo.remotes().map_err(|e| Explained::of(&e))?;
        let remote =
            new_upstream(&remotes).ok_or_else(|| Explained(t("Das Repository hat kein Remote.").to_owned()))?;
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

/// Where [`push`] sends the branch, with the addresses and the settings that have it send more than that.
pub fn push_target(repo: &Repository) -> Result<String, Explained> {
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::No,
            ignored: false,
        })
        .map_err(|e| Explained::of(&e))?;
    let remotes = repo.remotes().map_err(|e| Explained::of(&e))?;
    let mut goes = ide_git::push_destination(repo).map_err(|e| Explained::of(&e))?;
    if status.branch.upstream.is_none() {
        goes = ide_git::PushDestination {
            remote: new_upstream(&remotes).map(|remote| remote.name.clone()),
            branch: status.branch.head,
            settings: Vec::new(),
        };
    }
    let Some(name) = goes.remote else {
        return Err(Explained(t("Das Repository hat kein Remote.").to_owned()));
    };
    let remote = remotes.iter().find(|remote| remote.name == name);
    let addresses = (remote.into_iter().flat_map(|remote| &remote.push_urls)).map(|url| without_login(url));
    let target = match goes.branch {
        Some(branch) => format!("{name}/{branch}"),
        // A push remote may be an address instead of a name.
        None => without_login(&name),
    };
    let words: Vec<String> = std::iter::once(target).chain(addresses).chain(goes.settings).collect();
    Ok(words.join(" "))
}

/// A text that changes with what [`commit`] would take.
pub fn contents_mark(repo: &Repository) -> Result<String, Explained> {
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::All,
            ignored: false,
        })
        .map_err(|e| Explained::of(&e))?;
    ide_git::contents_mark(repo, status.entries.iter().map(|entry| entry.path.as_path())).map_err(|e| Explained::of(&e))
}

/// The remote a branch without an upstream goes to.
fn new_upstream(remotes: &[ide_git::Remote]) -> Option<&ide_git::Remote> {
    let origin = remotes.iter().find(|remote| remote.name == "origin");
    origin.or_else(|| remotes.first())
}

/// `url` without the user and password that may stand in it.
fn without_login(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let host = rest.find('/').unwrap_or(rest.len());
    let from = rest[..host].rfind('@').map_or(0, |at| at + 1);
    format!("{scheme}://{}", &rest[from..])
}

#[cfg(test)]
mod tests;
