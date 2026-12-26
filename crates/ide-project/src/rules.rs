//! Which entries the ignore files hide, read the same way by the tree, the index and the search.

use std::path::Path;

use ide_core::diag::unless_missing;
use ide_core::small_file::{self, Links};
use ignore::{DirEntry, IncrementalIgnore, WalkBuilder};

/// Git's own folder, never listed, indexed or searched.
pub(crate) const GIT_DIR: &str = ".git";

const READING: &str = "reading an ignore file";

/// A walk from `start` inside the project at `root`.
///
/// With `honour_ignores` it follows `.gitignore`, `.ignore`, `.git/info/exclude` and the global excludes, inside a
/// repository or not; dotfiles are always visible and links are listed, never entered.
pub(crate) fn walker(root: &Path, start: &Path, honour_ignores: bool) -> WalkBuilder {
    let mut builder = WalkBuilder::new(start);
    builder
        .standard_filters(honour_ignores)
        .hidden(false)
        .require_git(false)
        .follow_links(false)
        // The global excludes are matched relative to this folder, as git matches them relative to the work tree.
        .current_dir(root)
        .filter_entry(|entry| entry.file_name() != GIT_DIR);
    builder
}

/// Whether a walk's `error` only says that something went away while it ran.
pub(crate) fn vanished(error: &ignore::Error) -> bool {
    error
        .io_error()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

/// What a walk found, reporting what it could not read and what it could not understand of an ignore file.
pub(crate) fn walked(entry: Result<DirEntry, ignore::Error>) -> Option<DirEntry> {
    match entry {
        Ok(entry) => {
            if let Some(error) = entry.error() {
                ide_core::diag::report(READING, error);
            }
            Some(entry)
        }
        Err(error) => {
            if !vanished(&error) {
                ide_core::diag::report("listing a project's files", error);
            }
            None
        }
    }
}

/// Reports an ignore file directly in `root` that cannot be read, which a walk passes over without a word.
pub(crate) fn report_unread(root: &Path) {
    for name in [".gitignore", ".ignore"] {
        let path = root.join(name);
        unless_missing(READING, &path, small_file::open(&path, Links::Follow));
    }
}

/// The ignore rules of the project at `root` as they are on disk now, for checking single paths relative to `root`.
pub(crate) fn matcher(root: &Path) -> IncrementalIgnore {
    let mut matchers = walker(root, root, true).build_matchers();
    matchers.swap_remove(0)
}

/// The rules git itself ignores by at `root`: `.gitignore`, `.git/info/exclude` and the global excludes, without the
/// `.ignore` files, which hide from searches what git may well track.
pub(crate) fn git_matcher(root: &Path) -> IncrementalIgnore {
    let mut builder = WalkBuilder::new(root);
    builder
        .standard_filters(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(true)
        .parents(true)
        .current_dir(root);
    builder.build_matchers().swap_remove(0)
}

/// The rules of the `.ignore` files alone, which keep out of searches and the tree even what git tracks.
pub(crate) fn ignore_file_matcher(root: &Path) -> IncrementalIgnore {
    let mut builder = WalkBuilder::new(root);
    builder
        .standard_filters(false)
        .ignore(true)
        .parents(true)
        .current_dir(root);
    builder.build_matchers().swap_remove(0)
}

/// Whether `relative` lies in git's folder of the project or of a repository nested in it.
pub(crate) fn in_git_dir(relative: &Path) -> bool {
    relative.components().any(|c| c.as_os_str() == GIT_DIR)
}

/// Whether `relative` lies in the folder git's file system monitor keeps in a git folder. It writes a file there for
/// each `git status` it answers, so a status that followed it would never come to rest.
pub(crate) fn in_monitor_dir(relative: &Path) -> bool {
    let mut parts = relative
        .components()
        .map(|part| part.as_os_str())
        .skip_while(|part| *part != GIT_DIR)
        .skip(1)
        // A branch may carry the folder's name.
        .take_while(|part| *part != "refs" && *part != "logs");
    parts.any(|part| part == "fsmonitor--daemon") && parts.next().is_some()
}
