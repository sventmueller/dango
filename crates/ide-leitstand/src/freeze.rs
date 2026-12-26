//! Freezing an order's agent and scanner configuration (E172, C52, C57): the files of the fixed group are copied from
//! the user's working copy, never the worktree, into a folder of the order's outside anything its builder may write,
//! and the secrets scan reads its gitleaks rules from there. Copies are clones (`clonefile`), so they cost no space
//! until one side changes. Everything here blocks.

use std::io;
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ide_factory::workflow::rules::copies_along;
use splat_i18n::tf;

/// Folders a walk for the group does not enter: what they hold is no configuration of the project and can be huge.
const SKIPPED: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".build",
    "dist",
    "build",
    ".venv",
    "vendor",
];

/// How deep the walk goes, which keeps a monorepo's walk short.
const DEPTH: usize = 6;

/// The patterns as one set, matching without regard to case as the Mac's volumes do.
fn set(patterns: &[String]) -> io::Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = GlobBuilder::new(pattern).case_insensitive(true).build();
        builder.add(glob.map_err(io::Error::other)?);
    }
    builder.build().map_err(io::Error::other)
}

/// The files below `root` that `patterns` name, relative to it.
pub(super) fn matching(root: &Path, patterns: &[String]) -> io::Result<Vec<PathBuf>> {
    let set = set(patterns)?;
    let mut found = Vec::new();
    walk(root, Path::new(""), &set, 0, &mut found)?;
    found.sort();
    Ok(found)
}

fn walk(root: &Path, relative: &Path, set: &GlobSet, depth: usize, found: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match std::fs::read_dir(root.join(relative)) {
        Ok(entries) => entries,
        // A folder below that the user may not read, such as a container's data, holds no configuration agents read.
        Err(error) if depth > 0 && error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let path = relative.join(&name);
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if depth < DEPTH && !SKIPPED.iter().any(|skipped| name == *skipped) {
                walk(root, &path, set, depth + 1, found)?;
            }
        } else if (kind.is_file() || kind.is_symlink()) && set.is_match(&path) {
            found.push(path);
        }
    }
    Ok(())
}

/// Clones `from` to `to`, a file or a folder with all it holds, making `to`'s parents; `to` must not exist.
#[cfg(target_vendor = "apple")]
pub(super) fn clone(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let source = std::ffi::CString::new(from.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let target = std::ffi::CString::new(to.as_os_str().as_bytes()).map_err(io::Error::other)?;
    // SAFETY: Both are NUL-terminated paths that live for the call; `clonefile` reads them and keeps neither.
    let result = unsafe { libc::clonefile(source.as_ptr(), target.as_ptr(), 0) };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ENOTSUP) || error.raw_os_error() == Some(libc::EXDEV) {
        return copy(from, to);
    }
    Err(error)
}

/// Copies `from` to `to`, a file or a folder with all it holds, making `to`'s parents; `to` must not exist. Only APFS
/// clones a folder in one call.
#[cfg(not(target_vendor = "apple"))]
pub(super) fn clone(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    copy(from, to)
}

/// Clones the path `listed` of the worktree list `copy` from the working copy `root` into the worktree `into`, what is
/// there already kept. A folder that holds files with credentials goes file by file without them, unless `copy` names
/// them on their own, which needs their own confirmation (C50). A link that leads out of `root` or `into` is refused.
pub(super) fn copy_listed(root: &Path, into: &Path, listed: &str, copy: &[String]) -> io::Result<()> {
    let relative = Path::new(listed);
    let (from, target) = (root.join(relative), into.join(relative));
    let (folder, there) = (from.is_dir(), is_there(&target));
    if there && !folder {
        return Ok(());
    }
    stays_within(root, relative)?;
    if folder && (there || leaves_out(root, relative, listed, copy)?) {
        return copy_folder(root, into, relative, listed, copy);
    }
    stays_within(into, relative)?;
    clone(&from, &target)
}

/// Whether something is at `path`, be it a link that leads nowhere.
fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Refuses the path `relative` where links lead it out of `root`; as long as it is not there, its nearest folder counts.
fn stays_within(root: &Path, relative: &Path) -> io::Result<()> {
    let bounds = root.canonicalize()?;
    let path = root.join(relative);
    let nearest = path.ancestors().find(|part| is_there(part)).unwrap_or(root);
    match nearest.canonicalize() {
        Ok(real) if real.starts_with(&bounds) => Ok(()),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Err(io::Error::other(tf(
            "„{}“ liegt außerhalb des Repositorys",
            &[&relative.display().to_string()],
        ))),
    }
}

/// Whether the folder `relative` of `root` holds a file that may not go along with `listed`.
fn leaves_out(root: &Path, relative: &Path, listed: &str, copy: &[String]) -> io::Result<bool> {
    for entry in std::fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let path = relative.join(entry.file_name());
        let stays = if entry.file_type()?.is_dir() {
            leaves_out(root, &path, listed, copy)?
        } else {
            !copies_along(copy, listed, &path.to_string_lossy())
        };
        if stays {
            return Ok(true);
        }
    }
    Ok(false)
}

fn copy_folder(root: &Path, into: &Path, relative: &Path, listed: &str, copy: &[String]) -> io::Result<()> {
    stays_within(into, relative)?;
    std::fs::create_dir_all(into.join(relative))?;
    for entry in std::fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let path = relative.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(root, into, &path, listed, copy)?;
        } else if copies_along(copy, listed, &path.to_string_lossy()) && !is_there(&into.join(&path)) {
            stays_within(root, &path)?;
            clone(&root.join(&path), &into.join(&path))?;
        }
    }
    Ok(())
}

/// Copies `from` to `to` byte for byte, for a volume that cannot clone; a link inside a folder stays a link, as in a
/// clone.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return std::fs::copy(from, to).map(|_| ());
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(entry.path())?, target)?;
        } else {
            copy(&entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Freezes the files of `patterns` below `root` into `into`, which is made anew; the folder.
pub(super) fn freeze(root: &Path, patterns: &[String], into: &Path) -> io::Result<PathBuf> {
    if into.exists() {
        std::fs::remove_dir_all(into)?;
    }
    std::fs::create_dir_all(into)?;
    for relative in matching(root, patterns)? {
        clone(&root.join(&relative), &into.join(&relative))?;
    }
    Ok(into.to_path_buf())
}

/// The frozen gitleaks rules of an order (C52): `.gitleaks.toml` and `.gitleaksignore` from its frozen folder, which has
/// to be there, as gitleaks would check by its own rules without them.
pub(super) fn frozen_rules(frozen: &Path) -> io::Result<ide_git::FrozenRules> {
    std::fs::metadata(frozen)?;
    let file = |name: &str| {
        let path = frozen.join(name);
        match std::fs::metadata(&path) {
            Ok(meta) => Ok(meta.is_file().then_some(path)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    };
    Ok(ide_git::FrozenRules {
        config: file(".gitleaks.toml")?,
        ignore: file(".gitleaksignore")?,
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use ide_core::testing::{Scratch, scratch};

    use super::*;

    #[test]
    fn the_group_is_frozen_from_the_working_copy_and_nothing_else_is() {
        let base = std::env::temp_dir().join(format!("leitstand-freeze-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("repo");
        for (path, text) in [
            ("CLAUDE.md", "rules"),
            ("crates/a/CLAUDE.md", "more rules"),
            ("crates/b/Claude.md", "rules in another case"),
            (".claude/settings.json", "{}"),
            (".gitleaks.toml", "[allowlist]"),
            ("node_modules/x/CLAUDE.md", "not this"),
            ("src/lib.rs", "fn main() {}"),
        ] {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), text).unwrap();
        }
        let patterns: Vec<String> = ide_factory::relevance::AGENT_CONFIG
            .iter()
            .map(|p| p.to_string())
            .collect();
        let into = freeze(&root, &patterns, &base.join("frozen")).unwrap();
        let frozen = matching(&into, &["**".to_string()]).unwrap();
        let names: Vec<&str> = frozen.iter().filter_map(|p| p.to_str()).collect();
        assert_eq!(
            names,
            [
                ".claude/settings.json",
                ".gitleaks.toml",
                "CLAUDE.md",
                "crates/a/CLAUDE.md",
                "crates/b/Claude.md"
            ]
        );
        assert_eq!(std::fs::read_to_string(into.join("CLAUDE.md")).unwrap(), "rules");
        let rules = frozen_rules(&into).unwrap();
        assert!(rules.config.is_some() && rules.ignore.is_none());
        assert!(
            frozen_rules(&base.join("gone")).is_err(),
            "no rules are not the default ones"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    fn files(root: &Path) -> Vec<String> {
        matching(root, &["**".to_string()])
            .unwrap()
            .iter()
            .filter_map(|p| p.to_str().map(str::to_string))
            .collect()
    }

    #[test]
    fn a_listed_folder_goes_without_credentials_that_are_not_listed_on_their_own() {
        let base = std::env::temp_dir().join(format!("leitstand-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("repo");
        for path in [
            "config/app.toml",
            "config/.env",
            "config/secrets/token",
            "plain/readme.md",
            "keys/id_ed25519",
            "secrets/id_ed25519",
        ] {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), path).unwrap();
        }
        let copy = |list: &[&str], into: &str| {
            let list: Vec<String> = list.iter().map(|p| p.to_string()).collect();
            let into = base.join(into);
            std::fs::create_dir(&into).unwrap();
            for listed in &list {
                copy_listed(&root, &into, listed, &list).unwrap();
            }
            files(&into)
        };
        assert_eq!(copy(&["config", "plain"], "a"), ["config/app.toml", "plain/readme.md"]);
        assert_eq!(
            copy(&["config/.env", "config"], "b"),
            ["config/.env", "config/app.toml"],
            "a file named on its own goes along, whatever the order"
        );
        assert!(copy(&["keys"], "c").is_empty(), "a key goes only when named on its own");
        assert_eq!(
            copy(&["secrets"], "d"),
            ["secrets/id_ed25519"],
            "a folder named like credentials was confirmed as a whole"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_byte_for_byte_copy_keeps_links_as_a_clone_does() {
        let base = scratch("freeze-links");
        let from = base.join("repo/assets");
        std::fs::create_dir_all(from.join("icons")).unwrap();
        std::fs::write(from.join("icons/a.svg"), "a").unwrap();
        std::fs::write(base.join("outside"), "secret").unwrap();
        let links = [("icons", "same"), ("..", "icons/up"), ("../../outside", "out")];
        for (to, link) in links {
            symlink(to, from.join(link)).unwrap();
        }
        let into = base.join("plain");
        copy(&from, &into).unwrap();
        assert_eq!(std::fs::read_to_string(into.join("icons/a.svg")).unwrap(), "a");
        for (to, link) in links {
            assert_eq!(std::fs::read_link(into.join(link)).unwrap(), Path::new(to));
        }
    }

    /// A project, its worktree and a folder outside both, with a file in the last.
    fn places(name: &str) -> (Scratch, PathBuf, PathBuf, PathBuf) {
        let base = scratch(name);
        let (root, tree, outside) = (base.join("repo"), base.join("tree"), base.join("outside"));
        for folder in [&root, &tree, &outside] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(outside.join("theirs"), "theirs").unwrap();
        (base, root, tree, outside)
    }

    #[test]
    fn nothing_is_copied_through_a_link_out_of_the_worktree() {
        let (_base, root, tree, outside) = places("freeze-worktree-link");
        std::fs::create_dir_all(root.join("config/deep")).unwrap();
        std::fs::write(root.join("config/local.json"), "{}").unwrap();
        std::fs::write(root.join("config/deep/more.json"), "{}").unwrap();
        let copy = |listed: &str| copy_listed(&root, &tree, listed, &[listed.to_string()]);
        symlink(&outside, tree.join("config")).unwrap();
        for listed in ["config", "config/local.json", "config/deep"] {
            assert!(copy(listed).is_err(), "{listed}");
        }
        std::fs::remove_file(tree.join("config")).unwrap();
        std::fs::create_dir(tree.join("config")).unwrap();
        symlink(&outside, tree.join("config/deep")).unwrap();
        assert!(copy("config").is_err(), "a folder further down");
        assert_eq!(files(&outside), ["theirs"]);

        std::fs::remove_file(tree.join("config/deep")).unwrap();
        std::fs::create_dir(tree.join("real")).unwrap();
        symlink("../real", tree.join("config/deep")).unwrap();
        copy("config").unwrap();
        assert!(
            tree.join("real/more.json").exists(),
            "a link within the worktree is followed"
        );
    }

    #[test]
    fn nothing_is_copied_through_a_link_out_of_the_project() {
        let (_base, root, tree, outside) = places("freeze-project-link");
        std::fs::create_dir(root.join("config")).unwrap();
        symlink(&outside, root.join("shared")).unwrap();
        symlink(outside.join("theirs"), root.join("config/theirs")).unwrap();
        std::fs::write(root.join("config/.env"), "KEY=1").unwrap();
        for listed in ["shared", "shared/theirs", "config/theirs", "config"] {
            let refused = copy_listed(&root, &tree, listed, &[listed.to_string()]);
            assert!(refused.is_err(), "{listed}");
        }
        assert!(files(&tree).is_empty());
    }

    #[test]
    fn a_link_the_worktree_already_has_in_place_of_a_listed_file_stays() {
        let (_base, root, tree, outside) = places("freeze-kept-link");
        std::fs::write(root.join("local.json"), "{}").unwrap();
        symlink(outside.join("gone"), tree.join("local.json")).unwrap();
        copy_listed(&root, &tree, "local.json", &["local.json".to_string()]).unwrap();
        assert!(!outside.join("gone").exists());
    }
}
