//! The product's name and the identifiers its stored data hangs on, in one place for app, crates and build tool.
//!
//! The display name may change at any time. The identifiers below it name settings, keychain items and folders on
//! users' Macs; changing one of them after a release strands that data.

#![forbid(unsafe_code)]

/// What users read: menu titles, the About panel, the app bundle and the disk image.
pub const NAME: &str = "Dango";

/// The version of the release, from `[workspace.package]` of the workspace; the bundle's Info.plist carries the same.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The URL scheme the app answers, for sign-in callbacks.
pub const URL_SCHEME: &str = "dango";

/// The command the app installs for opening folders from a terminal.
pub const COMMAND: &str = "dango";

/// The bundle identifier; also the defaults domain, the keychain service and the name of the data folders.
///
/// ```
/// use ide_product::{BUNDLE_ID, NAME};
///
/// assert!(!BUNDLE_ID.to_lowercase().contains(&NAME.to_lowercase()));
/// ```
pub const BUNDLE_ID: &str = "local.agentide";

/// The product's repository on GitHub, where users report problems, suggest features and read the source.
pub const REPOSITORY: &str = "https://github.com/sventmueller/dango";

/// The token of the Homebrew Cask, which users install with; the disk image is named after `NAME`.
pub const CASK: &str = "dango";

/// The public half of the product's own EdDSA key, separate from the sibling apps', which every update Sparkle installs
/// must be signed with; its private half stays in the owner's login keychain under the account `BUNDLE_ID`, created
/// with Sparkle's `generate_keys --account <BUNDLE_ID>`. A notarized release requires that key to match.
pub const UPDATE_PUBLIC_KEY: &str = "7e5k+u8650uRidvnUWbtJTItzpDfrOVAubE+74OCEM8=";

/// Where the signed list of blocked connectors is, with its signature beside it under the same address and `.sig`; signed
/// with the private half of [`UPDATE_PUBLIC_KEY`] by `cargo xtask block-list`. While it is not to be had, connections
/// pause step by step.
pub const BLOCKED_CONNECTORS: &str = "https://sventmueller.github.io/dango-connectors/blocked-connectors.json";

/// The most bytes of that list a server reads.
pub const LONGEST_BLOCK_LIST: u64 = 256 * 1024;

/// The document that says who this app is to services that take its address as the id of a client. They know the app by
/// this address, so another one means signing in anew everywhere.
pub const CLIENT_DOCUMENT: &str = "https://sventmueller.github.io/dango-connectors/client.json";

/// The folder in a project that holds its settings for this app.
pub const PROJECT_DIR: &str = ".dango";

/// Earlier names of `PROJECT_DIR`, read when the current one is missing.
pub const PREVIOUS_PROJECT_DIRS: &[&str] = &[".vibeedit"];

/// The client id of the product's OAuth app on github.com, for signing in to CI through the browser (device flow).
/// Client ids are public. Empty until the app is registered, which leaves the browser login off.
pub const GITHUB_OAUTH_CLIENT_ID: &str = "";

pub const COMPANION_BUNDLE_ID: &str = "app.dango.companion";

/// The bundle id of the server app, a background app inside the Mac app's bundle; debug and selftest builds add their
/// variant.
pub const SERVER_BUNDLE_ID: &str = "app.dango.server";

/// The bundle id of the program that reads the user's messages, calendar, reminders and contacts, an app of its own inside
/// the Mac app's bundle; debug and selftest builds add their variant. macOS keeps the user's leave for them under it.
pub const SOURCES_BUNDLE_ID: &str = "app.dango.sources";

/// The name of that program, as the user finds it in System Settings in every language.
pub const SOURCES_NAME: &str = "Dango Mac-Quellen";

/// The bundle id of the program that uses other apps for agents, an app of its own inside the Mac app's bundle; debug and
/// selftest builds add their variant. macOS keeps the user's leave for that under it.
pub const CONTROL_BUNDLE_ID: &str = "app.dango.control";

/// The name of that program, as the user finds it in System Settings in every language.
pub const CONTROL_NAME: &str = "Dango Mac-Bedienung";

/// The owner's team at Apple, whose App IDs carry the iCloud container.
pub const TEAM_ID: &str = "R5F5FUKVSD";

/// The iCloud container the Mac app and the companion app share; Apple never lets it be renamed or deleted.
pub const ICLOUD_CONTAINER: &str = "iCloud.app.dango";

/// The application id of the product's OAuth application on gitlab.com, for signing in to CI through the browser
/// (authorization code with PKCE, public client). Empty until it is registered, which leaves the browser login off.
pub const GITLAB_COM_OAUTH_APPLICATION_ID: &str = "";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_do_not_carry_the_display_name() {
        assert!(!BUNDLE_ID.to_lowercase().contains(&NAME.to_lowercase()));
    }

    #[test]
    fn the_names_of_the_programs_with_rights_carry_the_products() {
        let family = |id: &'static str| id.rsplit_once('.').map(|(of, _)| of);
        for (name, id) in [(SOURCES_NAME, SOURCES_BUNDLE_ID), (CONTROL_NAME, CONTROL_BUNDLE_ID)] {
            assert!(name.starts_with(NAME));
            assert_eq!(family(id), family(SERVER_BUNDLE_ID));
        }
    }

    #[test]
    fn the_cask_token_is_what_homebrew_accepts() {
        assert!(!CASK.is_empty());
        assert!(
            CASK.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        );
    }

    #[test]
    fn the_project_folder_is_hidden_and_never_reused() {
        assert!(PROJECT_DIR.starts_with('.'));
        assert!(!PREVIOUS_PROJECT_DIRS.contains(&PROJECT_DIR));
    }

    #[test]
    fn the_version_is_the_one_of_the_workspace() {
        let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml")).unwrap();
        let section = manifest.split("[workspace.package]").nth(1).unwrap();
        let line = section.lines().find(|line| line.starts_with("version = ")).unwrap();
        assert_eq!(line, format!("version = \"{VERSION}\""));
    }
}
