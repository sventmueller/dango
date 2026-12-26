//! What `[worktree]` of a project's workflow file asks for a worktree made outside the factory, as for a thread
//! (E573), so a project keeps its setup in one place.

use std::io;
use std::path::Path;

use ide_core::explain::Explained;
use ide_factory::workflow::rules::{Confirmations, Rules};
use ide_factory::workflow::{UserDefaults, WORKFLOW_FILE, parse};

use super::{clock, freeze, store};

/// The files a new worktree gets from the working copy and the command that sets it up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeSetup {
    copy: Vec<String>,
    command: Option<String>,
}

impl WorktreeSetup {
    /// What the workflow file of the working copy `root` asks, nothing without one; files with credentials only when
    /// the user confirmed them on this Mac (C50). An error says why the file cannot be read. Blocks.
    pub fn of(root: &Path) -> Result<WorktreeSetup, Explained> {
        let (confirmed, _) = store::load_confirmations(&store::project(&store::base(), root), clock::wall_now());
        WorktreeSetup::read(root, &confirmed)
    }

    fn read(root: &Path, confirmed: &Confirmations) -> Result<WorktreeSetup, Explained> {
        let text = match std::fs::read_to_string(root.join(WORKFLOW_FILE)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(WorktreeSetup::default()),
            Err(error) => return Err(Explained::of(&error)),
            Ok(text) => text,
        };
        let parsed = parse(&text).map_err(|errors| {
            let first = errors
                .first()
                .map(crate::model::words::workflow_error)
                .unwrap_or_default();
            Explained(format!("{WORKFLOW_FILE}: {first}"))
        })?;
        let rules = Rules::new(&UserDefaults::default(), Some(&parsed.workflow), confirmed);
        Ok(WorktreeSetup {
            copy: rules.copy().to_vec(),
            command: rules.setup().map(str::to_string),
        })
    }

    /// The line `/bin/sh` runs in the worktree.
    pub fn command(&self) -> Option<&str> {
        self.command.as_deref()
    }

    /// Copies the files from the working copy `root` into the worktree `tree`, which keeps what it has; one that is
    /// not there is left out. Blocks.
    pub fn copy_into(&self, root: &Path, tree: &Path) -> io::Result<()> {
        for path in self.copy.iter().filter(|path| root.join(path).exists()) {
            freeze::copy_listed(root, tree, path, &self.copy)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use ide_core::testing::scratch;

    use super::*;

    #[test]
    fn a_worktree_gets_the_listed_files_and_the_command_but_no_unconfirmed_credentials() {
        let dir = scratch("worktree-setup");
        let (root, tree) = (dir.join("root"), dir.join("tree"));
        for folder in [&root, &tree] {
            std::fs::create_dir_all(folder).unwrap();
        }
        assert_eq!(
            WorktreeSetup::read(&root, &Confirmations::default()),
            Ok(WorktreeSetup::default())
        );
        let file = root.join(WORKFLOW_FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "version = 1\n[worktree]\ncopy = [\"local.json\", \".env\", \"gone\"]\nsetup = \"make deps\"\n",
        )
        .unwrap();
        std::fs::write(root.join("local.json"), "{}").unwrap();
        std::fs::write(root.join(".env"), "KEY=1").unwrap();
        let setup = WorktreeSetup::read(&root, &Confirmations::default()).unwrap();
        assert_eq!(setup.command(), Some("make deps"));
        setup.copy_into(&root, &tree).unwrap();
        assert_eq!(std::fs::read_to_string(tree.join("local.json")).unwrap(), "{}");
        assert!(!tree.join(".env").exists());
    }

    #[test]
    fn a_workflow_file_that_cannot_be_read_says_why() {
        let root = scratch("worktree-setup-broken");
        let file = root.join(WORKFLOW_FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "version = [").unwrap();
        let why = WorktreeSetup::read(&root, &Confirmations::default()).unwrap_err();
        assert!(why.0.starts_with(WORKFLOW_FILE), "{why}");
    }
}
