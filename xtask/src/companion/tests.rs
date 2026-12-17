use std::path::Path;
use std::process::Command;

use super::*;
use crate::shell::fake::{Answer, Fake, arg, env, scratch};

/// What rustup answers when the toolchain lives in `/tc/bin`, or `None` for any other command.
pub(super) fn rustup(line: &str) -> Option<Answer> {
    match line {
        "rustup --version" | "rustup toolchain install" => Some((0, String::new())),
        "rustup which cargo" => Some((0, "/tc/bin/cargo\n".into())),
        "rustup which rustc" => Some((0, "/tc/bin/rustc\n".into())),
        _ => None,
    }
}

/// Leaves an empty program where cargo would have built it.
pub(super) fn built(program: &Path) -> Answer {
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(program, "program").unwrap();
    (0, String::new())
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| a.to_string()).collect()
}

const PHONES: &str = r#"{"devices":{
    "com.apple.CoreSimulator.SimRuntime.iOS-27-2":[
        {"name":"Apple Watch","udid":"WATCH","state":"Booted"},
        {"name":"iPhone 17","udid":"P1","state":"Shutdown"},
        {"name":"iPhone 17 Pro","udid":"P2","state":"Shutdown"}],
    "com.apple.CoreSimulator.SimRuntime.iOS-27-2-iPhone19-4":[
        {"name":"iPhone Fold","udid":"FOLD","state":"Booted"}]}}"#;

const BOOTED: &str = r#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-26-0":[
    {"name":"iPhone 16","udid":"OLD","state":"Shutdown"},
    {"name":"iPhone 17","udid":"ON","state":"Booted"}]}}"#;

/// A shell for the simulator run: `list` is what simctl lists, `opens` whether `open -b` finds an app.
fn simulator(target: &Path, list: &'static str, opens: bool) -> Fake<impl FnMut(&Command, &str) -> Answer> {
    let program = target.join(TARGET).join("debug").join(PACKAGE);
    Fake::new(move |_: &Command, line: &str| {
        if let Some(answer) = rustup(line) {
            return answer;
        }
        match line {
            l if l.starts_with("/tc/bin/cargo build") => built(&program),
            "xcrun simctl list devices available --json" => (0, list.into()),
            "open -b com.apple.dt.Devices" => (1, String::new()),
            l if l.starts_with("open -b") => (if opens { 0 } else { 1 }, String::new()),
            _ => (0, String::new()),
        }
    })
}

#[test]
fn the_simulator_run_boots_the_first_iphone_and_starts_the_bundled_app_on_it() {
    let target = scratch("companion-simulator");
    let mut sh = simulator(&target, PHONES, true);
    companion_with(&mut sh, &target, &args(&["--demo", "--open", "ws/s", "--show"])).unwrap();
    let app = target.join(format!("companion/{NAME}.app"));
    let log = target.join("companion/app.log");
    let commands: Vec<&str> = sh
        .commands
        .iter()
        .map(String::as_str)
        .filter(|l| !l.starts_with("rustup") && !l.starts_with("xcrun --sdk"))
        .collect();
    let appex = app.join("PlugIns/DangoWidget.appex");
    assert!(
        sh.commands
            .iter()
            .any(|l| l.starts_with("xcrun --sdk iphonesimulator swiftc") && l.contains("-simulator")),
        "the widget is compiled for the simulator"
    );
    assert!(appex.join("Info.plist").exists() && appex.join("en.lproj/Localizable.strings").exists());
    assert_eq!(
        commands,
        [
            format!("/tc/bin/cargo build --package {PACKAGE} --target {TARGET}"),
            format!("codesign --force --sign - {}", appex.display()),
            format!("codesign --force --sign - {}", app.display()),
            "xcrun simctl list devices available --json".into(),
            "xcrun simctl boot P1".into(),
            "xcrun simctl bootstatus P1 -b".into(),
            "open -b com.apple.dt.Devices".into(),
            "open -b com.apple.iphonesimulator".into(),
            format!("xcrun simctl install P1 {}", app.display()),
            format!(
                "xcrun simctl launch --terminate-running-process --stderr={} P1 {COMPANION_BUNDLE_ID} -demo -open ws/s",
                log.display()
            ),
        ]
    );
    assert_eq!(std::fs::read_to_string(app.join(PACKAGE)).unwrap(), "program");
    let plist = std::fs::read_to_string(app.join("Info.plist")).unwrap();
    assert!(plist.contains("<string>de</string>") && plist.contains("<string>en</string>"));
    let english = std::fs::read_to_string(app.join("en.lproj/InfoPlist.strings")).unwrap();
    assert!(
        english.starts_with(&format!(
            "\"NSMicrophoneUsageDescription\" = \"{NAME} listens when you talk"
        )),
        "{english}"
    );
    assert!(english.contains(&format!("\"NSCameraUsageDescription\" = \"{NAME} takes photos")));
    let german = std::fs::read_to_string(app.join("de.lproj/InfoPlist.strings")).unwrap();
    assert!(german.contains(&format!("\"{NAME} hört zu, wenn")), "{german}");
    assert!(app.join("en.lproj/Localizable.strings").exists());
    assert!(app.join("Assets.car").exists());
}

#[test]
fn a_booted_iphone_is_used_as_it_is_and_a_screenshot_follows_the_launch() {
    let target = scratch("companion-booted");
    let stale = target.join(format!("companion/{NAME}.app/stale"));
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, "").unwrap();
    let mut sh = simulator(&target, BOOTED, true);
    companion_with(&mut sh, &target, &args(&["--screenshot"])).unwrap();
    assert!(!stale.exists(), "assembling starts from an empty bundle");
    assert!(sh.of("xcrun").iter().all(|l| !l.contains(" boot")));
    assert!(sh.of("open").is_empty());
    let launch = sh.of("xcrun").into_iter().find(|l| l.contains(" launch ")).unwrap();
    assert!(launch.ends_with(&format!("ON {COMPANION_BUNDLE_ID}")), "{launch}");
    assert_eq!(
        sh.commands.last().unwrap(),
        &format!(
            "xcrun simctl io ON screenshot {}",
            target.join("companion/screen.png").display()
        )
    );
}

#[test]
fn what_follows_the_separator_goes_to_the_apps_launch_after_the_flags() {
    let target = scratch("companion-extra");
    let mut sh = simulator(&target, BOOTED, true);
    companion_with(&mut sh, &target, &args(&["--demo", "--", "-rows", "--open"])).unwrap();
    let launch = sh.of("xcrun").into_iter().find(|l| l.contains(" launch ")).unwrap();
    assert!(
        launch.ends_with(&format!("ON {COMPANION_BUNDLE_ID} -demo -rows --open")),
        "{launch}"
    );
}

#[test]
fn showing_the_simulator_fails_when_xcode_has_neither_app() {
    let target = scratch("companion-no-simulator");
    let mut sh = simulator(&target, BOOTED, false);
    let error = companion_with(&mut sh, &target, &args(&["--show"])).unwrap_err();
    assert!(error.contains("neither DeviceHub nor the Simulator app"), "{error}");
    assert!(sh.of("xcrun").iter().all(|l| !l.contains(" install ")));
}

#[test]
fn without_an_iphone_simulator_the_run_says_how_to_install_one() {
    let target = scratch("companion-no-phone");
    let watch = r#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-27-2":[{"name":"Apple Watch","udid":"W","state":"Booted"}]}}"#;
    let mut sh = simulator(&target, watch, true);
    let error = companion_with(&mut sh, &target, &[]).unwrap_err();
    assert!(error.contains("xcodebuild -downloadPlatform iOS"), "{error}");
    let mut sh = simulator(&target, "not json", true);
    let error = companion_with(&mut sh, &target, &[]).unwrap_err();
    assert!(error.starts_with("simctl list: "), "{error}");
}

#[test]
fn odd_arguments_are_refused_before_anything_runs() {
    let target = scratch("companion-arguments");
    let mut sh = simulator(&target, BOOTED, true);
    let error = companion_with(&mut sh, &target, &args(&["--demo", "--open"])).unwrap_err();
    assert!(error.starts_with("--open needs <workspace>[/<session>]"), "{error}");
    let error = companion_with(&mut sh, &target, &args(&["--open", "ws", "--fast"])).unwrap_err();
    assert!(error.starts_with("unknown argument --fast"), "{error}");
    assert!(sh.commands.is_empty());
}

#[test]
fn a_failed_build_stops_the_run_before_anything_is_signed() {
    let target = scratch("companion-build-fails");
    let mut sh = Fake::new(|_: &Command, line: &str| rustup(line).unwrap_or((101, String::new())));
    let error = companion_with(&mut sh, &target, &[]).unwrap_err();
    assert!(error.contains("cargo") && error.contains("failed with"), "{error}");
    assert!(sh.of("codesign").is_empty());
}

#[test]
fn the_check_runs_clippy_for_the_simulator_with_rustups_tools_first_on_the_path() {
    let target = scratch("companion-check");
    let mut seen = Vec::new();
    let mut sh = Fake::new(|cmd: &Command, line: &str| {
        if line.starts_with("/tc/bin/cargo") {
            seen.push((
                env(cmd, "PATH").unwrap_or_default(),
                env(cmd, "CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUSTFLAGS").unwrap_or_default(),
                env(cmd, "IPHONEOS_DEPLOYMENT_TARGET"),
                env(cmd, "RUSTC"),
            ));
        }
        rustup(line).unwrap_or((0, String::new()))
    });
    companion_with(&mut sh, &target, &args(&["--check"])).unwrap();
    assert_eq!(
        sh.commands.last().unwrap(),
        &format!("/tc/bin/cargo clippy --package {PACKAGE} --target {TARGET} -- -D warnings")
    );
    drop(sh);
    let [(path, flags, minimum, rustc)] = seen.as_slice() else {
        panic!("one cargo run: {seen:?}")
    };
    assert!(path.starts_with("/tc/bin:") || path == "/tc/bin", "{path}");
    assert_eq!(minimum.as_deref(), Some(MINIMUM_IOS));
    assert_eq!(rustc.as_deref(), Some("/tc/bin/rustc"));
    let file = flags.rsplit_once(',').unwrap().1;
    let entitlements = std::fs::read_to_string(file).unwrap();
    assert!(flags.contains("__TEXT,__entitlements,"), "{flags}");
    assert!(file.ends_with(&format!("companion-{:016x}.entitlements", hash(&entitlements))));
    assert!(entitlements.contains("<string>Development</string>") && entitlements.contains(ICLOUD_CONTAINER));
}

/// A shell for the phone run: `paired` is the listing devicectl writes, `identities` what the keychain lists.
fn phone_shell(
    target: &Path,
    paired: &'static str,
    identities: &'static str,
) -> Fake<impl FnMut(&Command, &str) -> Answer> {
    let program = target.join("aarch64-apple-ios/debug").join(PACKAGE);
    Fake::new(move |cmd: &Command, line: &str| {
        if let Some(answer) = rustup(line) {
            return answer;
        }
        match line {
            l if l.starts_with("/tc/bin/cargo build") => built(&program),
            "security find-identity -v -p codesigning" => (0, identities.into()),
            l if l.starts_with("xcrun devicectl list devices --json-output") => {
                std::fs::write(arg(cmd, None), paired).unwrap();
                (0, String::new())
            }
            _ => (0, String::new()),
        }
    })
}

const PAIRED: &str = r#"{"result":{"devices":[
    {"identifier":"PHONE","hardwareProperties":{"reality":"physical","platform":"iOS","deviceType":"iPhone"},
     "connectionProperties":{"pairingState":"paired"}}]}}"#;

const DEVELOPMENT: &str = "  1) HASH \"Apple Development: Sven (PERSON)\"\n     1 valid identities found\n";

#[test]
fn the_phone_run_signs_for_development_and_starts_the_app_on_the_paired_iphone() {
    let target = scratch("companion-device");
    let mut sh = phone_shell(&target, PAIRED, DEVELOPMENT);
    companion_with(&mut sh, &target, &args(&["--device", "--demo"])).unwrap();
    let app = target.join(format!("companion/{NAME}.app"));
    let entitlements = target.join("companion/device.entitlements");
    assert!(sh.commands.contains(&format!(
        "/tc/bin/cargo build --package {PACKAGE} --target aarch64-apple-ios"
    )));
    assert!(sh.commands.contains(&format!(
        "codesign --force --sign HASH --entitlements {} {}",
        entitlements.display(),
        app.display()
    )));
    assert!(sh.commands.contains(&format!(
        "codesign --force --sign HASH --entitlements {} {}",
        target.join("companion/widget-iphoneos.entitlements").display(),
        app.join("PlugIns/DangoWidget.appex").display()
    )));
    let devicectl: Vec<&str> = (sh.of("xcrun").into_iter())
        .filter(|l| l.starts_with("xcrun devicectl"))
        .collect();
    assert_eq!(
        devicectl[1],
        format!("xcrun devicectl device install app --device PHONE {}", app.display())
    );
    assert_eq!(
        devicectl[2],
        format!(
            "xcrun devicectl device process launch --terminate-existing --device PHONE {COMPANION_BUNDLE_ID} -demo"
        )
    );
    let granted = std::fs::read_to_string(&entitlements).unwrap();
    assert!(granted.contains("get-task-allow") && granted.contains("<string>Production</string>"));
    assert!(app.join("embedded.mobileprovision").exists());
}

#[test]
fn the_phone_run_needs_a_paired_iphone_and_one_development_identity() {
    let target = scratch("companion-device-missing");
    let mut sh = phone_shell(&target, r#"{"result":{"devices":[]}}"#, DEVELOPMENT);
    let error = companion_with(&mut sh, &target, &args(&["--device"])).unwrap_err();
    assert!(error.starts_with("no paired iPhone"), "{error}");
    let mut sh = phone_shell(&target, PAIRED, "  0 valid identities found\n");
    let error = companion_with(&mut sh, &target, &args(&["--device"])).unwrap_err();
    assert!(error.contains("no \"Apple Development: …\" identity"), "{error}");
    assert!(sh.of("codesign").is_empty());
}

#[test]
fn the_property_list_names_the_scene_delegate_and_every_language() {
    let plist = info_plist(&["de".into(), "en".into()]);
    assert!(plist.contains("<string>IDECompanionSceneDelegate</string>"));
    assert!(plist.contains("<string>de</string>") && plist.contains("<string>en</string>"));
    assert!(plist.contains(COMPANION_BUNDLE_ID));
    assert!(plist.contains("<key>NSMicrophoneUsageDescription</key>"));
    assert!(plist.contains("<key>NSCameraUsageDescription</key>"));
    let strings =
        "\"Sprechen\" = \"Talk\";\n\"{} hört zu, wenn du mit deinen Arbeitsbereichen sprichst.\" = \"{} listens.\";";
    assert_eq!(translated(strings, MICROPHONE).as_deref(), Some("{} listens."));
    assert_eq!(translated(strings, "fehlt"), None);
    assert!(plist.contains("<string>audio</string>") && plist.contains("<string>remote-notification</string>"));
}

#[test]
fn entitlements_name_the_container_its_environment_and_the_push_environment() {
    let development = entitlements_plist(false, "development");
    assert!(development.contains("<string>Development</string>"));
    assert!(development.contains("<key>aps-environment</key>\n\t<string>development</string>"));
    assert!(development.contains(&format!("<string>{TEAM_ID}.{COMPANION_BUNDLE_ID}</string>")));
    let production = entitlements_plist(true, "production");
    assert!(production.contains("<string>Production</string>") && !production.contains("Development"));
    assert_ne!(hash(&development), hash(&production));
    assert_eq!(hash(&development), hash(&entitlements_plist(false, "development")));
}

#[test]
fn the_launched_process_is_read_from_what_simctl_printed() {
    assert_eq!(
        process_of(&format!("{COMPANION_BUNDLE_ID}: 4711\n")).as_deref(),
        Some("4711")
    );
    assert_eq!(process_of("An error was encountered"), None);
}
