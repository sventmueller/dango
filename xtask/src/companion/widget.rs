//! The widget extension of the iPhone app: `crates/ide-companion-ios/widget/Widget.swift` compiled with `swiftc`,
//! bundled with the app's translations into `PlugIns/` of the app, and signed before the app that holds it.

use std::path::{Path, PathBuf};
use std::process::Command;

use ide_product::{COMPANION_BUNDLE_ID, NAME, TEAM_ID, VERSION};

use super::{MINIMUM_IOS, dir, languages};
use crate::*;

const SOURCE: &str = "crates/ide-companion-ios/widget/Widget.swift";
const EXECUTABLE: &str = "DangoWidget";
/// The app icon's D in front of the widget's title, rendered from `assets/AppIcon.icon/Assets/dango.svg`.
const EMBLEMS: [&str; 2] = ["Emblem@2x.png", "Emblem@3x.png"];

/// The extension's bundle id.
pub(super) fn bundle_id() -> String {
    format!("{COMPANION_BUNDLE_ID}.widget")
}

/// The keychain group the app writes the widget's content into and the extension reads it from.
pub(super) fn access_group() -> String {
    format!("{TEAM_ID}.{COMPANION_BUNDLE_ID}.shared")
}

/// Where the platform builds: the simulator, or a phone with its profile and whether it is the App Store's.
pub(super) enum Platform<'a> {
    Simulator,
    Phone {
        profile: &'a Path,
        identity: &'a str,
        store: bool,
    },
}

/// Builds the extension into `app`'s `PlugIns/` and signs it as `platform` needs, its Info.plist passed through
/// `plist` first, which the App Store's build fills in.
pub(super) fn embed(
    sh: &mut dyn Shell,
    target: &Path,
    app: &Path,
    platform: &Platform<'_>,
    plist: &dyn Fn(String) -> String,
) -> Result<PathBuf, String> {
    let appex = app.join("PlugIns").join(format!("{EXECUTABLE}.appex"));
    files::create_dir_all(&appex)?;
    let (sdk, triple) = match platform {
        Platform::Simulator => ("iphonesimulator", format!("arm64-apple-ios{MINIMUM_IOS}-simulator")),
        Platform::Phone { .. } => ("iphoneos", format!("arm64-apple-ios{MINIMUM_IOS}")),
    };
    let sdk_path = sh.stdout(Command::new("xcrun").args(["--sdk", sdk, "--show-sdk-path"]))?;
    let development = !matches!(platform, Platform::Phone { store: true, .. });
    let entitlements = dir(target).join(format!("widget-{sdk}.entitlements"));
    files::write(&entitlements, entitlements_plist(development))?;
    let mut swiftc = Command::new("xcrun");
    swiftc
        .args([
            "--sdk",
            sdk,
            "swiftc",
            "-parse-as-library",
            "-application-extension",
            "-O",
        ])
        .args(["-module-name", EXECUTABLE, "-target", &triple, "-sdk", sdk_path.trim()])
        // Without Xcode's extension entry point ExtensionFoundation traps at launch before the widget's `@main` runs.
        .args(["-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"])
        .arg(root().join(SOURCE))
        .arg("-o")
        .arg(appex.join(EXECUTABLE));
    if matches!(platform, Platform::Simulator) {
        // The simulator reads the entitlements from this section of the program, as for the app.
        swiftc.args([
            "-Xlinker",
            "-sectcreate",
            "-Xlinker",
            "__TEXT",
            "-Xlinker",
            "__entitlements",
            "-Xlinker",
        ]);
        swiftc.arg(&entitlements);
    }
    sh.run(&mut swiftc)?;
    if matches!(platform, Platform::Phone { store: true, .. }) {
        super::entry::check(sh, &appex.join(EXECUTABLE))?;
    }
    for emblem in EMBLEMS {
        files::copy(root().join(SOURCE).with_file_name(emblem), appex.join(emblem))?;
    }
    let resources = root().join("resources");
    for language in languages(&resources)? {
        let folder = appex.join(format!("{language}.lproj"));
        files::create_dir_all(&folder)?;
        files::copy(
            resources.join(format!("{language}.lproj/Localizable.strings")),
            folder.join("Localizable.strings"),
        )?;
    }
    let simulator = matches!(platform, Platform::Simulator);
    files::write(appex.join("Info.plist"), plist(info_plist(simulator)))?;
    match platform {
        Platform::Simulator => sh.run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&appex))?,
        Platform::Phone { profile, identity, .. } => {
            files::copy(profile, appex.join("embedded.mobileprovision"))?;
            sh.run(
                Command::new("codesign")
                    .args(["--force", "--sign", identity, "--entitlements"])
                    .arg(&entitlements)
                    .arg(&appex),
            )?;
        }
    }
    Ok(appex)
}

/// The extension's keychain group beside its own id; a development build may be attached to.
fn entitlements_plist(development: bool) -> String {
    let debugging = if development {
        "\t<key>get-task-allow</key>\n\t<true/>\n"
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>application-identifier</key>
	<string>{TEAM_ID}.{id}</string>
	<key>com.apple.developer.team-identifier</key>
	<string>{TEAM_ID}</string>
{debugging}	<key>keychain-access-groups</key>
	<array>
		<string>{group}</string>
	</array>
</dict>
</plist>
"#,
        id = bundle_id(),
        group = access_group(),
    )
}

/// The extension's Info.plist; `simulator` names the platform as the app's does.
pub(super) fn info_plist(simulator: bool) -> String {
    let platform = if simulator { "iPhoneSimulator" } else { "iPhoneOS" };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>de</string>
	<key>CFBundleDisplayName</key>
	<string>{NAME}</string>
	<key>CFBundleExecutable</key>
	<string>{EXECUTABLE}</string>
	<key>CFBundleIdentifier</key>
	<string>{id}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>{EXECUTABLE}</string>
	<key>CFBundlePackageType</key>
	<string>XPC!</string>
	<key>CFBundleShortVersionString</key>
	<string>{VERSION}</string>
	<key>CFBundleSupportedPlatforms</key>
	<array>
		<string>{platform}</string>
	</array>
	<key>CFBundleVersion</key>
	<string>{VERSION}</string>
	<key>DangoAccessGroup</key>
	<string>{group}</string>
	<key>DangoApp</key>
	<string>{COMPANION_BUNDLE_ID}</string>
	<key>MinimumOSVersion</key>
	<string>{MINIMUM_IOS}</string>
	<key>NSExtension</key>
	<dict>
		<key>NSExtensionPointIdentifier</key>
		<string>com.apple.widgetkit-extension</string>
	</dict>
	<key>UIDeviceFamily</key>
	<array>
		<integer>1</integer>
	</array>
</dict>
</plist>
"#,
        id = bundle_id(),
        group = access_group(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widget_names_what_the_app_writes() {
        let swift = std::fs::read_to_string(root().join(SOURCE)).expect("the widget's source");
        // The gallery's text, which Widget.swift reads from the extension's copy of the tables.
        let description = super::super::t("Was auf dich wartet und was gerade arbeitet.");
        assert!(swift.contains(description), "the gallery text is a key of the tables");
        for key in ["DangoApp", "DangoAccessGroup"] {
            assert!(swift.contains(key) && info_plist(true).contains(key));
        }
        let app =
            std::fs::read_to_string(root().join("crates/ide-companion-ios/src/widget.rs")).expect("the app's side");
        assert!(app.contains(".shared") && access_group().ends_with(".shared"));
        assert!(entitlements_plist(false).contains(&access_group()));
        assert!(!entitlements_plist(false).contains("get-task-allow"));
        assert!(info_plist(false).contains("<string>iPhoneOS</string>"));
    }
}
