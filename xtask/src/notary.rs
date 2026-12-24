//! Apple's notary service: signing in to it, sending it the app and the image and stapling the app's ticket.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::*;

/// Created once with `xcrun notarytool store-credentials notary --apple-id <Apple ID> --team-id <team ID>`, the same
/// profile Splat and Lowspeak use.
const PROFILE: &str = "notary";

/// The arguments notarytool signs in with.
pub(crate) struct Login(Vec<String>);

impl Login {
    /// The App Store Connect key TestFlight uploads sign in with, else the keychain profile, which macOS does not hand
    /// out while the screen is locked.
    pub(crate) fn of_this_mac() -> Login {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        home.and_then(|home| Login::with_key(&home, companion::api_key()?))
            .unwrap_or_else(Login::profile)
    }

    fn with_key(home: &Path, (key, issuer): (String, String)) -> Option<Login> {
        let file = home.join(format!(".appstoreconnect/private_keys/AuthKey_{key}.p8"));
        let path = file.is_file().then(|| file.display().to_string())?;
        Some(Login(
            ["--key", &path, "--key-id", &key, "--issuer", &issuer]
                .map(str::to_string)
                .into(),
        ))
    }

    pub(crate) fn profile() -> Login {
        Login(["--keychain-profile", PROFILE].map(str::to_string).into())
    }
}

/// Signs in to the notary service before the build for both processors, which takes many minutes.
pub(crate) fn check_login(sh: &mut dyn Shell, login: &Login) -> Result<(), String> {
    sh.run(
        Command::new("xcrun")
            .args(["notarytool", "history"])
            .args(&login.0)
            .stdout(Stdio::null()),
    )
    .map_err(|e| {
        format!(
            "{e}\nno usable notarization login: put the App Store Connect key TestFlight uses into ~/.appstoreconnect \
             (docs/development.md), or create the keychain profile with `xcrun notarytool store-credentials {PROFILE} \
             --apple-id <Apple ID> --team-id <team ID>`, which works only while the screen is unlocked"
        )
    })
}

/// Has Apple notarize the app and staples the ticket to it. The image's own ticket reaches Gatekeeper only when the
/// image is opened in the Finder; Homebrew copies the app out otherwise, which would need a connection on first launch.
pub(crate) fn notarize_app(sh: &mut dyn Shell, login: &Login, app: &Path) -> Result<(), String> {
    let archive = app.with_extension("zip");
    sh.run(
        Command::new("ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(app)
            .arg(&archive),
    )?;
    notarize(sh, login, &archive)?;
    files::remove_file(&archive)?;
    sh.run(Command::new("xcrun").args(["stapler", "staple"]).arg(app))
}

/// Uploads a disk image or zip archive to Apple's notary service and waits for the verdict; on a rejection it prints
/// the service's log, which names each problem.
pub(crate) fn notarize(sh: &mut dyn Shell, login: &Login, file: &Path) -> Result<(), String> {
    println!("waiting for Apple's notary service, usually a few minutes");
    let mut submit = Command::new("xcrun");
    submit
        .args(["notarytool", "submit"])
        .args(&login.0)
        .args(["--wait", "--output-format", "json"])
        .arg(file)
        .stderr(Stdio::inherit());
    let out = sh.output(&mut submit).map_err(|e| format!("{submit:?}: {e}"))?;
    let result = String::from_utf8_lossy(&out.stdout);
    let status = json_string(&result, "status");
    if status == Some("Accepted") && out.status.success() {
        return Ok(());
    }
    if let Some(id) = json_string(&result, "id") {
        let _ = sh.run(Command::new("xcrun").args(["notarytool", "log", id]).args(&login.0));
    }
    Err(format!(
        "notarization failed: status {}, notarytool {}",
        status.unwrap_or("unknown"),
        out.status
    ))
}

/// The value of a top-level string field in notarytool's flat JSON output.
fn json_string<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let rest = &json[json.find(&format!("\"{key}\""))? + key.len() + 2..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    rest.split('"').next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::fake::{Fake, scratch};

    #[test]
    fn the_api_key_signs_in_where_its_file_is_and_the_profile_otherwise() {
        let home = scratch("notary-login");
        let named = || ("K1".to_string(), "I1".to_string());
        assert!(Login::with_key(&home, named()).is_none());
        let keys = home.join(".appstoreconnect/private_keys");
        std::fs::create_dir_all(&keys).unwrap();
        std::fs::write(keys.join("AuthKey_K1.p8"), "key").unwrap();
        let login = Login::with_key(&home, named()).unwrap();
        let mut sh = Fake::new(|_: &Command, _: &str| (0, String::new()));
        check_login(&mut sh, &login).unwrap();
        let file = keys.join("AuthKey_K1.p8");
        assert_eq!(
            sh.commands,
            [format!(
                "xcrun notarytool history --key {} --key-id K1 --issuer I1",
                file.display()
            )]
        );
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_notary_verdict_is_read_from_its_json() {
        let json = r#"{"id":"2b1c-77","message":"Processing complete","status":"Invalid"}"#;
        assert_eq!(json_string(json, "status"), Some("Invalid"));
        assert_eq!(json_string(json, "id"), Some("2b1c-77"));
        assert_eq!(json_string(json, "missing"), None);
    }
}
