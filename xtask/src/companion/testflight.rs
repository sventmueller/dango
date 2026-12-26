//! The companion app for TestFlight: built for `aarch64-apple-ios` in release, signed with the team's Apple Distribution
//! certificate and its App Store profile, packed into an `.ipa` and uploaded to App Store Connect with an API key.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use ide_product::TEAM_ID;

use super::source::{RELEASED, Source};
use super::{PACKAGE, assemble, cargo, dir, entitlements_plist};
use crate::git::Git;
use crate::*;

const TARGET: &str = "aarch64-apple-ios";
const PROFILE: &str = "assets/provisioning/companion-appstore.mobileprovision";
const WIDGET_PROFILE: &str = "assets/provisioning/widget-appstore.mobileprovision";

/// The App Store Connect API key altool signs in with; it finds the key file `AuthKey_<id>.p8` itself in
/// `~/.appstoreconnect/private_keys`. Without the variables the key is the only file there and the issuer the content
/// of `~/.appstoreconnect/issuer_id`, since a deploy may run in a shell that did not read `.zshrc`.
const KEY_ID: &str = "APP_STORE_CONNECT_KEY_ID";
const ISSUER_ID: &str = "APP_STORE_CONNECT_ISSUER_ID";

/// Builds, signs and uploads the app; App Store Connect hands it to TestFlight once it processed it.
pub(super) fn upload(sh: &mut dyn Shell, target: &Path) -> Result<(), String> {
    let git = Git::at(&root());
    let released = std::env::var(RELEASED).ok();
    let source = Source::of(sh, &git, released.as_deref())?;
    upload_with(sh, target, api_key(), &build_number(), &mut |sh| {
        source.unchanged(sh, &git)
    })?;
    crate::phone_first::uploaded(&root().join("dist"), &source.messages)
}

/// The id of this Mac's App Store Connect API key and its issuer.
pub(crate) fn api_key() -> Option<(String, String)> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let named = (std::env::var(KEY_ID).ok(), std::env::var(ISSUER_ID).ok());
    home.and_then(|home| credentials(&home, named))
}

/// `upload` signed in with `credentials`, the key id and issuer, as `build`, once `check` let the finished app pass.
fn upload_with(
    sh: &mut dyn Shell,
    target: &Path,
    credentials: Option<(String, String)>,
    build: &str,
    check: &mut dyn FnMut(&mut dyn Shell) -> Result<(), String>,
) -> Result<(), String> {
    let (key, issuer) = credentials.ok_or_else(missing_key)?;
    let profile = root().join(PROFILE);
    if !profile.exists() {
        return Err(format!(
            "{PROFILE} is missing: create an App Store profile for the companion's App ID with the Apple Distribution \
             certificate in the developer account and save it there"
        ));
    }
    let identity = distribution_identity(&sh.stdout(Command::new("security").args([
        "find-identity",
        "-v",
        "-p",
        "codesigning",
    ]))?)?;
    let ipa = package(sh, target, &profile, &identity, build)?;
    check(sh)?;
    sh.run(
        Command::new("xcrun")
            .args(["altool", "--upload-app", "--type", "ios", "--file"])
            .arg(&ipa)
            .args(["--apiKey", &key, "--apiIssuer", &issuer]),
    )?;
    println!("{}", ipa.display());
    Ok(())
}

/// The key id and issuer: those `named` by the variables, else what `home`'s `.appstoreconnect` holds.
fn credentials(home: &Path, named: (Option<String>, Option<String>)) -> Option<(String, String)> {
    let folder = home.join(".appstoreconnect");
    let key = named.0.or_else(|| {
        let keys: Vec<String> = std::fs::read_dir(folder.join("private_keys"))
            .ok()?
            .filter_map(|entry| key_id(&entry.ok()?.file_name().to_string_lossy()))
            .collect();
        (keys.len() == 1).then(|| keys[0].clone())
    })?;
    let issuer = named.1.or_else(|| {
        Some(
            std::fs::read_to_string(folder.join("issuer_id"))
                .ok()?
                .trim()
                .to_owned(),
        )
    })?;
    Some((key, issuer))
}

fn key_id(file: &str) -> Option<String> {
    Some(file.strip_prefix("AuthKey_")?.strip_suffix(".p8")?.to_owned())
}

fn missing_key() -> String {
    format!(
        "no App Store Connect API key: put its AuthKey_<id>.p8 into ~/.appstoreconnect/private_keys and its issuer \
         into ~/.appstoreconnect/issuer_id, or name them in {KEY_ID} and {ISSUER_ID}"
    )
}

fn package(sh: &mut dyn Shell, target: &Path, profile: &Path, identity: &str, build: &str) -> Result<PathBuf, String> {
    let mut cargo = cargo(sh, target)?;
    cargo.args(["build", "--release", "--package", PACKAGE, "--target", TARGET]);
    sh.run(&mut cargo)?;
    let app = assemble(target, &target.join(TARGET).join("release").join(PACKAGE))?;
    files::copy(profile, app.join("embedded.mobileprovision"))?;
    files::write(app.join("PrivacyInfo.xcprivacy"), PRIVACY)?;
    let plist = app.join("Info.plist");
    let toolchain = Toolchain::of_this_mac(sh)?;
    files::write(&plist, for_store(&files::read_to_string(&plist)?, &toolchain, build))?;
    let widget = super::widget::Platform::Phone {
        profile: &root().join(WIDGET_PROFILE),
        identity,
        store: true,
    };
    super::widget::embed(sh, target, &app, &widget, &|plist| for_store(&plist, &toolchain, build))?;
    let entitlements = dir(target).join("appstore.entitlements");
    files::write(&entitlements, entitlements_plist(true, "production"))?;
    sh.run(
        Command::new("codesign")
            .args(["--force", "--sign", identity, "--entitlements"])
            .arg(&entitlements)
            .arg(&app),
    )?;
    let staging = dir(target).join("ipa");
    if staging.exists() {
        files::remove_dir_all(&staging)?;
    }
    let payload = staging.join("Payload");
    files::create_dir_all(&payload)?;
    sh.run(
        Command::new("ditto")
            .arg(&app)
            .arg(payload.join(app.file_name().ok_or("no app name")?)),
    )?;
    let ipa = dir(target).join(format!("{PACKAGE}.ipa"));
    sh.run(
        Command::new("ditto")
            .args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
            .arg(&payload)
            .arg(&ipa),
    )?;
    Ok(ipa)
}

/// App Store Connect refuses a build number it has seen for the version, and each upload is a new build.
fn build_number() -> String {
    let minutes = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() / 60);
    minutes.to_string()
}

/// The SDK and Xcode the program was built with, which App Store Connect checks in the property list.
struct Toolchain {
    sdk_version: String,
    sdk_build: String,
    xcode: String,
    xcode_build: String,
    mac_build: String,
}

impl Toolchain {
    fn of_this_mac(sh: &mut dyn Shell) -> Result<Toolchain, String> {
        let version = sh.stdout(Command::new("xcodebuild").arg("-version"))?;
        let (xcode, xcode_build) = xcode_version(&version).ok_or(format!("xcodebuild -version: {version}"))?;
        let mut sdk = |flag: &str| sh.stdout(Command::new("xcrun").args(["--sdk", "iphoneos", flag]));
        let sdk_version = sdk("--show-sdk-version")?.trim().to_owned();
        let sdk_build = sdk("--show-sdk-build-version")?.trim().to_owned();
        Ok(Toolchain {
            sdk_version,
            sdk_build,
            xcode,
            xcode_build,
            mac_build: sh
                .stdout(Command::new("sw_vers").arg("-buildVersion"))?
                .trim()
                .to_owned(),
        })
    }
}

/// Xcode's version as `DTXcode` writes it, `27.2` as `2720`, and its build.
fn xcode_version(output: &str) -> Option<(String, String)> {
    let mut lines = output.lines();
    let version = lines.next()?.strip_prefix("Xcode ")?.trim();
    let build = lines.next()?.strip_prefix("Build version ")?.trim();
    let mut parts = version.split('.').map(|p| p.parse::<u32>().ok());
    let (major, minor, patch) = (
        parts.next()??,
        parts.next().flatten().unwrap_or(0),
        parts.next().flatten().unwrap_or(0),
    );
    Some((format!("{major}{minor}{patch}"), build.to_owned()))
}

/// The simulator's property list made into the one of an App Store build.
fn for_store(plist: &str, tool: &Toolchain, build: &str) -> String {
    let version = format!(
        "\t<key>CFBundleVersion</key>\n\t<string>{}</string>",
        ide_product::VERSION
    );
    let keys = format!(
        "\t<key>DTPlatformName</key>\n\t<string>iphoneos</string>\n\
         \t<key>DTPlatformVersion</key>\n\t<string>{v}</string>\n\
         \t<key>DTPlatformBuild</key>\n\t<string>{b}</string>\n\
         \t<key>DTSDKName</key>\n\t<string>iphoneos{v}</string>\n\
         \t<key>DTSDKBuild</key>\n\t<string>{b}</string>\n\
         \t<key>DTXcode</key>\n\t<string>{x}</string>\n\
         \t<key>DTXcodeBuild</key>\n\t<string>{xb}</string>\n\
         \t<key>DTCompiler</key>\n\t<string>com.apple.compilers.llvm.clang.1_0</string>\n\
         \t<key>BuildMachineOSBuild</key>\n\t<string>{m}</string>\n\
         \t<key>ITSAppUsesNonExemptEncryption</key>\n\t<false/>\n\
         \t<key>UIRequiredDeviceCapabilities</key>\n\t<array>\n\t\t<string>arm64</string>\n\t</array>\n</dict>\n</plist>\n",
        v = tool.sdk_version,
        b = tool.sdk_build,
        x = tool.xcode,
        xb = tool.xcode_build,
        m = tool.mac_build,
    );
    plist
        .replace("<string>iPhoneSimulator</string>", "<string>iPhoneOS</string>")
        .replace(
            &version,
            &format!("\t<key>CFBundleVersion</key>\n\t<string>{build}</string>"),
        )
        .replace("</dict>\n</plist>\n", &keys)
}

/// The APIs with a required reason the program calls: the standard library reads file dates, the cost view keeps its
/// choice in the user defaults.
const PRIVACY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>NSPrivacyTracking</key>
	<false/>
	<key>NSPrivacyTrackingDomains</key>
	<array/>
	<key>NSPrivacyCollectedDataTypes</key>
	<array/>
	<key>NSPrivacyAccessedAPITypes</key>
	<array>
		<dict>
			<key>NSPrivacyAccessedAPIType</key>
			<string>NSPrivacyAccessedAPICategoryFileTimestamp</string>
			<key>NSPrivacyAccessedAPITypeReasons</key>
			<array>
				<string>C617.1</string>
			</array>
		</dict>
		<dict>
			<key>NSPrivacyAccessedAPIType</key>
			<string>NSPrivacyAccessedAPICategoryUserDefaults</string>
			<key>NSPrivacyAccessedAPITypeReasons</key>
			<array>
				<string>CA92.1</string>
			</array>
		</dict>
	</array>
</dict>
</plist>
"#;

/// The hash of the team's Apple Distribution identity, which carries the team id in its name.
fn distribution_identity(listed: &str) -> Result<String, String> {
    let team = format!("({TEAM_ID})\"");
    let found: Vec<&str> = listed
        .lines()
        .filter_map(|line| {
            let (_, entry) = line.trim().split_once(") ")?;
            let (hash, label) = entry.split_once(' ')?;
            (label.starts_with("\"Apple Distribution: ") && label.ends_with(&team)).then_some(hash)
        })
        .collect();
    match found.as_slice() {
        [hash] => Ok((*hash).to_owned()),
        [] => Err(format!(
            "no \"Apple Distribution: … ({TEAM_ID})\" identity in the keychain"
        )),
        _ => Err(format!(
            "several \"Apple Distribution: … ({TEAM_ID})\" identities in the keychain; keep one"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{built, rustup};
    use super::*;
    use crate::shell::fake::{Answer, Fake, scratch};

    const DISTRIBUTION: &str = "  1) DIST \"Apple Distribution: Sven Mueller (TEAM)\"\n";

    /// A shell for the upload whose keychain lists `identities`.
    fn store(target: &Path, identities: String) -> Fake<impl FnMut(&Command, &str) -> Answer> {
        let program = target.join(TARGET).join("release").join(PACKAGE);
        Fake::new(move |_: &Command, line: &str| {
            if let Some(answer) = rustup(line) {
                return answer;
            }
            match line {
                l if l.starts_with("/tc/bin/cargo build") => built(&program),
                "security find-identity -v -p codesigning" => (0, identities.clone()),
                "xcodebuild -version" => (0, "Xcode 27.2\nBuild version 27B52\n".into()),
                "xcrun --sdk iphoneos --show-sdk-version" => (0, "27.2\n".into()),
                "xcrun --sdk iphoneos --show-sdk-build-version" => (0, "24B8118\n".into()),
                "sw_vers -buildVersion" => (0, "26B131\n".into()),
                l if l.starts_with("xcrun otool -l") => (0, super::super::entry::tests::LINKED.into()),
                l if l.starts_with("xcrun dyld_info -fixups") => (0, super::super::entry::tests::FIXUPS.into()),
                _ => (0, String::new()),
            }
        })
    }

    #[test]
    fn the_upload_signs_for_the_store_packs_an_ipa_and_hands_it_to_altool() {
        let target = scratch("companion-testflight");
        let stale = target.join("companion/ipa/Payload/old.app");
        std::fs::create_dir_all(&stale).unwrap();
        let mut sh = store(&target, DISTRIBUTION.replace("TEAM", TEAM_ID));
        let credentials = Some(("KEY".into(), "ISSUER".into()));
        upload_with(&mut sh, &target, credentials, "29999999", &mut |_| Ok(())).unwrap();
        assert!(!stale.exists(), "the staging folder starts empty");
        let dir = target.join("companion");
        let app = dir.join(format!("{}.app", ide_product::NAME));
        let ipa = dir.join(format!("{PACKAGE}.ipa"));
        let tail: Vec<&str> = sh
            .commands
            .iter()
            .map(String::as_str)
            .skip_while(|l| !l.starts_with("codesign"))
            .collect();
        assert_eq!(
            tail,
            [
                format!(
                    "codesign --force --sign DIST --entitlements {} {}",
                    dir.join("widget-iphoneos.entitlements").display(),
                    app.join("PlugIns/DangoWidget.appex").display()
                ),
                format!(
                    "codesign --force --sign DIST --entitlements {} {}",
                    dir.join("appstore.entitlements").display(),
                    app.display()
                ),
                format!(
                    "ditto {} {}",
                    app.display(),
                    dir.join("ipa/Payload").join(app.file_name().unwrap()).display()
                ),
                format!(
                    "ditto -c -k --sequesterRsrc --keepParent {} {}",
                    dir.join("ipa/Payload").display(),
                    ipa.display()
                ),
                format!(
                    "xcrun altool --upload-app --type ios --file {} --apiKey KEY --apiIssuer ISSUER",
                    ipa.display()
                ),
            ]
        );
        assert!(sh.commands.contains(&format!(
            "/tc/bin/cargo build --release --package {PACKAGE} --target {TARGET}"
        )));
        let plist = std::fs::read_to_string(app.join("Info.plist")).unwrap();
        assert!(plist.contains("<key>CFBundleVersion</key>\n\t<string>29999999</string>"));
        assert!(plist.contains("<string>2720</string>") && plist.contains("<string>26B131</string>"));
        assert!(plist.contains("<string>iphoneos27.2</string>") && plist.contains("<string>24B8118</string>"));
        assert_eq!(
            std::fs::read_to_string(app.join("PrivacyInfo.xcprivacy")).unwrap(),
            PRIVACY
        );
        assert!(app.join("embedded.mobileprovision").exists());
        let entitlements = std::fs::read_to_string(dir.join("appstore.entitlements")).unwrap();
        assert!(entitlements.contains("<string>production</string>") && !entitlements.contains("get-task-allow"));
    }

    #[test]
    fn the_upload_needs_a_key_and_the_teams_distribution_identity() {
        let target = scratch("companion-testflight-missing");
        let mut sh = store(&target, DISTRIBUTION.replace("TEAM", TEAM_ID));
        let error = upload_with(&mut sh, &target, None, "1", &mut |_| Ok(())).unwrap_err();
        assert_eq!(error, missing_key());
        assert!(sh.commands.is_empty());
        let mut sh = store(&target, DISTRIBUTION.repeat(2).replace("TEAM", TEAM_ID));
        let error = upload_with(&mut sh, &target, Some(("K".into(), "I".into())), "1", &mut |_| Ok(())).unwrap_err();
        assert!(error.starts_with("several \"Apple Distribution"), "{error}");
        assert_eq!(sh.commands, ["security find-identity -v -p codesigning"]);
    }

    #[test]
    fn an_app_whose_source_changed_meanwhile_is_not_uploaded() {
        let target = scratch("companion-testflight-changed");
        let mut sh = store(&target, DISTRIBUTION.replace("TEAM", TEAM_ID));
        let credentials = Some(("K".into(), "I".into()));
        let error = upload_with(&mut sh, &target, credentials, "1", &mut |_| Err("changed".into())).unwrap_err();
        assert_eq!(error, "changed");
        assert!(
            sh.of("ditto").len() == 2 && sh.of("xcrun altool").is_empty(),
            "{:?}",
            sh.commands
        );
    }

    #[test]
    fn a_broken_xcode_version_stops_the_upload_before_signing() {
        let target = scratch("companion-testflight-xcode");
        let program = target.join(TARGET).join("release").join(PACKAGE);
        let identities = DISTRIBUTION.replace("TEAM", TEAM_ID);
        let mut sh = Fake::new(move |_: &Command, line: &str| {
            rustup(line).unwrap_or_else(|| match line {
                l if l.starts_with("/tc/bin/cargo build") => built(&program),
                "security find-identity -v -p codesigning" => (0, identities.clone()),
                _ => (0, "odd\n".into()),
            })
        });
        let error = upload_with(&mut sh, &target, Some(("K".into(), "I".into())), "1", &mut |_| Ok(())).unwrap_err();
        assert_eq!(error, "xcodebuild -version: odd\n");
        assert!(sh.of("codesign").is_empty());
    }

    #[test]
    fn credentials_come_from_the_variables_or_the_one_key_in_the_home_folder() {
        let home = scratch("companion-credentials");
        let named = (Some("K".to_string()), Some("I".to_string()));
        assert_eq!(credentials(&home, named), Some(("K".into(), "I".into())));
        assert_eq!(credentials(&home, (None, Some("I".into()))), None);
        let folder = home.join(".appstoreconnect");
        std::fs::create_dir_all(folder.join("private_keys")).unwrap();
        std::fs::write(folder.join("private_keys/AuthKey_ABC123.p8"), "").unwrap();
        std::fs::write(folder.join("private_keys/.DS_Store"), "").unwrap();
        assert_eq!(credentials(&home, (None, None)), None, "no issuer yet");
        std::fs::write(folder.join("issuer_id"), "  issuer-uuid\n").unwrap();
        assert_eq!(
            credentials(&home, (None, None)),
            Some(("ABC123".into(), "issuer-uuid".into()))
        );
        assert_eq!(
            credentials(&home, (None, Some("I".into()))),
            Some(("ABC123".into(), "I".into()))
        );
        std::fs::write(folder.join("private_keys/AuthKey_DEF456.p8"), "").unwrap();
        assert_eq!(credentials(&home, (None, None)), None, "two keys leave the choice open");
        assert!(missing_key().contains(KEY_ID) && missing_key().contains(ISSUER_ID));
    }

    #[test]
    fn build_numbers_count_minutes_and_grow() {
        let first: u64 = build_number().parse().unwrap();
        assert!(first > 29_000_000, "{first}");
        assert!(build_number().parse::<u64>().unwrap() >= first);
    }

    #[test]
    fn the_store_build_names_the_device_its_toolchain_and_a_new_build_number() {
        let tool = Toolchain {
            sdk_version: "27.2".into(),
            sdk_build: "24B8118".into(),
            xcode: "2720".into(),
            xcode_build: "27B52".into(),
            mac_build: "26B131".into(),
        };
        let simulator = super::super::info_plist(&["de".into()]);
        let store = for_store(&simulator, &tool, "29999999");
        assert!(store.contains("<string>iPhoneOS</string>") && !store.contains("iPhoneSimulator"));
        assert!(store.contains("<key>CFBundleVersion</key>\n\t<string>29999999</string>"));
        assert!(store.contains("<string>iphoneos27.2</string>"));
        assert!(store.contains("<key>ITSAppUsesNonExemptEncryption</key>\n\t<false/>"));
        assert!(store.contains("<string>arm64</string>"));
        assert!(store.trim_end().ends_with("</dict>\n</plist>"));
        assert_eq!(store.matches("</dict>\n</plist>").count(), 1);
    }

    #[test]
    fn xcode_versions_read_as_dtxcode_writes_them() {
        assert_eq!(
            xcode_version("Xcode 27.2\nBuild version 27B52\n"),
            Some(("2720".into(), "27B52".into()))
        );
        assert_eq!(xcode_version("Xcode 26.0.1\nBuild version 17A400\n").unwrap().0, "2601");
        assert_eq!(xcode_version("nothing"), None);
    }

    #[test]
    fn only_the_teams_distribution_identity_is_picked() {
        let listed = format!(
            "  1) AAA \"Developer ID Application: Sven Mueller ({TEAM_ID})\"\n  2) BBB \"Apple Distribution: Sven \
             Mueller ({TEAM_ID})\"\n  3) CCC \"Apple Development: Sven Mueller (N387WGNX27)\"\n  4) DDD \"Apple \
             Distribution: Other (XXXXXXXXXX)\"\n     4 valid identities found\n"
        );
        assert_eq!(distribution_identity(&listed).as_deref(), Ok("BBB"));
        assert!(distribution_identity("  0 valid identities found\n").is_err());
        assert_eq!(key_id("AuthKey_2U8PG4WMYD.p8").as_deref(), Some("2U8PG4WMYD"));
        assert_eq!(key_id(".DS_Store"), None);
    }
}
