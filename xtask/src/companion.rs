//! The companion app on the iPhone simulator: built for `aarch64-apple-ios-sim` with rustup's toolchain, bundled with
//! the Mac app's translations, then installed and started on an iPhone simulator.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ide_product::{COMPANION_BUNDLE_ID, ICLOUD_CONTAINER, NAME, TEAM_ID, VERSION};

use crate::*;

mod device;
mod entry;
mod source;
mod testflight;
mod widget;

pub(crate) use source::{RELEASED, holds};
pub(crate) use testflight::api_key;

const PACKAGE: &str = "ide-companion-ios";
const TARGET: &str = "aarch64-apple-ios-sim";

/// Builds, bundles and starts the app on a booted iPhone simulator, booting one if none is; `--screenshot` saves the
/// screen to `target/companion/screen.png`, `--show` opens the Simulator app's window and `--open <workspace>[/<session>]`
/// starts on that workspace's sessions or that session, and what follows `--` goes to the app's launch as it is; `--check` only runs clippy for the simulator, `--starts` only checks that the app keeps running there, `--demo` shows fixed sample data instead of iCloud's, `--device` puts the app on the first paired iPhone instead and `--testflight` uploads it to App Store Connect for TestFlight.
/// What the app prints goes to `target/companion/app.log`.
pub(crate) fn companion(args: &[String]) -> Result<(), String> {
    companion_with(&mut System, &target_dir(), args)
}

/// `companion` with the programs started by `sh` and cargo building into `target`.
fn companion_with(sh: &mut dyn Shell, target: &Path, args: &[String]) -> Result<(), String> {
    let (args, extra) = match args.iter().position(|a| a == "--") {
        Some(at) => (&args[..at], &args[at + 1..]),
        None => (args, &[][..]),
    };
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
    let [screenshot, show, check, demo, on_device, upload, survives] = flags(
        &args,
        [
            "--screenshot",
            "--show",
            "--check",
            "--demo",
            "--device",
            "--testflight",
            "--starts",
        ],
    )?;
    if upload {
        return testflight::upload(sh, target);
    }
    if survives {
        return starts(sh, target);
    }
    if on_device {
        return device::install(sh, target, demo);
    }
    if check {
        return lint(sh, target);
    }
    let app = simulator_app(sh, target)?;
    let device = device(sh)?;
    if show {
        // Xcode 27 replaced the Simulator app with DeviceHub; older ones still have it.
        let opened = ["com.apple.dt.Devices", "com.apple.iphonesimulator"].iter().any(|id| {
            sh.output(Command::new("open").args(["-b", id]))
                .is_ok_and(|out| out.status.success())
        });
        if !opened {
            return Err("neither DeviceHub nor the Simulator app is installed with Xcode".into());
        }
    }
    sh.run(simctl().args(["install", &device]).arg(&app))?;
    let mut launch = simctl();
    let log = dir(target).join("app.log");
    launch.args(["launch", "--terminate-running-process"]);
    launch.arg(format!("--stderr={}", log.display()));
    launch.args([&device, COMPANION_BUNDLE_ID]);
    if demo {
        launch.arg("-demo");
    }
    if let Some(path) = &open {
        launch.args(["-open", path]);
    }
    launch.args(extra);
    sh.run(&mut launch)?;
    println!("{}", app.display());
    if screenshot {
        // The first screen needs a moment after launch before it has drawn.
        std::thread::sleep(Duration::from_secs(3));
        let picture = dir(target).join("screen.png");
        sh.run(simctl().args(["io", &device, "screenshot"]).arg(&picture))?;
        println!("{}", picture.display());
    }
    Ok(())
}

/// The app built, bundled and signed for the simulator.
fn simulator_app(sh: &mut dyn Shell, target: &Path) -> Result<PathBuf, String> {
    let program = build(sh, target)?;
    let app = assemble(target, &program)?;
    widget::embed(sh, target, &app, &widget::Platform::Simulator, &|plist| plist)?;
    // The simulator runs as a Mac process, whose signature may not carry iCloud entitlements without a profile.
    sh.run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app))?;
    Ok(app)
}

/// How long the app has to keep running in the simulator for `--starts`.
const START: Duration = Duration::from_secs(5);

/// Starts the app with its sample data in the simulator and fails when it stopped running within `START`, since objc2
/// checks a class against UIKit only when the running app first uses it, which no compiler run sees.
fn starts(sh: &mut dyn Shell, target: &Path) -> Result<(), String> {
    let app = simulator_app(sh, target)?;
    let device = device(sh)?;
    sh.run(simctl().args(["install", &device]).arg(&app))?;
    let log = dir(target).join("app.log");
    let launched = sh.stdout(
        simctl()
            .args(["launch", "--terminate-running-process"])
            .arg(format!("--stderr={}", log.display()))
            .args([&device, COMPANION_BUNDLE_ID, "-demo"]),
    )?;
    let process = process_of(&launched).ok_or(format!("simctl launch named no process: {launched}"))?;
    std::thread::sleep(START);
    let running = sh
        .output(Command::new("ps").args(["-p", &process]))
        .is_ok_and(|out| out.status.success());
    if !running {
        return Err(format!(
            "the app stopped within {} s of its start in the simulator, and would on a phone too; its output is in {}",
            START.as_secs(),
            log.display()
        ));
    }
    sh.run(simctl().args(["terminate", &device, COMPANION_BUNDLE_ID]))
}

/// The process id in what `simctl launch` printed, `<bundle id>: <pid>`.
fn process_of(launched: &str) -> Option<String> {
    let (_, id) = launched.trim().rsplit_once(": ")?;
    id.parse::<u32>().ok().map(|n| n.to_string())
}

fn dir(target: &Path) -> PathBuf {
    target.join("companion")
}

fn simctl() -> Command {
    let mut cmd = Command::new("xcrun");
    cmd.arg("simctl");
    cmd
}

/// Cargo from rustup's toolchain, which has the simulator's standard library, configured as every run here needs it.
fn cargo(sh: &mut dyn Shell, target: &Path) -> Result<Command, String> {
    files::create_dir_all(dir(target))?;
    let plist = entitlements_plist(false, "development");
    // Cargo relinks only when the flags change, not the file they name, so the file is named after its content.
    let entitlements = dir(target).join(format!("companion-{:016x}.entitlements", hash(&plist)));
    files::write(&entitlements, plist)?;
    let mut cargo = rustup_cargo(sh)?;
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
fn lint(sh: &mut dyn Shell, target: &Path) -> Result<(), String> {
    let mut cargo = cargo(sh, target)?;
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
    sh.run(&mut cargo)
}

fn build(sh: &mut dyn Shell, target: &Path) -> Result<PathBuf, String> {
    let mut cargo = cargo(sh, target)?;
    cargo.args(["build", "--package", PACKAGE, "--target", TARGET]);
    sh.run(&mut cargo)?;
    Ok(target.join(TARGET).join("debug").join(PACKAGE))
}

fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn assemble(target: &Path, program: &Path) -> Result<PathBuf, String> {
    let app = dir(target).join(format!("{NAME}.app"));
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
        let face_id = translated(&table, FACE_ID).unwrap_or(FACE_ID.into());
        let network = translated(&table, LOCAL_NETWORK).unwrap_or(LOCAL_NETWORK.into());
        files::write(
            folder.join("InfoPlist.strings"),
            format!(
                "\"NSMicrophoneUsageDescription\" = \"{}\";\n\"NSCameraUsageDescription\" = \"{}\";\n\"NSFaceIDUsageDescription\" = \"{}\";\n\"NSLocalNetworkUsageDescription\" = \"{}\";\n",
                microphone.replace("{}", NAME),
                camera.replace("{}", NAME),
                face_id.replace("{}", NAME),
                network.replace("{}", NAME)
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
fn device(sh: &mut dyn Shell) -> Result<String, String> {
    let list = sh.stdout(simctl().args(["list", "devices", "available", "--json"]))?;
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
    sh.run(simctl().args(["boot", udid]))?;
    sh.run(simctl().args(["bootstatus", udid, "-b"]))?;
    Ok(udid.clone())
}

/// What the app may use: the shared CloudKit container and push notifications for its subscriptions. A simulator app may
/// subscribe only in the development environment, which the debug app on the Mac shares; on a phone it uses production,
/// as the distributed app does.
fn entitlements_plist(production: bool, push: &str) -> String {
    let environment = if production { "Production" } else { "Development" };
    // The app's own group comes first, so the keychain items it made before the shared group keep their place.
    let group = widget::access_group();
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
	<key>keychain-access-groups</key>
	<array>
		<string>{TEAM_ID}.{COMPANION_BUNDLE_ID}</string>
		<string>{group}</string>
	</array>
</dict>
</plist>
"#
    )
}

/// What iOS shows when it asks for the microphone; it reads it from Info.plist and each language's InfoPlist.strings.
const MICROPHONE: &str = t("{} hört zu, wenn du mit deinen Arbeitsbereichen sprichst.");

/// What iOS shows when it asks for the camera, read like [`MICROPHONE`].
const CAMERA: &str = t("{} nimmt Fotos auf, die du an eine Nachricht anhängst.");

/// What iOS shows when it asks for Face ID, read like [`MICROPHONE`].
const FACE_ID: &str =
    t("{} lässt dich mit Face ID bestätigen, dass ein Server den Code eines Projekts ausführen darf.");

/// What iOS shows when it asks for the local network, read like [`MICROPHONE`].
const LOCAL_NETWORK: &str = t("{} erreicht deinen Mac im eigenen Netz direkt, auch ohne Tailscale.");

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

/// The app opens what its widget's rows link to, `<bundle id>://open/<workspace>[/<session>]`.
fn url_types() -> String {
    format!(
        r#"	<key>CFBundleURLTypes</key>
	<array>
		<dict>
			<key>CFBundleURLName</key>
			<string>{COMPANION_BUNDLE_ID}</string>
			<key>CFBundleURLSchemes</key>
			<array>
				<string>{COMPANION_BUNDLE_ID}</string>
			</array>
		</dict>
	</array>
"#
    )
}

/// Why the app asks for what iOS guards, as entries of its Info.plist.
fn purposes() -> String {
    [
        ("NSMicrophoneUsageDescription", MICROPHONE),
        ("NSCameraUsageDescription", CAMERA),
        ("NSFaceIDUsageDescription", FACE_ID),
        ("NSLocalNetworkUsageDescription", LOCAL_NETWORK),
    ]
    .map(|(key, text)| {
        let text = text.replace("{}", NAME);
        format!("\t<key>{key}</key>\n\t<string>{text}</string>\n")
    })
    .concat()
}

fn info_plist(languages: &[String]) -> String {
    let url_types = url_types();
    let purposes = purposes();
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
{url_types}	<key>CFBundleVersion</key>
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
{purposes}	<key>UIBackgroundModes</key>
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
mod tests;
