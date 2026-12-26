//! The tests of a remote workspace (E216, stage 6): they run on its server once the user let the workspace run
//! programs there, never on this Mac in its copy, and the paths their output names are the copy's.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_remote::Remote;
use objc2::DefinedClass;

use crate::flow::{Access, Around};
use crate::host::host;
use crate::panel::{TestsPanel, login_path};
use crate::run;

impl Around for TestsPanel {
    fn access(&self) -> Access {
        access(self.ivars().folder.remote(), || host().is_trusted(self.root()))
    }

    fn is_there(&self) -> bool {
        self.ivars().folder.remote().is_some()
    }

    fn scratch(&self, key: u64) -> PathBuf {
        match self.ivars().folder.remote() {
            Some(remote) => PathBuf::from(remote.mirror().scratch_there()),
            None => {
                let (app, window) = (std::process::id(), self.window().get());
                std::env::temp_dir().join(format!("dango-tests-{app}-{window}-{key}"))
            }
        }
    }

    fn path(&self) -> Option<String> {
        login_path()
    }
}

impl TestsPanel {
    /// What a run on the server needs, off the main thread; `None` for a folder of this Mac.
    pub(crate) fn there(&self) -> Option<run::There> {
        Some(there(self.ivars().folder.remote()?, self.root()))
    }
}

/// Whether tests may run in the workspace of `remote`, or of this Mac where `trusted`.
fn access(remote: Option<&Rc<Remote>>, trusted: impl FnOnce() -> bool) -> Access {
    match remote {
        None if trusted() => Access::Allowed,
        None => Access::Untrusted,
        Some(remote) if remote.runs_there() => Access::Allowed,
        Some(_) => Access::WaitsForServer,
    }
}

/// What a run on `remote`'s server needs for the copy the panel holds as `root`.
fn there(remote: &Remote, root: &Path) -> run::There {
    run::There {
        mirror: remote.mirror(),
        paths: remote.paths_here(root),
        root: root.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_run_in_a_trusted_folder_of_this_mac() {
        assert_eq!(access(None, || true), Access::Allowed);
        assert_eq!(access(None, || false), Access::Untrusted);
    }

    #[test]
    fn a_remote_workspaces_tests_wait_for_the_users_yes_whatever_this_mac_trusts() {
        let dir = ide_core::testing::scratch("tests-panel-there");
        let workspace = ide_remote_testing::Workspace::new(&dir, "/srv/app");
        assert_eq!(access(Some(&workspace.remote), || true), Access::WaitsForServer);

        let there = there(&workspace.remote, &workspace.remote.base);
        assert_eq!(there.root, workspace.remote.base);
        assert_eq!(there.mirror.root(), workspace.remote.base);
        assert_eq!(
            there.paths,
            ide_ui_remote::PathsHere::new(Vec::new(), &workspace.remote.base),
            "the copy does not know the folder there yet"
        );
    }
}
