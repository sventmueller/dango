//! The debug app with iCloud: signed with the team's Apple Development certificate and the development profile that
//! grants it the CloudKit container on this Mac, which the local signing certificate cannot carry.

use std::path::{Path, PathBuf};
use std::process::Command;

use ide_product::{ICLOUD_CONTAINER, TEAM_ID};

use crate::*;

/// The development profile of the debug app from the developer portal, valid on the Macs registered in it.
fn profile() -> PathBuf {
    root().join("assets/provisioning/debug.provisionprofile")
}

/// The Developer ID profile of the distributed app, valid on every Mac.
fn release_profile() -> PathBuf {
    root().join("assets/provisioning/release.provisionprofile")
}

/// The development profile of the debug build's server app, an App ID of its own under `app.dango`.
fn server_profile() -> PathBuf {
    root().join("assets/provisioning/server-debug.provisionprofile")
}

/// The Developer ID profile of the distributed server app.
fn server_release_profile() -> PathBuf {
    root().join("assets/provisioning/server-release.provisionprofile")
}

/// The development profile of the debug build's program that reads the Mac's sources, an App ID of its own.
fn sources_profile() -> PathBuf {
    root().join("assets/provisioning/sources-debug.provisionprofile")
}

/// The Developer ID profile of the distributed one.
fn sources_release_profile() -> PathBuf {
    root().join("assets/provisioning/sources-release.provisionprofile")
}

/// What a signature grants the app and its server app of iCloud: the profile each bundle embeds and the CloudKit
/// environment, which must be the iPhone app's for them to see each other's records.
pub(crate) struct Grant {
    profile: PathBuf,
    server_profile: PathBuf,
    /// The profile of the program that reads the Mac's sources, which has no iCloud: only with one does macOS keep
    /// its choice of chats away from other programs.
    pub(crate) sources_profile: PathBuf,
    production: bool,
    production_push: bool,
}

impl Grant {
    /// The debug profiles grant either CloudKit environment and development push notifications.
    pub(crate) fn debug(production: bool) -> Grant {
        Grant {
            profile: profile(),
            server_profile: server_profile(),
            sources_profile: sources_profile(),
            production,
            production_push: false,
        }
    }

    /// The distributed app's, in the production environment the iPhone app on a phone uses.
    pub(crate) fn release() -> Grant {
        Grant {
            profile: release_profile(),
            server_profile: server_release_profile(),
            sources_profile: sources_release_profile(),
            production: true,
            production_push: true,
        }
    }

    /// Puts the profile into `app`, which must happen before it is signed, and returns the app's entitlements.
    pub(crate) fn embed(&self, app: &Path, keys: &[&str], bundle_id: &str) -> Result<String, String> {
        self.embed_in(&self.profile, app, keys, bundle_id)
    }

    /// `embed` for the server app at `server`, with its own profile.
    pub(crate) fn embed_server(&self, server: &Path, keys: &[&str], bundle_id: &str) -> Result<String, String> {
        self.embed_in(&self.server_profile, server, keys, bundle_id)
    }

    fn embed_in(&self, profile: &Path, bundle: &Path, keys: &[&str], bundle_id: &str) -> Result<String, String> {
        files::copy(profile, bundle.join("Contents/embedded.provisionprofile"))?;
        Ok(entitlements_plist_with_icloud(
            keys,
            bundle_id,
            self.production,
            self.production_push,
        ))
    }
}

/// The hash of the only Apple Development identity in the login keychain, the certificate the profile names.
pub(crate) fn development_identity(sh: &mut dyn Shell) -> Result<String, String> {
    let listed = sh.stdout(Command::new("security").args(["find-identity", "-v", "-p", "codesigning"]))?;
    match development_identities(&listed).as_slice() {
        [hash] => Ok((*hash).to_string()),
        [] => {
            Err("no \"Apple Development: …\" identity in the keychain; iCloud needs the one the profile names".into())
        }
        _ => Err(
            "several \"Apple Development: …\" identities in the keychain; keep only the one the profile names".into(),
        ),
    }
}

/// Its certificate's name carries the person's id rather than the team's, so the team cannot pick it.
fn development_identities(listed: &str) -> Vec<&str> {
    listed
        .lines()
        .filter_map(|line| {
            let (_, entry) = line.trim().split_once(") ")?;
            let (hash, label) = entry.split_once(' ')?;
            label.starts_with("\"Apple Development: ").then_some(hash)
        })
        .collect()
}

/// `entitlements_plist` with what the profile grants for CloudKit.
fn entitlements_plist_with_icloud(keys: &[&str], bundle_id: &str, production: bool, production_push: bool) -> String {
    let environment = if production { "Production" } else { "Development" };
    let push = if production_push { "production" } else { "development" };
    let flags: String = keys
        .iter()
        .map(|key| format!("\t<key>{key}</key>\n\t<true/>\n"))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
{flags}	<key>com.apple.application-identifier</key>
	<string>{TEAM_ID}.{bundle_id}</string>
	<key>com.apple.developer.team-identifier</key>
	<string>{TEAM_ID}</string>
	<key>com.apple.developer.icloud-container-identifiers</key>
	<array>
		<string>{ICLOUD_CONTAINER}</string>
	</array>
	<key>com.apple.developer.icloud-services</key>
	<array>
		<string>CloudKit</string>
	</array>
	<key>com.apple.developer.icloud-container-environment</key>
	<string>{environment}</string>
	<key>com.apple.developer.aps-environment</key>
	<string>{push}</string>
</dict>
</plist>
"#
    )
}

/// The profile lies at `path` and grants `bundle_id` the container.
#[cfg(test)]
fn grants(path: &std::path::Path, bundle_id: &str) -> bool {
    let bytes = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    text.contains(&format!("{TEAM_ID}.{bundle_id}<")) && text.contains(ICLOUD_CONTAINER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_development_identity_is_found_among_other_identities() {
        let listed = "  1) AAAA \"Apple Development: Someone (N387WGNX27)\"\n  2) BBBB \"Developer ID Application: \
                      Someone (R5F5FUKVSD)\"\n     2 valid identities found\n";
        assert_eq!(development_identities(listed), ["AAAA"]);
        assert!(development_identities("  1) BBBB \"Developer ID Application: Other (XXXXXXXXXX)\"\n").is_empty());
    }

    #[test]
    fn the_profiles_grant_the_container_to_their_app() {
        assert!(grants(&profile(), "local.agentide.debug"));
        assert!(grants(&release_profile(), "local.agentide"));
        assert!(grants(&server_profile(), "app.dango.server.debug"));
        assert!(grants(&server_release_profile(), "app.dango.server"));
    }

    #[test]
    fn each_server_profile_grants_the_push_environment_its_build_signs_for() {
        let push = |path: PathBuf| {
            let text = String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).into_owned();
            let after = text.split("<key>com.apple.developer.aps-environment</key>").nth(1)?;
            Some(after.split("<string>").nth(1)?.split('<').next()?.to_string())
        };
        assert_eq!(push(server_profile()).as_deref(), Some("development"));
        assert_eq!(push(server_release_profile()).as_deref(), Some("production"));
    }

    #[test]
    fn the_server_embeds_its_own_profile_beside_the_app_s() {
        let dir = std::env::temp_dir().join(format!("xtask-server-grant-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (app, server) = (dir.join("A.app"), dir.join("A.app/Contents/Library/LoginItems/S.app"));
        std::fs::create_dir_all(server.join("Contents")).unwrap();
        let grant = Grant::debug(false);
        let outer = grant.embed(&app, &[], "local.agentide.debug");
        let inner = grant.embed_server(&server, &[], "app.dango.server.debug");
        let read = |bundle: &Path| std::fs::read(bundle.join("Contents/embedded.provisionprofile")).unwrap_or_default();
        let (outer_profile, inner_profile) = (read(&app), read(&server));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            outer
                .unwrap()
                .contains("<string>R5F5FUKVSD.local.agentide.debug</string>")
        );
        let inner = inner.unwrap();
        assert!(inner.contains("<string>R5F5FUKVSD.app.dango.server.debug</string>"));
        assert!(inner.contains("<string>Development</string>") && inner.contains("<string>development</string>"));
        assert_eq!(outer_profile, std::fs::read(profile()).unwrap());
        assert_eq!(inner_profile, std::fs::read(server_profile()).unwrap());
    }

    #[test]
    fn the_entitlements_name_the_app_and_keep_the_build_s_own() {
        let plist = entitlements_plist_with_icloud(
            &["com.apple.security.device.audio-input"],
            "local.agentide.debug",
            false,
            false,
        );
        assert!(plist.contains("<string>R5F5FUKVSD.local.agentide.debug</string>"));
        assert!(plist.contains("<key>com.apple.security.device.audio-input</key>\n\t<true/>"));
        assert!(plist.contains("<string>iCloud.app.dango</string>"));
        assert!(plist.contains("<string>Development</string>") && plist.contains("<string>development</string>"));
        let production_debug = entitlements_plist_with_icloud(&[], "local.agentide.debug", true, false);
        assert!(production_debug.contains("<string>Production</string>"));
        assert!(production_debug.contains("<string>development</string>"));
        let released = entitlements_plist_with_icloud(&[], "local.agentide", true, true);
        assert!(released.contains("<string>Production</string>") && released.contains("<string>production</string>"));
    }
}
