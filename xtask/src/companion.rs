//! The companion app on the iPhone simulator: built for `aarch64-apple-ios-sim` with rustup's toolchain, bundled with
//! the Mac app's translations, then installed and started on an iPhone simulator.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ide_product::{COMPANION_BUNDLE_ID, ICLOUD_CONTAINER, NAME, TEAM_ID, VERSION};

use crate::*;

mod device;
mod testflight;

const PACKAGE: &str = "ide-companion-ios";
const TARGET: &str = "aarch64-apple-ios-sim";
pub(crate) const MINIMUM_IOS: &str = "18.0";

/// Builds, bundles and starts the app on a booted iPhone simulator, booting one if none is; `--screenshot` saves the
/// screen to `target/companion/screen.png`, `--show` opens the Simulator app's window and `--open <workspace>[/<session>]`
/// starts on that workspace's sessions or that session; `--check` only runs clippy for the simulator, `--demo` shows fixed sample data instead of iCloud's, `--device` puts the app on the first paired iPhone instead and `--testflight` uploads it to App Store Connect for TestFlight.
/// What the app prints goes to `target/companion/app.log`.
pub(crate) fn companion(args: &[String]) -> Result<(), String> {
    let (open, args) = match args.iter().position(|a| a == "--open") {
        Some(at) => {
            let path = args
                .get(at + 1)
                .ok_or(format!("--open needs <workspace>[/<session>]\n{USAGE}"))?;
            let rest: Vec<String> = args
                .iter()
                .enumerate()
                .filter(|(n, _)| *n != at && *n != at + 1)
                .map(|(_, a)| a.clone())
                .collect();
            (Some(path.clone()), rest)
        }
        None => (None, args.to_vec()),
    };
    let [screenshot, show, check, demo, on_device, upload] = flags(
        &args,
        [
            "--screenshot",
            "--show",
            "--check",
            "--demo",
            "--device",
            "--testflight",
        ],
    )?;
    if upload {
        return testflight::upload();
    }
    if on_device {
        return device::install(demo);
    }
    if check {
        return lint();
    }
    let program = build()?;
    let app = assemble(&program)?;
    // The simulator runs as a Mac process, whose signature may not carry iCloud entitlements without a profile.
    run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app))?;
    let device = device()?;
    if show {
        // Xcode 27 replaced the Simulator app with DeviceHub; older ones still have it.
        let opened = ["com.apple.dt.Devices", "com.apple.iphonesimulator"].iter().any(|id| {
            System
                .output(Command::new("open").args(["-b", id]))
                .is_ok_and(|out| out.status.success())
        });
        if !opened {
            return Err("neither DeviceHub nor the Simulator app is installed with Xcode".into());
        }
    }
    run(simctl().args(["install", &device]).arg(&app))?;
    let mut launch = simctl();
    let log = dir().join("app.log");
    launch.args(["launch", "--terminate-running-process"]);
    launch.arg(format!("--stderr={}", log.display()));
    launch.args([&device, COMPANION_BUNDLE_ID]);
    if demo {
        launch.arg("-demo");
    }
    if let Some(path) = &open {
        launch.args(["-open", path]);
    }
    run(&mut launch)?;
    println!("{}", app.display());
    if screenshot {
        // The first screen needs a moment after launch before it has drawn.
        std::thread::sleep(Duration::from_secs(3));
        let picture = dir().join("screen.png");
        run(simctl().args(["io", &device, "screenshot"]).arg(&picture))?;
        println!("{}", picture.display());
    }
    Ok(())
}

fn dir() -> PathBuf {
    target_dir().join("companion")
}

fn simctl() -> Command {
    let mut cmd = Command::new("xcrun");
    cmd.arg("simctl");
    cmd
}

/// Cargo from rustup's toolchain, which has the simulator's standard library, configured as every run here needs it.
fn cargo() -> Result<Command, String> {
    files::create_dir_all(dir())?;
    let plist = entitlements_plist(false, "development");
    // Cargo relinks only when the flags change, not the file they name, so the file is named after its content.
    let entitlements = dir().join(format!("companion-{:016x}.entitlements", hash(&plist)));
    files::write(&entitlements, plist)?;
    let mut cargo = rustup_cargo(&mut System)?;
    // The simulator reads an app's entitlements from this section of its program, where Xcode puts them too.
    let section = format!(
        "-C link-arg=-Wl,-sectcreate,__TEXT,__entitlements,{}",
        entitlements.display()
    );
    cargo.env("CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUSTFLAGS", section);
    cargo.env("IPHONEOS_DEPLOYMENT_TARGET", MINIMUM_IOS);
    Ok(cargo)
}

/// Clippy for the simulator, the only place it sees the app's code: on the Mac nearly all of it is compiled out, and
/// Homebrew's Rust has no iOS standard library.
fn lint() -> Result<(), String> {
    let mut cargo = cargo()?;
    // `cargo clippy` runs the clippy-driver first on the PATH, which may be Homebrew's beside rustup's rustc.
    let toolchain = Path::new(cargo.get_program())
        .parent()
        .ok_or("rustup named no folder")?;
    let rest = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(toolchain.to_path_buf()).chain(std::env::split_paths(&rest)))
        .map_err(|e| e.to_string())?;
    cargo.env("PATH", path);
    cargo.args([
        "clippy",
        "--package",
        PACKAGE,
        "--target",
        TARGET,
        "--",
        "-D",
        "warnings",
    ]);
    run(&mut cargo)
}

fn build() -> Result<PathBuf, String> {
    let mut cargo = cargo()?;
    cargo.args(["build", "--package", PACKAGE, "--target", TARGET]);
    run(&mut cargo)?;
    Ok(target_dir().join(TARGET).join("debug").join(PACKAGE))
}

fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn assemble(program: &Path) -> Result<PathBuf, String> {
    let app = dir().join(format!("{NAME}.app"));
    if app.exists() {
        files::remove_dir_all(&app)?;
    }
    files::create_dir_all(&app)?;
    files::copy(program, app.join(PACKAGE))?;
    let resources = root().join("resources");
    let languages = languages(&resources)?;
    for language in &languages {
        let folder = app.join(format!("{language}.lproj"));
        files::create_dir_all(&folder)?;
        let strings = resources.join(format!("{language}.lproj/Localizable.strings"));
        let table = files::read_to_string(&strings)?;
        let microphone = translated(&table, MICROPHONE).unwrap_or(MICROPHONE.into());
        let camera = translated(&table, CAMERA).unwrap_or(CAMERA.into());
        files::write(
            folder.join("InfoPlist.strings"),
            format!(
                "\"NSMicrophoneUsageDescription\" = \"{}\";\n\"NSCameraUsageDescription\" = \"{}\";\n",
                microphone.replace("{}", NAME),
                camera.replace("{}", NAME)
            ),
        )?;
        files::copy(strings, folder.join("Localizable.strings"))?;
    }
    copy_phone_icon(&app)?;
    files::write(app.join("Info.plist"), info_plist(&languages))?;
    Ok(app)
}

/// An iPhone simulator with one display that runs: the first booted one, else the first available one, which this
/// boots.
fn device() -> Result<String, String> {
    let list = stdout(simctl().args(["list", "devices", "available", "--json"]))?;
    let json: serde_json::Value = serde_json::from_str(&list).map_err(|e| format!("simctl list: {e}"))?;
    let phones: Vec<(String, bool)> = json["devices"]
        .as_object()
        .into_iter()
        .flat_map(|runtimes| runtimes.iter())
        // A runtime for one device model, such as `iOS-27-2-iPhone19-4`, holds phones with more than one display.
        .filter(|(runtime, _)| {
            runtime
                .rsplit_once("iOS-")
                .is_some_and(|(_, v)| v.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
        })
        .flat_map(|(_, devices)| devices.as_array().cloned().unwrap_or_default())
        .filter(|d| d["name"].as_str().is_some_and(|n| n.starts_with("iPhone")))
        .filter_map(|d| Some((d["udid"].as_str()?.to_string(), d["state"] == "Booted")))
        .collect();
    if let Some((udid, _)) = phones.iter().find(|(_, booted)| *booted) {
        return Ok(udid.clone());
    }
    let (udid, _) = phones
        .first()
        .ok_or("no iPhone simulator: install the iOS platform with `xcodebuild -downloadPlatform iOS`")?;
    run(simctl().args(["boot", udid]))?;
    run(simctl().args(["bootstatus", udid, "-b"]))?;
    Ok(udid.clone())
}

/// What the app may use: the shared CloudKit container and push notifications for its subscriptions. A simulator app may
/// subscribe only in the development environment, which the debug app on the Mac shares; on a phone it uses production,
/// as the distributed app does.
fn entitlements_plist(production: bool, push: &str) -> String {
    let environment = if production { "Production" } else { "Development" };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>application-identifier</key>
	<string>{TEAM_ID}.{COMPANION_BUNDLE_ID}</string>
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
	<key>aps-environment</key>
	<string>{push}</string>
</dict>
</plist>
"#
    )
}

/// What iOS shows when it asks for the microphone; it reads it from Info.plist and each language's InfoPlist.strings.
const MICROPHONE: &str = t("{} hört zu, wenn du mit deinen Arbeitsbereichen sprichst.");

/// What iOS shows when it asks for the camera, read like [`MICROPHONE`].
const CAMERA: &str = t("{} nimmt Fotos auf, die du an eine Nachricht anhängst.");

/// Marks `key` as a text of the app's tables, so tests/translations.rs counts it as used.
const fn t(key: &str) -> &str {
    key
}

/// The translation of `key` in a Localizable.strings file, still escaped as the file has it.
fn translated(strings: &str, key: &str) -> Option<String> {
    let prefix = format!("\"{key}\" = \"");
    strings
        .lines()
        .find_map(|line| line.strip_prefix(&prefix)?.strip_suffix("\";").map(str::to_owned))
}

fn info_plist(languages: &[String]) -> String {
    let microphone = MICROPHONE.replace("{}", NAME);
    let camera = CAMERA.replace("{}", NAME);
    let localizations: String = languages
        .iter()
        .map(|l| format!("\t\t<string>{l}</string>\n"))
        .collect();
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
	<string>{PACKAGE}</string>
	<key>CFBundleIcons</key>
	<dict>
		<key>CFBundlePrimaryIcon</key>
		<dict>
			<key>CFBundleIconFiles</key>
			<array>
				<string>{ICON_NAME}60x60</string>
			</array>
			<key>CFBundleIconName</key>
			<string>{ICON_NAME}</string>
		</dict>
	</dict>
	<key>CFBundleIdentifier</key>
	<string>{COMPANION_BUNDLE_ID}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleLocalizations</key>
	<array>
{localizations}	</array>
	<key>CFBundleName</key>
	<string>{NAME}</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{VERSION}</string>
	<key>CFBundleSupportedPlatforms</key>
	<array>
		<string>iPhoneSimulator</string>
	</array>
	<key>CFBundleVersion</key>
	<string>{VERSION}</string>
	<key>LSRequiresIPhoneOS</key>
	<true/>
	<key>MinimumOSVersion</key>
	<string>{MINIMUM_IOS}</string>
	<key>UIApplicationSceneManifest</key>
	<dict>
		<key>UIApplicationSupportsMultipleScenes</key>
		<false/>
		<key>UISceneConfigurations</key>
		<dict>
			<key>UIWindowSceneSessionRoleApplication</key>
			<array>
				<dict>
					<key>UISceneConfigurationName</key>
					<string>Default</string>
					<key>UISceneDelegateClassName</key>
					<string>IDECompanionSceneDelegate</string>
				</dict>
			</array>
		</dict>
	</dict>
	<key>NSMicrophoneUsageDescription</key>
	<string>{microphone}</string>
	<key>NSCameraUsageDescription</key>
	<string>{camera}</string>
	<key>UIBackgroundModes</key>
	<array>
		<string>audio</string>
		<string>remote-notification</string>
	</array>
	<key>UIDeviceFamily</key>
	<array>
		<integer>1</integer>
	</array>
	<key>UILaunchScreen</key>
	<dict/>
	<key>UISupportedInterfaceOrientations</key>
	<array>
		<string>UIInterfaceOrientationPortrait</string>
		<string>UIInterfaceOrientationLandscapeLeft</string>
		<string>UIInterfaceOrientationLandscapeRight</string>
	</array>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_property_list_names_the_scene_delegate_and_every_language() {
        let plist = info_plist(&["de".into(), "en".into()]);
        assert!(plist.contains("<string>IDECompanionSceneDelegate</string>"));
        assert!(plist.contains("<string>de</string>") && plist.contains("<string>en</string>"));
        assert!(plist.contains(COMPANION_BUNDLE_ID));
        assert!(plist.contains("<key>NSMicrophoneUsageDescription</key>"));
        assert!(plist.contains("<key>NSCameraUsageDescription</key>"));
        let strings = "\"Sprechen\" = \"Talk\";\n\"{} hört zu, wenn du mit deinen Arbeitsbereichen sprichst.\" = \"{} listens.\";";
        assert_eq!(translated(strings, MICROPHONE).as_deref(), Some("{} listens."));
        assert_eq!(translated(strings, "fehlt"), None);
        assert!(plist.contains("<string>audio</string>") && plist.contains("<string>remote-notification</string>"));
    }
}
