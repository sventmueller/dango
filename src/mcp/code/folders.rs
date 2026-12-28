//! Where an agent's language tools may read and change files, by their real paths.

use std::path::{Component, Path, PathBuf};

use ide_mcp::link::Reason;

/// Where the agent works, and the project it is in, by their real paths; they differ for one with a worktree of its own.
pub(super) struct Folders {
    pub(super) cwd: PathBuf,
    pub(super) project: PathBuf,
}

/// The existing file `file` as the window of `project` names it, if it lies there or in `cwd`, where the agent works.
pub(in crate::mcp) fn shown(cwd: &Path, project: &Path, file: &Path) -> Result<PathBuf, Reason> {
    let folders = Folders::new(cwd, project);
    let real = folders.inside(file)?;
    if !real.is_file() {
        return Err(Reason::from(format!("{} is no file.", file.display())));
    }
    let named = [(&folders.project, project), (&folders.cwd, cwd)]
        .into_iter()
        .find_map(|(folder, named)| Some(named.join(real.strip_prefix(folder).ok()?)));
    Ok(named.unwrap_or(real))
}

impl Folders {
    pub(super) fn new(cwd: &Path, project: &Path) -> Folders {
        ide_core::main_guard::blocking("resolving the folders of an agent");
        let real = |folder: &Path| folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
        Folders {
            cwd: real(cwd),
            project: real(project),
        }
    }

    /// The real path of `file`, if it lies in one of them.
    pub(super) fn inside(&self, file: &Path) -> Result<PathBuf, Reason> {
        ide_core::main_guard::blocking("resolving a path an agent named");
        let real = file
            .canonicalize()
            .map_err(|_| format!("There is no file {}.", file.display()))?;
        if real.starts_with(&self.cwd) || real.starts_with(&self.project) {
            Ok(real)
        } else {
            Err(Reason::from(format!("{} is outside your project.", file.display())))
        }
    }

    /// `path` as the agent names it: from where it works, if it lies there.
    pub(super) fn display(&self, path: &Path) -> String {
        path.strip_prefix(&self.cwd).unwrap_or(path).display().to_string()
    }

    /// The real path of the file or folder `named` to move; its own name stays unresolved, so that a link itself moves.
    pub(super) fn source(&self, named: &Path) -> Result<PathBuf, Reason> {
        let missing = || Reason::from(format!("There is no file or folder {}.", named.display()));
        let (Some(name), Some(parent)) = (named.file_name(), named.parent()) else {
            return Err(missing());
        };
        ide_core::main_guard::blocking("resolving a path an agent named");
        let real = parent.canonicalize().map_err(|_| missing())?.join(name);
        real.symlink_metadata().map_err(|_| missing())?;
        self.movable(real, named)
    }

    /// The real path `named` gets once the file or folder `source` moves there; nothing may lie there, unless `source`
    /// itself does on a volume that ignores case.
    pub(super) fn target(&self, source: &Path, named: &Path) -> Result<PathBuf, Reason> {
        if named.components().any(|part| part == Component::ParentDir) {
            return Err("Name the new path without `..`.".into());
        }
        ide_core::main_guard::blocking("resolving a path an agent named");
        let unreadable = || format!("The folder of {} cannot be read.", named.display());
        let there = (named.ancestors().skip(1)).find(|above| above.symlink_metadata().is_ok());
        let there = there.ok_or_else(unreadable)?;
        let missing = named.strip_prefix(there).map_err(|_| unreadable())?;
        let real = there.canonicalize().map_err(|_| unreadable())?.join(missing);
        if real.symlink_metadata().is_ok() && !same_entry(source, &real) {
            let why = "exists already; nothing is overwritten. Name the whole new path, not only its folder.";
            return Err(Reason::from(format!("{} {why}", named.display())));
        }
        self.movable(real, named)
    }

    /// `real`, which the agent `named`, if it lies in one of the folders and in none of git's.
    fn movable(&self, real: PathBuf, named: &Path) -> Result<PathBuf, Reason> {
        let below = [&self.cwd, &self.project]
            .into_iter()
            .find_map(|folder| real.strip_prefix(folder).ok())
            .filter(|below| !below.as_os_str().is_empty());
        let Some(below) = below else {
            return Err(Reason::from(format!("{} is outside your project.", named.display())));
        };
        if below
            .components()
            .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
        {
            return Err(Reason::from(format!("{} belongs to git.", named.display())));
        }
        Ok(real)
    }
}

/// Whether `a` and `b` are one entry of a folder, written in other capitals.
fn same_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    ide_core::main_guard::blocking("comparing two names of a file");
    let entry = |path: &Path| path.symlink_metadata().map(|meta| (meta.dev(), meta.ino()));
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    a != b && lower(a) == lower(b) && entry(a).is_ok_and(|a| entry(b).is_ok_and(|b| a == b))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::mcp::code) fn folders(name: &str) -> (PathBuf, Folders) {
        let base = ide_core::testing::scratch(name).canonicalize().unwrap();
        let project = base.join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("a.rs"), "fn a() {}\n    let 😀 = a();\n").unwrap();
        std::fs::write(base.join("secret"), "x").unwrap();
        let folders = Folders {
            cwd: project.clone(),
            project,
        };
        (base, folders)
    }

    #[test]
    fn a_link_does_not_lead_out_of_the_project() {
        let (base, folders) = folders("mcp-code-inside");
        let project = &folders.project;
        std::os::unix::fs::symlink(base.join("secret"), project.join("link")).unwrap();
        assert_eq!(folders.inside(&project.join("a.rs")), Ok(project.join("a.rs")));
        assert!(folders.inside(&project.join("link")).is_err());
        assert!(folders.inside(&project.join("../secret")).is_err());
        assert!(folders.inside(&project.join("none")).is_err());
    }

    #[test]
    fn a_file_is_shown_by_the_name_its_window_has_for_it() {
        let (base, folders) = folders("mcp-code-shown");
        let named = base.join("named");
        std::os::unix::fs::symlink(&folders.project, &named).unwrap();
        let shown = |file: PathBuf| shown(&named, &named, &file);
        assert_eq!(shown(folders.project.join("a.rs")), Ok(named.join("a.rs")));
        assert_eq!(shown(named.join("./a.rs")), Ok(named.join("a.rs")));
        assert!(shown(named.join("../secret")).is_err());
        assert!(shown(named.clone()).is_err());
    }

    #[test]
    fn a_move_goes_to_a_free_path_of_the_project_only() {
        let (base, folders) = folders("mcp-code-target");
        let project = folders.project.clone();
        std::fs::write(project.join("b.rs"), "").unwrap();
        std::fs::create_dir(project.join(".git")).unwrap();
        std::os::unix::fs::symlink(&base, project.join("out")).unwrap();
        let source = folders.source(&project.join("a.rs")).unwrap();
        let target = |to: &str| folders.target(&source, &project.join(to));
        assert_eq!(target("new/deep/c.rs"), Ok(project.join("new/deep/c.rs")));
        assert!(target("b.rs").is_err(), "never overwrites");
        assert!(target("a.rs").is_err(), "the same path");
        assert!(target("out/c.rs").is_err(), "a link leads out of the project");
        assert!(target("../c.rs").is_err());
        assert!(target(".git/hooks/c").is_err());
        if project.join("A.rs").exists() {
            assert_eq!(target("A.rs"), Ok(project.join("A.rs")), "only the case changes");
        }
    }

    #[test]
    fn a_link_moves_itself_and_the_project_never_does() {
        let (base, folders) = folders("mcp-code-source");
        let link = folders.project.join("link");
        std::os::unix::fs::symlink(base.join("secret"), &link).unwrap();
        assert_eq!(folders.source(&link), Ok(link));
        assert!(folders.source(&folders.project).is_err());
        assert!(folders.source(&base.join("secret")).is_err());
        assert!(folders.source(&folders.project.join("none")).is_err());
    }
}
