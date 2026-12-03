//! The tests of a remote workspace (E216, stage 6): they run on its server once the user let the workspace run
//! programs there, never on this Mac in its copy, and the paths their output names are the copy's.

use std::rc::Rc;

use ide_ui_remote::Remote;

use super::*;

impl TestsPanel {
    /// Whether the panel may find and run tests: in a trusted folder of this Mac, or in a remote workspace the user
    /// let run programs on its server, which is asked for here when the user `asks` to run; otherwise it says why not.
    pub(super) fn may_run(&self, asks: bool) -> bool {
        may_run(
            self.ivars().remote.as_ref(),
            || crate::project::is_trusted(self.root()),
            asks,
            |text| self.say(text),
        )
    }

    /// What a run on the server needs, off the main thread; `None` for a folder of this Mac.
    pub(super) fn there(&self) -> Option<run::There> {
        Some(there(self.ivars().remote.as_ref()?, self.root()))
    }
}

/// Whether tests may run in the workspace of `remote`, or of this Mac where `trusted`; `say` hears why not.
fn may_run(remote: Option<&Rc<Remote>>, trusted: impl FnOnce() -> bool, asks: bool, say: impl FnOnce(&str)) -> bool {
    match remote {
        None if trusted() => true,
        None => {
            say(t("Tests nur in vertrauten Ordnern"));
            false
        }
        Some(remote) if remote.runs_there() => true,
        Some(remote) => {
            say(t("Tests laufen auf dem Server, sobald du das erlaubst"));
            if asks {
                remote.ask_run_there();
            }
            false
        }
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
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn tests_run_in_a_trusted_folder_of_this_mac_and_say_why_not_elsewhere() {
        let said = RefCell::new(Vec::new());
        assert!(may_run(
            None,
            || true,
            true,
            |text| said.borrow_mut().push(text.to_string())
        ));
        assert!(said.borrow().is_empty());
        assert!(!may_run(
            None,
            || false,
            true,
            |text| said.borrow_mut().push(text.to_string())
        ));
        assert_eq!(*said.borrow(), [t("Tests nur in vertrauten Ordnern")]);
    }

    #[test]
    fn a_remote_workspaces_tests_wait_for_the_users_yes_whatever_this_mac_trusts() {
        let dir = ide_core::testing::scratch("tests-panel-there");
        let workspace = crate::remote::testing::Workspace::new(&dir, "/srv/app");
        let remote = Some(&workspace.remote);
        for asks in [false, true] {
            let said = RefCell::new(Vec::new());
            assert!(!may_run(
                remote,
                || true,
                asks,
                |text| said.borrow_mut().push(text.to_string())
            ));
            assert_eq!(
                *said.borrow(),
                [t("Tests laufen auf dem Server, sobald du das erlaubst")]
            );
        }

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
