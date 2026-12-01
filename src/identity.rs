//! The identity the app hands the shared crates at start (G2 in docs/phase-15.md), made from `ide_product`.

use ide_core::identity::Identity;

/// This build's identity; `bundle_id` is the running bundle's, so a debug build keeps its data apart from the release.
pub(crate) fn of_app(bundle_id: Option<String>) -> Identity {
    Identity {
        name: ide_product::NAME.into(),
        version: ide_product::VERSION.into(),
        bundle_id: bundle_id.unwrap_or_else(|| ide_product::BUNDLE_ID.into()),
        project_dir: ide_product::PROJECT_DIR.into(),
        previous_project_dirs: ide_product::PREVIOUS_PROJECT_DIRS
            .iter()
            .map(|dir| (*dir).to_string())
            .collect(),
        command: ide_product::COMMAND.into(),
        url_scheme: ide_product::URL_SCHEME.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The values users' data hangs on (R82); a change here strands settings, secrets and project settings.
    #[test]
    fn the_release_keeps_its_data_folders_keychain_and_project_folder() {
        let release = of_app(None);
        let home = Path::new("/Users/someone");
        assert_eq!(
            release.data_dir(home),
            Path::new("/Users/someone/Library/Application Support/local.agentide")
        );
        assert_eq!(
            release.cache_dir(home),
            Path::new("/Users/someone/Library/Caches/local.agentide")
        );
        assert_eq!(
            release.logs_dir(home),
            Path::new("/Users/someone/Library/Logs/local.agentide")
        );
        assert_eq!(release.keychain_service(), "local.agentide");
        assert_eq!(release.project_dir, ".dango");
        assert_eq!(release.previous_project_dirs, [".vibeedit"]);
        assert_eq!(release.name, "Dango");
        assert_eq!(release.command, "dango");
        assert_eq!(release.url_scheme, "dango");
        assert_eq!(release.version, ide_product::VERSION);
    }

    #[test]
    fn a_project_folder_of_the_old_name_is_still_read() {
        let root = std::env::temp_dir().join(format!("ide-app-identity-{}", std::process::id()));
        let release = of_app(None);
        assert_eq!(release.project_dir(&root), root.join(".dango"));
        std::fs::create_dir_all(root.join(".vibeedit")).unwrap();
        assert_eq!(release.project_dir(&root), root.join(".vibeedit"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_debug_build_keeps_its_data_apart() {
        let debug = of_app(Some("local.agentide.debug".into()));
        assert_eq!(debug.keychain_service(), "local.agentide.debug");
        assert!(debug.data_dir(Path::new("/h")).ends_with("local.agentide.debug"));
    }
}
