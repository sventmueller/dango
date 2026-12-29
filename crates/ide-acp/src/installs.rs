//! The installed agents in the app's data folder, each with its current and its previous version.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use ide_core::diag::unless_missing;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    pub version: String,
    /// The program, relative to the version's folder.
    pub program: PathBuf,
    pub args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
    /// Whether it was installed as a combination verified with this build.
    pub verified: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct State {
    current: Option<Installed>,
    previous: Option<Installed>,
}

/// The installed agents: `<root>/<id>/<version>/` and a `state.json` per agent naming the current and the previous
/// version.
#[derive(Debug, Clone)]
pub struct Installs {
    root: PathBuf,
}

impl Installs {
    pub fn new(root: impl Into<PathBuf>) -> Installs {
        Installs { root: root.into() }
    }

    /// The app's agents folder.
    pub fn default_root() -> PathBuf {
        ide_core::data_dir().join("agents")
    }

    pub(crate) fn folder(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    pub(crate) fn version_folder(&self, id: &str, version: &str) -> PathBuf {
        self.folder(id).join(version)
    }

    /// Where what was installed as `version` waits while that version is installed again. The new one is not built
    /// beside it, as the scripts uv writes name their own folder and so cannot be moved.
    fn aside(&self, id: &str, version: &str) -> PathBuf {
        self.folder(id).join(format!(".replaced-{version}"))
    }

    /// Makes room for installing `version` of agent `id` anew; recording the new one removes the old, and `put_back`
    /// brings it back. One that waits already is the last whole one, as the attempt after it never ended.
    pub(crate) fn set_aside(&self, id: &str, version: &str) -> io::Result<()> {
        let (folder, aside) = (self.version_folder(id, version), self.aside(id, version));
        match (folder.exists(), aside.exists()) {
            (false, _) => Ok(()),
            (true, true) => fs::remove_dir_all(&folder),
            (true, false) => fs::rename(&folder, &aside),
        }
    }

    /// Installing `version` of agent `id` failed: what it left goes, and what was there before is back.
    pub(crate) fn put_back(&self, id: &str, version: &str) {
        let (folder, aside) = (self.version_folder(id, version), self.aside(id, version));
        unless_missing("removing a failed installation", &folder, fs::remove_dir_all(&folder));
        unless_missing("keeping the installed version", &aside, fs::rename(&aside, &folder));
    }

    /// What `state.json` of agent `id` names; an error when it holds something else, which then stays as it is, as
    /// does every version folder, since one of them is what a rollback needs.
    pub(crate) fn state(&self, id: &str) -> io::Result<State> {
        let state = ide_core::atomic_write::read_json(&self.folder(id).join("state.json"));
        if let Err(error) = &state {
            ide_core::diag::report("reading an agent's installed versions", error);
        }
        Ok(state?.unwrap_or_default())
    }

    fn save(&self, id: &str, state: &State) -> io::Result<()> {
        ide_core::atomic_write::write_json(&self.folder(id).join("state.json"), state)
    }

    /// The version in use and its program's full path.
    pub fn current(&self, id: &str) -> Option<(Installed, PathBuf)> {
        let installed = self.state(id).ok()?.current?;
        let program = self.version_folder(id, &installed.version).join(&installed.program);
        program.is_file().then_some((installed, program))
    }

    /// The version used before the last update, which `rollback` returns to.
    pub fn previous(&self, id: &str) -> Option<Installed> {
        self.state(id)
            .ok()?
            .previous
            .filter(|p| self.version_folder(id, &p.version).is_dir())
    }

    /// Goes back to the previous version; the one left becomes the previous, so the step can be undone.
    pub fn rollback(&self, id: &str) -> io::Result<Installed> {
        let state = self.state(id)?;
        let previous = self
            .previous(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no previous version"))?;
        self.save(
            id,
            &State {
                current: Some(previous.clone()),
                previous: state.current,
            },
        )?;
        Ok(previous)
    }

    /// Removes every version of agent `id` the app installed; what the agent itself keeps elsewhere, such as its
    /// sign-in, stays. The state goes first, so a removal that fails halfway leaves no version in use.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        let mut parts = Path::new(id).components();
        if !matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{id} leaves its folder"),
            ));
        }
        let folder = self.folder(id);
        for gone in [fs::remove_file(folder.join("state.json")), fs::remove_dir_all(&folder)] {
            match gone {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Makes `installed` the current version, keeps the one before as the previous and removes any older one.
    pub(crate) fn record(&self, id: &str, installed: Installed) -> io::Result<()> {
        let state = self.state(id)?;
        let previous = match state.current {
            Some(current) if current.version != installed.version => Some(current),
            _ => state.previous.filter(|p| p.version != installed.version),
        };
        let keep: Vec<String> = [Some(&installed), previous.as_ref()]
            .into_iter()
            .flatten()
            .map(|i| i.version.clone())
            .collect();
        self.save(
            id,
            &State {
                current: Some(installed),
                previous,
            },
        )?;
        if let Err(error) = self.remove_all_but(id, &keep) {
            ide_core::diag::report("removing an agent's older versions", error);
        }
        Ok(())
    }

    pub(crate) fn remove_all_but(&self, id: &str, keep: &[String]) -> io::Result<()> {
        for old in fs::read_dir(self.folder(id))? {
            let old = old?;
            let name = old.file_name().to_string_lossy().into_owned();
            if old.path().is_dir() && !keep.contains(&name) {
                fs::remove_dir_all(old.path())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(installs: &Installs, id: &str, version: &str) {
        let folder = installs.version_folder(id, version);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("agent"), "").unwrap();
        let installed = Installed {
            version: version.into(),
            program: "agent".into(),
            args: Vec::new(),
            env: Vec::new(),
            verified: false,
        };
        installs.record(id, installed).unwrap();
    }

    #[test]
    fn removing_an_agent_takes_all_its_versions_and_leaves_the_others() {
        let dir = ide_core::testing::scratch("acp-remove");
        let installs = Installs::new(dir.join("agents"));
        install(&installs, "one", "1.0.0");
        install(&installs, "one", "1.1.0");
        install(&installs, "two", "2.0.0");
        installs.remove("one").unwrap();
        assert!(installs.current("one").is_none() && installs.previous("one").is_none());
        assert!(!installs.folder("one").exists());
        assert!(installs.current("two").is_some());
        installs.remove("one").unwrap();
    }

    #[test]
    fn an_id_that_is_no_folder_name_removes_nothing() {
        let dir = ide_core::testing::scratch("acp-remove-id");
        let installs = Installs::new(dir.join("agents"));
        install(&installs, "one", "1.0.0");
        for id in ["", ".", "..", "one/1.0.0", "/tmp"] {
            assert!(installs.remove(id).is_err(), "{id:?}");
        }
        assert!(installs.current("one").is_some());
    }
}
