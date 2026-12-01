//! Entry points for the fuzz targets in `fuzz/`.

use std::path::Path;

use crate::git;

/// Reads `bytes`, split at NUL, as the files in `.git` the branch and the working trees read: `HEAD`, a worktree's
/// or submodule's `.git` file, then any number of `commondir` and `gitdir` files, each one only when it is UTF-8 as
/// reading it as text demands. A branch must be what `HEAD` names, and a path written in a file must stay as it is
/// when absolute and below the folder of the file otherwise.
pub fn git_files(bytes: &[u8]) {
    let mut files = bytes.split(|&b| b == 0).map(|file| std::str::from_utf8(file).ok());
    let dir = Path::new("/r/.git/worktrees/wt");
    if let Some(Some(head)) = files.next()
        && let Some(branch) = git::branch_of_head(head)
    {
        match head.trim().strip_prefix("ref: ") {
            Some(reference) => assert!(reference.ends_with(&branch), "{branch} of {reference}"),
            None => assert!(
                branch.len() == 7 && branch.bytes().all(|b| b.is_ascii_hexdigit()),
                "{branch}"
            ),
        }
    }
    if let Some(Some(file)) = files.next()
        && let Some(path) = term_base::git_files::gitdir_of(file)
    {
        written(dir, path);
    }
    files.flatten().for_each(|file| written(dir, file.trim()));
}

fn written(dir: &Path, path: &str) {
    let resolved = term_base::git_files::relative_to(dir, path);
    if Path::new(path).is_absolute() {
        assert_eq!(resolved, Path::new(path));
    } else {
        assert!(
            resolved.starts_with(dir),
            "{} outside {}",
            resolved.display(),
            dir.display()
        );
    }
    let _ = resolved.parent();
}
