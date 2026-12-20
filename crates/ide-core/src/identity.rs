//! Which product the crates work for (G2 in docs/phase-15.md): the app hands its identity over once at start, so a
//! crate that two apps share names no product and never writes into the other app's data.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The product the crates serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// What users read, in messages, client names sent to agents and servers, git authors and `TERM_PROGRAM`.
    pub name: String,
    /// The product's version, also the value of `TERM_PROGRAM_VERSION`.
    pub version: String,
    /// The bundle identifier: the defaults domain, the keychain service and the name of the data folders.
    pub bundle_id: String,
    /// The folder in a project that holds its settings for this app, such as `.app`.
    pub project_dir: String,
    /// Earlier names of `project_dir`, read when the current one is missing.
    pub previous_project_dirs: Vec<String>,
    /// The command the app installs for opening folders from a terminal.
    pub command: String,
    /// The URL scheme the app answers.
    pub url_scheme: String,
}

impl Identity {
    /// The identity of a test or a tool that no app set one for.
    fn fallback() -> Identity {
        Identity {
            name: "ide".into(),
            version: "0.0.0".into(),
            bundle_id: "local.ide-crates".into(),
            project_dir: ".ide".into(),
            previous_project_dirs: Vec::new(),
            command: "ide".into(),
            url_scheme: "ide".into(),
        }
    }

    /// The keychain service the product's secrets are kept under.
    pub fn keychain_service(&self) -> &str {
        &self.bundle_id
    }

    /// Settings, sessions and anything else that must survive: `<home>/Library/Application Support/<bundle id>`, on
    /// Linux `<home>/.local/share/<bundle id>`.
    pub fn data_dir(&self, home: &Path) -> PathBuf {
        home.join(platform::DATA).join(&self.bundle_id)
    }

    /// What can be rebuilt: `<home>/Library/Caches/<bundle id>`, on Linux `<home>/.cache/<bundle id>`.
    pub fn cache_dir(&self, home: &Path) -> PathBuf {
        home.join(platform::CACHES).join(&self.bundle_id)
    }

    /// Logs that stay on this machine: `<home>/Library/Logs/<bundle id>`, on Linux `<home>/.local/state/<bundle id>`.
    pub fn logs_dir(&self, home: &Path) -> PathBuf {
        home.join(platform::LOGS).join(&self.bundle_id)
    }

    /// The folder of the project at `root` with its own settings, at its current name or, if only that exists, an
    /// earlier one.
    pub fn project_dir(&self, root: &Path) -> PathBuf {
        let current = root.join(&self.project_dir);
        if current.exists() {
            return current;
        }
        self.previous_project_dirs
            .iter()
            .map(|name| root.join(name))
            .find(|dir| dir.exists())
            .unwrap_or(current)
    }
}

static IDENTITY: OnceLock<Identity> = OnceLock::new();

/// Makes `identity` the product of this process; only the first call counts.
pub fn set_identity(identity: Identity) {
    let _ = IDENTITY.set(identity);
}

/// The product of this process, or a neutral one in tests and tools that set none.
pub fn identity() -> &'static Identity {
    IDENTITY.get_or_init(Identity::fallback)
}

#[cfg(target_vendor = "apple")]
mod platform {
    pub(super) const DATA: &str = "Library/Application Support";
    pub(super) const CACHES: &str = "Library/Caches";
    pub(super) const LOGS: &str = "Library/Logs";
}

#[cfg(not(target_vendor = "apple"))]
mod platform {
    pub(super) const DATA: &str = ".local/share";
    pub(super) const CACHES: &str = ".cache";
    pub(super) const LOGS: &str = ".local/state";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_named_after_the_bundle_id() {
        let id = Identity::fallback();
        let home = Path::new("/home/someone");
        let [data, caches, logs] = if cfg!(target_vendor = "apple") {
            ["Library/Application Support", "Library/Caches", "Library/Logs"]
        } else {
            [".local/share", ".cache", ".local/state"]
        };
        assert_eq!(id.data_dir(home), home.join(data).join("local.ide-crates"));
        assert_eq!(id.cache_dir(home), home.join(caches).join("local.ide-crates"));
        assert_eq!(id.logs_dir(home), home.join(logs).join("local.ide-crates"));
        assert_eq!(id.keychain_service(), "local.ide-crates");
    }

    #[test]
    fn a_project_folder_falls_back_to_an_earlier_name_only_when_that_one_exists() {
        let root = std::env::temp_dir().join(format!("ide-core-identity-{}", std::process::id()));
        let id = Identity {
            previous_project_dirs: vec![".old".into()],
            ..Identity::fallback()
        };
        assert_eq!(id.project_dir(&root), root.join(".ide"));
        std::fs::create_dir_all(root.join(".old")).unwrap();
        assert_eq!(id.project_dir(&root), root.join(".old"));
        std::fs::create_dir_all(root.join(".ide")).unwrap();
        assert_eq!(id.project_dir(&root), root.join(".ide"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
