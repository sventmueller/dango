//! A git repository a task works on.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Shell;

/// A repository and the environment its git commands get.
pub(crate) struct Git {
    dir: PathBuf,
    pub(crate) env: Vec<(String, String)>,
}

impl Git {
    pub(crate) fn at(dir: &Path) -> Git {
        Git {
            dir: dir.to_path_buf(),
            env: Vec::new(),
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(&self.dir)
            .args(args)
            .envs(self.env.iter().map(|(key, value)| (key, value)));
        cmd
    }

    pub(crate) fn output(&self, sh: &mut dyn Shell, args: &[&str]) -> Result<String, String> {
        sh.stdout(&mut self.command(args))
    }

    /// The checkout `name` beside this one, with the same environment.
    pub(crate) fn sibling(&self, name: &str) -> Git {
        self.elsewhere(&self.dir.join("..").join(name))
    }

    /// The repository or folder `dir` with the same environment.
    pub(crate) fn elsewhere(&self, dir: &Path) -> Git {
        Git {
            dir: dir.to_path_buf(),
            env: self.env.clone(),
        }
    }

    /// The object `args` name, such as `HEAD`.
    pub(crate) fn object(&self, sh: &mut dyn Shell, args: &[&str]) -> Result<String, String> {
        let name = self.output(sh, args)?;
        let name = name.trim();
        if is_object_name(name) {
            Ok(name.to_string())
        } else {
            Err(format!("git {} printed {name:?}, not an object name", args.join(" ")))
        }
    }
}

/// A full SHA-1 or SHA-256 object name.
pub(crate) fn is_object_name(name: &str) -> bool {
    matches!(name.len(), 40 | 64) && name.bytes().all(|b| b.is_ascii_hexdigit())
}
