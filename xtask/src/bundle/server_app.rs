//! The server app inside the bundle (docs/phase-22.md, E288): `Contents/Library/LoginItems/<name> Server.app`, a
//! menu bar app without a Dock icon that keeps running after the app quits.

use std::path::{Path, PathBuf};

use ide_product::{NAME, SERVER_BUNDLE_ID};

use super::{Build, MINIMUM_SYSTEM, PLIST_HEAD};
use crate::ICON_NAME;
use crate::icloud::Grant;

/// The program of the app's package that the server app runs.
pub(crate) const PROGRAM: &str = "ide-server-app";

pub(crate) fn name(build: Build) -> String {
    match build.variant() {
        Some(variant) => format!("{NAME} Server {variant}"),
        None => format!("{NAME} Server"),
    }
}

pub(crate) fn bundle(app: &Path, build: Build) -> PathBuf {
    app.join("Contents/Library/LoginItems")
        .join(format!("{}.app", name(build)))
}

pub(crate) fn executable(app: &Path, build: Build) -> PathBuf {
    bundle(app, build).join("Contents/MacOS").join(PROGRAM)
}

/// The server app's identifier in the build's variant.
pub(crate) fn bundle_id(build: Build) -> String {
    match build.variant() {
        Some(variant) => format!("{SERVER_BUNDLE_ID}.{}", variant.to_lowercase()),
        None => SERVER_BUNDLE_ID.to_string(),
    }
}

/// The entitlements the server app at `server` is signed with: the app's, since the terminal programs it starts ask
/// macOS for the microphone in its name, and with `cloud` its own profile's iCloud and push; a build without a grant,
/// such as the selftest, signs it without them as it signs the app.
pub(crate) fn entitlements(server: &Path, build: Build, cloud: Option<&Grant>) -> Result<String, String> {
    let keys = super::entitlements(build);
    match cloud {
        Some(grant) => grant.embed_server(server, keys, &bundle_id(build)),
        None => Ok(super::entitlements_plist(keys)),
    }
}

/// Why the server app asks for the microphone: a program in one of its terminals wants it.
const MICROPHONE_USE: &str = "A program running in a terminal wants to use the microphone.";

/// Lays the server app out in `app` around `program`, unsigned.
pub(crate) fn assemble(app: &Path, build: Build, version: &str, program: &Path) -> Result<(), String> {
    let executable = executable(app, build);
    crate::files::create_dir_all(executable.parent().ok_or("no MacOS folder")?)?;
    crate::files::copy(program, &executable)?;
    let resources = bundle(app, build).join("Contents/Resources");
    crate::files::create_dir_all(&resources)?;
    crate::copy_icon(&resources)?;
    let plist = bundle(app, build).join("Contents/Info.plist");
    crate::files::write(&plist, info_plist(build, version))?;
    crate::run(std::process::Command::new("plutil").args(["-lint", "-s"]).arg(&plist))
}

pub(crate) fn info_plist(build: Build, version: &str) -> String {
    let (name, bundle_id) = (name(build), bundle_id(build));
    let microphone = if super::entitlements(build).contains(&"com.apple.security.device.audio-input") {
        format!("\t<key>NSMicrophoneUsageDescription</key>\n\t<string>{MICROPHONE_USE}</string>\n")
    } else {
        String::new()
    };
    format!(
        r#"{PLIST_HEAD}<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>{PROGRAM}</string>
	<key>CFBundleIconFile</key>
	<string>{ICON_NAME}</string>
	<key>CFBundleIconName</key>
	<string>{ICON_NAME}</string>
	<key>CFBundleIdentifier</key>
	<string>{bundle_id}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>{name}</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
	<key>LSMinimumSystemVersion</key>
	<string>{MINIMUM_SYSTEM}</string>
	<key>LSUIElement</key>
	<true/>
	<key>NSHighResolutionCapable</key>
	<true/>
{microphone}</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_build_has_a_server_of_its_own() {
        assert_eq!(bundle_id(Build::Release), SERVER_BUNDLE_ID);
        assert_eq!(
            bundle_id(Build::Distribution(crate::Processor::Intel)),
            SERVER_BUNDLE_ID
        );
        assert_eq!(bundle_id(Build::Debug), format!("{SERVER_BUNDLE_ID}.debug"));
        assert_eq!(name(Build::Debug), format!("{NAME} Server Debug"));
    }

    #[test]
    fn the_server_lies_among_the_login_items_without_a_dock_icon() {
        let app = Path::new("/x/Dango.app");
        assert_eq!(
            executable(app, Build::Release),
            Path::new("/x/Dango.app/Contents/Library/LoginItems/Dango Server.app/Contents/MacOS/ide-server-app")
        );
        let plist = info_plist(Build::Release, "1.2.3");
        assert!(plist.contains("<key>LSUIElement</key>\n\t<true/>"));
        assert!(plist.contains(SERVER_BUNDLE_ID));
        assert!(plist.contains("<key>CFBundleIconName</key>\n\t<string>AppIcon</string>"));
        assert!(plist.contains("<key>NSMicrophoneUsageDescription</key>"));
    }

    #[test]
    fn the_server_is_signed_with_its_own_profile_before_the_app() {
        use crate::shell::fake::{Fake, arg, scratch};

        let dir = scratch("server-sign");
        let app = dir.join("Dango Debug.app");
        let server = bundle(&app, Build::Debug);
        for inner in [&server, &super::super::sources_app::SOURCES.bundle(&app, Build::Debug)] {
            std::fs::create_dir_all(inner.join("Contents")).unwrap();
        }
        let mut plists = Vec::new();
        let mut sh = Fake::new(|cmd: &std::process::Command, line: &str| {
            if line.contains(" --entitlements ") {
                let entitlements = std::fs::read_to_string(arg(cmd, Some("--entitlements"))).unwrap_or_default();
                plists.push((arg(cmd, None), entitlements));
            }
            (0, String::new())
        });
        let signed = super::super::sign(&mut sh, &app, "HASH", Build::Debug, false, Some(&Grant::debug(false)));
        let server_profile = server.join("Contents/embedded.provisionprofile").exists();
        drop(sh);
        let _ = std::fs::remove_dir_all(&dir);
        signed.unwrap();
        assert!(server_profile);
        let order: Vec<&Path> = plists.iter().map(|(signed, _)| signed.as_path()).collect();
        assert_eq!(order[order.len() - 2..], [server.as_path(), app.as_path()]);
        let (_, inner) = &plists[plists.len() - 2];
        assert!(inner.contains("<string>R5F5FUKVSD.app.dango.server.debug</string>"));
        assert!(inner.contains("<key>com.apple.developer.aps-environment</key>"));
        assert!(inner.contains("<key>com.apple.security.device.audio-input</key>"));
        assert!(!inner.contains("get-task-allow"));
    }

    #[test]
    fn a_build_without_a_grant_signs_its_server_without_icloud() {
        let selftest = Build::Selftest {
            release: false,
            dictation: false,
        };
        let plist = entitlements(Path::new("/nonexistent/S.app"), selftest, None).unwrap();
        assert!(!plist.contains("icloud") && !plist.contains("aps-environment"));
        assert!(plist.contains("com.apple.security.get-task-allow"));
        assert_eq!(bundle_id(selftest), format!("{SERVER_BUNDLE_ID}.selftest"));
        assert!(!info_plist(selftest, "1.2.3").contains("NSMicrophoneUsageDescription"));
    }
}
