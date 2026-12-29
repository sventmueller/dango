//! Which folder's servers an agent asks.

use std::path::{Path, PathBuf};

/// The project an agent works in and the folder whose servers answer it, by their real paths: the project's, or the
/// agent's own checkout of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) project: PathBuf,
    pub(crate) folder: PathBuf,
}

impl Place {
    pub(crate) fn of(project: &Path, cwd: &Path) -> Place {
        let (project, cwd) = (real(project), real(cwd));
        let folder = if cwd.starts_with(&project) {
            // A checkout inside the project has its own roots, which a search up to the project's folder would miss.
            cwd.ancestors()
                .take_while(|folder| folder.starts_with(&project))
                .find(|folder| folder.join(".git").exists())
                .unwrap_or(&project)
                .to_path_buf()
        } else {
            cwd
        };
        Place { project, folder }
    }

    /// Whether what happens to `folder` concerns this place.
    pub(crate) fn meets(&self, folder: &Path) -> bool {
        meets(&self.project, folder) || meets(&self.folder, folder)
    }

    /// The folder for a file that may lie outside the agent's checkout, in the project itself.
    pub(crate) fn holding(&self, file: &Path) -> &Path {
        if file.starts_with(&self.folder) {
            &self.folder
        } else {
            &self.project
        }
    }
}

/// Whether one of the folders `a` and `b` holds the other.
pub(crate) fn meets(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

pub(crate) fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkout_has_its_own_servers_and_a_subfolder_those_of_the_project() {
        let scratch = ide_core::testing::scratch("code-place");
        let base = real(scratch.path());
        let project = base.join("shop");
        let inside = project.join(".worktrees/fix");
        let outside = base.join("shop-fix");
        for folder in [&project.join(".git"), &project.join("web/src"), &inside, &outside] {
            std::fs::create_dir_all(folder).expect("a folder");
        }
        std::fs::write(inside.join(".git"), "gitdir: elsewhere\n").expect("a file");
        let folder = |cwd: &Path| Place::of(&project, cwd).folder;
        assert_eq!(folder(&project.join("web/src")), project);
        assert_eq!(folder(&inside), inside);
        assert_eq!(folder(&outside), outside);
        let place = Place::of(&project, &outside);
        assert_eq!(place.holding(&project.join("a.rs")), project);
        assert!(place.meets(&project) && place.meets(&outside.join("deep")) && !place.meets(&base.join("other")));
    }
}
