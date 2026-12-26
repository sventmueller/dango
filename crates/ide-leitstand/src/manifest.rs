//! The manifest of an order's inputs outside its tree (C69): the files copied into its worktree with a hash each, and
//! the state of path dependencies outside the repository, such as `../splat` beside Dango's own repository (R13).
//! Any change to one makes the evidence invalid. Everything here blocks.

use std::io;
use std::path::{Component, Path, PathBuf};

use ide_factory::evidence::{Manifest, ManifestEntry};
use sha2::{Digest, Sha256};

/// The hash of what `path` holds: a file's bytes, or for a folder the names, sizes and times of what it holds,
/// which is enough to see a change of `node_modules` without reading it whole. What the user may not read counts as
/// that, since the order's commands cannot read it either; any other failure leaves the hash unknown.
pub(super) fn hash(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    feed(path, Path::new(""), &mut hasher)?;
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Feeds `hasher` that a path is not there or may not be read, which is a state of its own.
fn absent(error: io::Error, hasher: &mut Sha256) -> io::Result<()> {
    match error.kind() {
        io::ErrorKind::NotFound => hasher.update(b"missing"),
        io::ErrorKind::PermissionDenied => hasher.update(b"unreadable"),
        _ => return Err(error),
    }
    Ok(())
}

fn feed(base: &Path, relative: &Path, hasher: &mut Sha256) -> io::Result<()> {
    // Joining an empty path adds a trailing slash, which a file's path does not survive.
    let path = if relative.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(relative)
    };
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(error) => return absent(error, hasher),
    };
    if meta.is_dir() {
        let entries = match std::fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) => return absent(error, hasher),
        };
        let mut names = entries
            .map(|entry| entry.map(|e| e.file_name()))
            .collect::<io::Result<Vec<_>>>()?;
        names.sort();
        for name in names {
            feed(base, &relative.join(name), hasher)?;
        }
    } else if relative.as_os_str().is_empty() {
        match std::fs::read(&path) {
            Ok(bytes) => hasher.update(&bytes),
            Err(error) => return absent(error, hasher),
        }
    } else {
        // A file dated before 1970 counts as of then; its size still tells most changes.
        let modified = meta
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        hasher.update(relative.to_string_lossy().as_bytes());
        hasher.update(meta.len().to_le_bytes());
        hasher.update(modified.to_le_bytes());
    }
    Ok(())
}

const MEASURING: &str = "measuring the worktrees of orders";

/// How many bytes the files below a folder take, counted step by step.
pub(super) struct Size {
    bytes: u64,
    /// The folders still to count.
    left: Vec<PathBuf>,
}

impl Size {
    /// How many folders one step counts.
    const STEP: usize = 256;

    pub(super) fn of(folder: PathBuf) -> Size {
        Size {
            bytes: 0,
            left: vec![folder],
        }
    }

    /// Counts some folders on; whether any are left.
    pub(super) fn step(&mut self) -> bool {
        for _ in 0..Size::STEP {
            let Some(folder) = self.left.pop() else { break };
            let entries = std::fs::read_dir(&folder);
            let Some(entries) = ide_core::diag::unless_missing(MEASURING, &folder, entries) else {
                continue;
            };
            // A build goes on in the worktrees meanwhile, so what is gone by now takes no space.
            for entry in entries.flatten() {
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => self.left.push(entry.path()),
                    Ok(kind) if kind.is_file() => self.bytes += entry.metadata().map_or(0, |m| m.len()),
                    _ => {}
                }
            }
        }
        !self.left.is_empty()
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }
}

/// The path dependencies outside `root` its build files name: `path = "../…"` in a `Cargo.toml` of the root or one
/// level below, and `file:../…` in its `package.json`.
pub(super) fn dependencies(root: &Path) -> io::Result<Vec<String>> {
    let mut manifests = vec![root.join("Cargo.toml")];
    for parent in ["crates", "packages"] {
        if let Some(entries) = there(std::fs::read_dir(root.join(parent)))? {
            for entry in entries {
                manifests.push(entry?.path().join("Cargo.toml"));
            }
        }
    }
    let cargo = regex::Regex::new(r#"path\s*=\s*"([^"]+)""#).map_err(io::Error::other)?;
    let mut found = Vec::new();
    for manifest in manifests {
        let Some(text) = there(std::fs::read_to_string(&manifest))? else {
            continue;
        };
        let folder = manifest.parent().unwrap_or(root);
        for captures in cargo.captures_iter(&text) {
            found.extend(outside(root, folder, &captures[1]));
        }
    }
    let npm = regex::Regex::new(r#""file:([^"]+)""#).map_err(io::Error::other)?;
    if let Some(text) = there(std::fs::read_to_string(root.join("package.json")))? {
        for captures in npm.captures_iter(&text) {
            found.extend(outside(root, root, &captures[1]));
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}

/// What was `read`, `None` where there is nothing at its path.
fn there<T>(read: io::Result<T>) -> io::Result<Option<T>> {
    match read {
        Ok(read) => Ok(Some(read)),
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
        Err(error) => Err(error),
    }
}

/// `path`, written in `folder`, relative to `root` when it leads out of it.
fn outside(root: &Path, folder: &Path, path: &str) -> Option<String> {
    let mut resolved = PathBuf::new();
    for component in folder.join(path).components() {
        match component {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => {}
            other => resolved.push(other),
        }
    }
    if resolved.starts_with(root) {
        return None;
    }
    let parent = root.parent()?;
    let below = resolved.strip_prefix(parent).ok()?;
    Some(format!("../{}", below.to_string_lossy()))
}

/// A dependency's state: its commit and a hash of its uncommitted changes, or of its files outside git.
fn state(git: &ide_git::Git, folder: &Path) -> ide_git::Result<String> {
    let repo = match git.discover(folder, ide_git::Policy::Trusted) {
        Ok(repo) => repo,
        Err(ide_git::Error::NotARepository { .. } | ide_git::Error::BareRepository { .. }) => return Ok(hash(folder)?),
        Err(error) => return Err(error),
    };
    let head = repo.head()?;
    let changes = match &head {
        Some(_) => {
            let mut hasher = Sha256::new();
            for diff in repo.diff_since("HEAD", &[] as &[PathBuf])? {
                hasher.update(diff.path().to_string_lossy().as_bytes());
                for line in diff.hunks.iter().flat_map(|h| &h.lines) {
                    hasher.update(&line.content);
                }
            }
            hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
        }
        None => hash(folder)?,
    };
    let head = head.map(|commit| commit.to_string()).unwrap_or_default();
    Ok(format!("{head} {changes}"))
}

/// The manifest of the order: `copied` hashed in the working copy at `root`, and the path dependencies' states.
pub(super) fn read(root: &Path, copied: &[String], git: &ide_git::Git) -> ide_git::Result<Manifest> {
    let mut entries = Vec::new();
    for path in copied {
        entries.push(ManifestEntry::Copied {
            path: path.clone(),
            hash: hash(&root.join(path))?,
        });
    }
    for path in dependencies(root)? {
        let state = state(git, &root.join(&path))?;
        entries.push(ManifestEntry::Dependency { state, path });
    }
    Ok(Manifest::new(entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_a_copied_file_or_folder_changes_its_hash() {
        let base = std::env::temp_dir().join(format!("leitstand-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("modules/a")).unwrap();
        std::fs::write(base.join(".env.local"), "A=1").unwrap();
        std::fs::write(base.join("modules/a/index.js"), "x").unwrap();
        let hash = |path: &str| hash(&base.join(path)).unwrap();
        let (file, folder) = (hash(".env.local"), hash("modules"));
        std::fs::write(base.join(".env.local"), "A=2").unwrap();
        std::fs::write(base.join("modules/a/more.js"), "y").unwrap();
        assert_ne!(hash(".env.local"), file);
        assert_ne!(hash("modules"), folder);
        let mut size = Size::of(base.to_path_buf());
        while size.step() {}
        assert!(size.bytes() >= 5);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn path_dependencies_outside_the_repository_are_found() {
        let base = std::env::temp_dir().join(format!("leitstand-deps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("dango");
        std::fs::create_dir_all(root.join("crates/a")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace.dependencies]\nsplat = { path = \"../splat/crates/x\" }\nown = { path = \"crates/a\" }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("crates/a/Cargo.toml"),
            "[dependencies]\nlow = { path = \"../../../lowspeak\" }\n",
        )
        .unwrap();
        assert_eq!(dependencies(&root).unwrap(), ["../lowspeak", "../splat/crates/x"]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
