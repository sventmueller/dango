//! The companion app on the user's own iPhone: built for `aarch64-apple-ios`, signed with the team's Apple Development
//! certificate and the development profile that names the phone, then installed and started over `devicectl`.

use std::path::{Path, PathBuf};
use std::process::Command;

use ide_product::COMPANION_BUNDLE_ID;

use super::{PACKAGE, assemble, cargo, dir, entitlements_plist};
use crate::*;

const TARGET: &str = "aarch64-apple-ios";
const PROFILE: &str = "assets/provisioning/companion-development.mobileprovision";
const WIDGET_PROFILE: &str = "assets/provisioning/widget-development.mobileprovision";

/// Builds, signs, installs and starts the app on the first paired iPhone; `demo` starts it on the sample data.
pub(super) fn install(sh: &mut dyn Shell, target: &Path, demo: bool) -> Result<(), String> {
    let mut cargo = cargo(sh, target)?;
    cargo.args(["build", "--package", PACKAGE, "--target", TARGET]);
    sh.run(&mut cargo)?;
    let app = assemble(target, &target.join(TARGET).join("debug").join(PACKAGE))?;
    files::copy(root().join(PROFILE), app.join("embedded.mobileprovision"))?;
    let entitlements = dir(target).join("device.entitlements");
    files::write(&entitlements, with_debugging(&entitlements_plist(true, "development")))?;
    let identity = crate::icloud::development_identity(sh)?;
    let widget = super::widget::Platform::Phone {
        profile: &root().join(WIDGET_PROFILE),
        identity: &identity,
        store: false,
    };
    super::widget::embed(sh, target, &app, &widget, &|plist| {
        plist.replace("iPhoneSimulator", "iPhoneOS")
    })?;
    sh.run(
        Command::new("codesign")
            .args(["--force", "--sign", &identity, "--entitlements"])
            .arg(&entitlements)
            .arg(&app),
    )?;
    let phone = phone(sh, target)?;
    sh.run(
        devicectl()
            .args(["device", "install", "app", "--device", &phone])
            .arg(&app),
    )?;
    let mut launch = devicectl();
    launch.args([
        "device",
        "process",
        "launch",
        "--terminate-existing",
        "--device",
        &phone,
        COMPANION_BUNDLE_ID,
    ]);
    if demo {
        launch.arg("-demo");
    }
    sh.run(&mut launch)?;
    println!("{}", app.display());
    Ok(())
}

fn devicectl() -> Command {
    let mut command = Command::new("xcrun");
    command.arg("devicectl");
    command
}

/// A development profile lets the app be attached to, which its log on the phone needs.
fn with_debugging(plist: &str) -> String {
    plist.replacen("<dict>\n", "<dict>\n\t<key>get-task-allow</key>\n\t<true/>\n", 1)
}

/// The CoreDevice id of the first paired physical iPhone.
fn phone(sh: &mut dyn Shell, target: &Path) -> Result<String, String> {
    let listing: PathBuf = dir(target).join("devices.json");
    sh.stdout(devicectl().args(["list", "devices", "--json-output"]).arg(&listing))?;
    let text = files::read_to_string(&listing)?;
    first_phone(&text).ok_or("no paired iPhone: connect it once by cable and trust this Mac".into())
}

fn first_phone(listing: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(listing).ok()?;
    json["result"]["devices"].as_array()?.iter().find_map(|device| {
        let physical = device["hardwareProperties"]["reality"] == "physical";
        let phone =
            device["hardwareProperties"]["platform"] == "iOS" && device["hardwareProperties"]["deviceType"] == "iPhone";
        let paired = device["connectionProperties"]["pairingState"] == "paired";
        (physical && phone && paired).then(|| device["identifier"].as_str().map(str::to_owned))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_paired_physical_iphone_is_picked() {
        let listing = r#"{"result":{"devices":[
            {"identifier":"SIM","hardwareProperties":{"reality":"simulated","platform":"iOS","deviceType":"iPhone"},
             "connectionProperties":{"pairingState":"paired"}},
            {"identifier":"PAD","hardwareProperties":{"reality":"physical","platform":"iOS","deviceType":"iPad"},
             "connectionProperties":{"pairingState":"paired"}},
            {"identifier":"PHONE","hardwareProperties":{"reality":"physical","platform":"iOS","deviceType":"iPhone"},
             "connectionProperties":{"pairingState":"paired"}}]}}"#;
        assert_eq!(first_phone(listing).as_deref(), Some("PHONE"));
        assert!(with_debugging("<dict>\n</dict>").contains("get-task-allow"));
        assert!(std::path::Path::new(PROFILE).extension().is_some());
    }
}
