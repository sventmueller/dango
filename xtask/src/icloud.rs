//! The debug app with iCloud: signed with the team's Apple Development certificate and the development profile that
//! grants it the CloudKit container on this Mac, which the local signing certificate cannot carry.

use std::path::PathBuf;
use std::process::Command;

use ide_product::{ICLOUD_CONTAINER, TEAM_ID};

use crate::*;

/// The development profile of the debug app from the developer portal, valid on the Macs registered in it.
fn profile() -> PathBuf {
    root().join("assets/provisioning/debug.provisionprofile")
}

/// Builds the debug bundle signed for iCloud.
pub(crate) fn bundle() -> Result<PathBuf, String> {
    let build = Build::Debug;
    let app = assemble(build, &version()?, None)?;
    files::copy(profile(), app.join("Contents/embedded.provisionprofile"))?;
    let identity = development_identity(&mut System)?;
    sign(&mut System, &app, &identity, build, false)?;
    let file = target_dir().join(format!("{}-icloud.entitlements", build.bundle_id()));
    files::write(
        &file,
        entitlements_plist_with_icloud(entitlements(build), &build.bundle_id()),
    )?;
    run(Command::new("codesign")
        .args([
            "--force",
            "--sign",
            &identity,
            "--options",
            "runtime",
            "--timestamp=none",
            "--entitlements",
        ])
        .arg(&file)
        .arg(&app))?;
    run(Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app))?;
    register(&app)?;
    Ok(app)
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

/// `entitlements_plist` with what the profile grants for CloudKit, in the development environment the iPhone app in the
/// simulator shares.
fn entitlements_plist_with_icloud(keys: &[&str], bundle_id: &str) -> String {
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
	<string>Development</string>
	<key>com.apple.developer.aps-environment</key>
	<string>development</string>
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
        assert!(grants(
            &root().join("assets/provisioning/release.provisionprofile"),
            "local.agentide"
        ));
    }

    #[test]
    fn the_entitlements_name_the_app_and_keep_the_build_s_own() {
        let plist = entitlements_plist_with_icloud(&["com.apple.security.device.audio-input"], "local.agentide.debug");
        assert!(plist.contains("<string>R5F5FUKVSD.local.agentide.debug</string>"));
        assert!(plist.contains("<key>com.apple.security.device.audio-input</key>\n\t<true/>"));
        assert!(plist.contains("<string>iCloud.app.dango</string>"));
    }
}
