//! The one folder that is no project for anybody (docs/phase-43.md, E620, E649): no workspace, tab, report or trust
//! gets hold of it, by whatever spelling or link a path leads there.

use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use splat_i18n::t;

use crate::kept::Kept;

/// The folder set apart, once there is one.
#[derive(Default)]
pub(crate) struct Apart(OnceLock<PathBuf>);

impl Apart {
    /// Sets `folder` apart for good, and says whether it is the first.
    pub(crate) fn keep(&self, folder: &Path) -> bool {
        let (found, rest) = nearest(folder);
        self.0.set(found.join(rest)).is_ok()
    }

    /// Whether `path` leads to the folder or into it, also where the last parts of `path` do not exist yet.
    pub(crate) fn holds(&self, path: &Path) -> bool {
        let Some(folder) = self.0.get() else { return false };
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let own = place_on_disk(folder);
        [nearest(&path), nearest(&plain(&path))].iter().any(|(found, rest)| {
            let whole = found.join(rest);
            is_inside(&whole, folder) || (own.is_some() && found.ancestors().any(|above| place_on_disk(above) == own))
        })
    }

    /// Takes out of `kept` what an earlier or damaged state has of the folder.
    pub(crate) fn clear(&self, kept: &mut Kept) {
        kept.workspaces.retain(|workspace| !self.holds(&workspace.folder));
    }
}

/// Why nothing opens or starts in the folder set apart.
pub fn set_apart() -> &'static str {
    t("Diesen Ordner nutzt der Server selbst, er ist kein Projekt.")
}

/// The nearest folder above or at `path` that exists, resolved, and what of `path` lies below it.
fn nearest(path: &Path) -> (PathBuf, PathBuf) {
    path.ancestors()
        .find_map(|above| {
            let found = std::fs::canonicalize(above).ok()?;
            let rest = path.strip_prefix(above).unwrap_or(Path::new(""));
            Some((found, rest.to_path_buf()))
        })
        .unwrap_or_else(|| (path.to_path_buf(), PathBuf::new()))
}

/// `path` with its `..` taken out by name, as a program that tidies a path before it uses it does.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            part => plain.push(part),
        }
    }
    plain
}

/// Whether `path` is `folder` or lies in it by name, for while the folder itself is gone; the case of letters says
/// nothing on a Mac's disk.
fn is_inside(path: &Path, folder: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(folder))
}

/// What the disk knows a folder by, however it is spelled.
fn place_on_disk(folder: &Path) -> Option<(u64, u64)> {
    match std::fs::metadata(folder) {
        Ok(found) => Some((found.dev(), found.ino())),
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                ide_core::diag::report("comparing a folder with the server's own", error);
            }
            None
        }
    }
}

#[cfg(test)]
mod tests;
