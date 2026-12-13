//! Pairing a remote host's Linux server with this account's iCloud (E298): after each connect the Mac asks the
//! server over the ssh master whether it has a web auth token CloudKit still takes, and if not fetches one with
//! `CKFetchWebAuthTokenOperation` and hands it over on standard input. The user does nothing; only a Mac with the
//! iPhone link turned on pairs, as only then the user wants the iPhone to see the server.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use ide_cloud_web::Environment;
use ide_core::explain::Explained;
use ide_core::settings::Settings;
use ide_remote::Connection;

/// How long a command on the server may take before the Mac gives up on it.
const ON_SERVER: Duration = Duration::from_secs(20);

/// The remote workspace whose connection was made, as its server there keeps it for the iPhone.
pub(crate) struct Held {
    /// Its copy on this Mac, by which the app finds the workspace again.
    pub base: PathBuf,
    /// This Mac's name, which the server keeps the workspace for.
    pub by: String,
    pub workspace: ide_wire::HeldWorkspace,
}

/// The connection of a remote workspace was made: has its server there keep the workspace, notes whether that server
/// shows it to the iPhone itself, and pairs the server in the background when it needs a token (stage 6d).
pub(crate) fn connected(connection: Arc<Connection>, held: Held) {
    if !super::entitled() || !Settings::load_user().get(&super::ENABLED) {
        return;
    }
    ide_core::thread::detach_or_run("pairing a server with iCloud", move || {
        let status = run(
            &connection,
            &ide_remote::with_server(r#""$_ide_server" cloud-status"#),
            None,
        );
        let status = status.unwrap_or_default();
        if !status.is_empty() {
            served(&held.base, hold(&connection, &held.by, &held.workspace));
        }
        super::grant::remote(Arc::clone(&connection));
        published(&held.base, is_paired(&status));
        if web_access_off(&status) {
            tell_web_access_off();
        }
        if !wants_pairing(&status) {
            return;
        }
        let environment = environment();
        let cloud = ide_cloud::Cloud::new(&ide_cloud_web::container()).at(ide_cloud::Priority::Control);
        cloud.fetch_web_auth_token(&ide_cloud_web::api_token(environment), move |fetched| {
            let token = match fetched {
                Ok(token) => token,
                Err(why) => return ide_core::diag::report("fetching a web auth token for a server", why),
            };
            ide_core::thread::detach_or_run("handing a server its web auth token", move || {
                let handed = handed(environment, &token);
                let script = ide_remote::with_server(r#""$_ide_server" cloud-token"#);
                // CloudKit may still refuse the token, so the Mac keeps showing the workspace until the next
                // connection's status says the server writes.
                if let Err(why) = run(&connection, &script, Some(&handed)) {
                    ide_core::diag::report("handing a server its web auth token", why.0);
                }
            });
        });
    });
}

/// The user let the remote workspace `held` run programs on its server: has the server keep it again, now trusted, so
/// its Software Factory takes orders there.
pub(crate) fn trusted(connection: Arc<Connection>, held: Held) {
    if !super::entitled() || !Settings::load_user().get(&super::ENABLED) {
        return;
    }
    ide_core::thread::detach_or_run("having a server trust a remote workspace", move || {
        served(&held.base, hold(&connection, &held.by, &held.workspace));
    });
}

/// Whether the server's answer to `cloud-status` says it writes to iCloud with a token CloudKit takes.
fn is_paired(status: &str) -> bool {
    status.split_whitespace().next() == Some("paired")
}

/// Has the server through `connection` keep `workspace` for the iPhone in Mac `by`'s name, and the id it shows it by;
/// a server too old for `hold` keeps nothing, and one too old to print the id gives none.
fn hold(connection: &Connection, by: &str, workspace: &ide_wire::HeldWorkspace) -> Option<String> {
    let held = serde_json::json!({ "by": by, "workspaces": [workspace] }).to_string();
    let script = ide_remote::with_server(r#""$_ide_server" hold"#);
    match run(connection, &script, Some(&held)) {
        Ok(printed) => first_id(&printed),
        Err(why) => {
            ide_core::diag::report("having a server keep a remote workspace", why.0);
            None
        }
    }
}

/// The first id `hold` printed.
fn first_id(printed: &str) -> Option<String> {
    let id = printed.lines().next()?.trim();
    (!id.is_empty() && !id.contains(char::is_whitespace)).then(|| id.to_owned())
}

/// Notes on the main thread the id the server of the remote workspace with copy `base` shows it to the iPhone by.
fn served(base: &std::path::Path, id: Option<String>) {
    let base = base.to_path_buf();
    ide_core::main_thread::main_soon(move || {
        if let Some(remote) = ide_ui_remote::remote_of(&base)
            && remote.served() != id
        {
            remote.set_served(id);
            ide_ui_companion::changed();
        }
    });
}

/// Notes on the main thread whether the server of the remote workspace with copy `base` shows it to the iPhone.
fn published(base: &std::path::Path, published: bool) {
    let base = base.to_path_buf();
    ide_core::main_thread::main_soon(move || {
        if let Some(remote) = ide_ui_remote::remote_of(&base)
            && remote.published() != published
        {
            remote.set_published(published);
            ide_ui_companion::changed();
        }
    });
}

/// Whether the server's answer to `cloud-status` asks for a token; no answer means no server there.
fn wants_pairing(status: &str) -> bool {
    matches!(status.split_whitespace().next(), Some("unpaired" | "stale"))
}

/// Whether the server's answer to `cloud-status` says the account keeps its iCloud data off the web.
fn web_access_off(status: &str) -> bool {
    let mut words = status.split_whitespace();
    words.next() == Some("stale") && words.next() == Some(ide_cloud_web::WEB_ACCESS_OFF)
}

/// Tells the user which iCloud setting a Linux server needs, since the iPhone cannot hear it from the server.
fn tell_web_access_off() {
    let message = ide_ui_common::notify::Message {
        title: splat_i18n::t("Linux-Server ohne iCloud").to_owned(),
        subtitle: String::new(),
        body: splat_i18n::t(
            "Erweiterter Datenschutz hält deine iCloud-Daten vom Web fern. Schalte in den Systemeinstellungen unter Apple Account ▸ iCloud „Auf iCloud-Daten im Web zugreifen“ ein, damit das iPhone den Server sieht.",
        )
        .to_owned(),
    };
    ide_core::main_thread::main_soon(move || ide_ui_common::notify::post("server-web-access", &message));
}

/// What `ide-server cloud-token` reads.
fn handed(environment: Environment, token: &str) -> String {
    serde_json::json!({ "environment": environment.name(), "token": token }).to_string()
}

/// The CloudKit environment this app runs in: production for a release, else what its signature grants.
fn environment() -> Environment {
    if !cfg!(debug_assertions) {
        return Environment::Production;
    }
    let bundle = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.parent()?.to_path_buf()));
    let Some(bundle) = bundle else {
        return Environment::Development;
    };
    let mut command = std::process::Command::new("/usr/bin/codesign");
    command
        .args(["-d", "--entitlements", "-", "--xml"])
        .arg(&bundle)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    output(command, "codesign entitlements")
        .ok()
        .and_then(|xml| of_entitlements(&xml))
        .unwrap_or(Environment::Development)
}

/// The environment the entitlements `xml` grant CloudKit.
fn of_entitlements(xml: &str) -> Option<Environment> {
    let after = xml
        .split("com.apple.developer.icloud-container-environment</key>")
        .nth(1)?;
    let value = after.split("<string>").nth(1)?.split('<').next()?;
    Environment::of(value)
}

/// Runs `script` on the server through `connection`, writing `input` to it, and gives what it printed.
pub(super) fn run(connection: &Connection, script: &str, input: Option<&str>) -> Result<String, Explained> {
    let mut command = connection.command(script);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let supervisor = ide_process::Supervisor::global();
    let mut spawned = (supervisor.spawn(command, ide_process::Kind::Tool, "ide-server cloud"))
        .map_err(|error| Explained(error.to_string()))?;
    if let Some(mut stdin) = spawned.stdin.take() {
        stdin
            .write_all(input.unwrap_or_default().as_bytes())
            .map_err(|error| Explained(error.to_string()))?;
    }
    let mut printed = String::new();
    if let Some(mut stdout) = spawned.stdout.take() {
        let _ = stdout.read_to_string(&mut printed);
    }
    match supervisor.wait(spawned.id, ON_SERVER) {
        Some(ide_process::Ending::Code(0)) => Ok(printed),
        Some(ending) => Err(Explained(format!("ended with {ending:?}"))),
        None => {
            supervisor.stop(spawned.id, Duration::from_secs(1));
            Err(Explained("took too long".to_owned()))
        }
    }
}

fn output(command: std::process::Command, label: &str) -> Result<String, Explained> {
    let supervisor = ide_process::Supervisor::global();
    let mut spawned = supervisor
        .spawn(command, ide_process::Kind::Tool, label)
        .map_err(|error| Explained(error.to_string()))?;
    let mut printed = String::new();
    if let Some(mut stdout) = spawned.stdout.take() {
        let _ = stdout.read_to_string(&mut printed);
    }
    let _ = supervisor.wait(spawned.id, ON_SERVER);
    Ok(printed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_a_server_keeps_a_workspace_by_is_its_first_line() {
        assert_eq!(first_id("abc.0-w12\n").as_deref(), Some("abc.0-w12"));
        assert_eq!(first_id(""), None, "a server too old to print it");
        assert_eq!(first_id("not an id\n"), None);
    }

    #[test]
    fn only_a_server_without_a_token_it_can_use_is_paired() {
        assert!(wants_pairing("unpaired\n"));
        assert!(wants_pairing(
            "stale request needs authorization (AUTHENTICATION_REQUIRED)"
        ));
        assert!(!wants_pairing("paired production"));
        assert!(!wants_pairing(""), "no server there");
        assert!(is_paired("paired production\n"));
        assert!(!is_paired("unpaired") && !is_paired("stale web-access-off") && !is_paired(""));
        assert!(web_access_off("stale web-access-off"));
        assert!(!web_access_off(
            "stale request needs authorization (AUTHENTICATION_REQUIRED)"
        ));
        assert!(!web_access_off("paired development"));
    }

    #[test]
    fn the_server_gets_the_environment_with_the_token() {
        let handed: serde_json::Value = serde_json::from_str(&handed(Environment::Development, "a+b")).unwrap();
        assert_eq!(handed["environment"], "development");
        assert_eq!(handed["token"], "a+b");
    }

    #[test]
    fn the_signature_says_which_environment_cloudkit_uses() {
        let xml = "<dict><key>com.apple.developer.icloud-container-environment</key>\n\t<string>Production</string>";
        assert_eq!(of_entitlements(xml), Some(Environment::Production));
        assert_eq!(of_entitlements("<dict></dict>"), None);
    }

    /// A connection whose ssh reads no configuration and has no master to go through, so it fails at once.
    fn unreachable(dir: &std::path::Path) -> Arc<Connection> {
        let target = ide_remote::Target {
            host: "box".into(),
            port: None,
            user: None,
            folder: String::new(),
        };
        let options = vec!["-F".to_owned(), "/dev/null".to_owned()];
        Connection::with_options(target, dir.join("c"), Vec::new(), options, None)
    }

    #[test]
    fn a_server_ssh_cannot_reach_gives_no_status_and_takes_no_token() {
        let dir = ide_core::testing::Scratch::new("pairing-unreachable");
        let connection = unreachable(dir.path());
        assert!(run(&connection, "ide-server cloud-status", None).is_err());
        assert!(run(&connection, "ide-server cloud-token", Some("{}")).is_err());
    }

    #[test]
    fn a_mac_without_the_iphone_entitlement_leaves_the_server_alone() {
        assert!(
            !super::super::entitled(),
            "a test binary carries no provisioning profile"
        );
        let dir = ide_core::testing::Scratch::new("pairing-unentitled");
        let held = Held {
            base: dir.path().join("copy"),
            by: "Mac".to_owned(),
            workspace: ide_wire::HeldWorkspace {
                folder: "work".into(),
                name: "work".to_owned(),
                trusted: true,
            },
        };
        connected(unreachable(dir.path()), held);
    }

    #[test]
    fn a_command_gives_what_it_printed() {
        let mut command = std::process::Command::new("/bin/echo");
        command.arg("signed").stdin(Stdio::null()).stdout(Stdio::piped());
        assert_eq!(output(command, "echo").unwrap(), "signed\n");
    }

    #[test]
    fn an_unsigned_debug_build_uses_the_development_environment() {
        let expected = if cfg!(debug_assertions) {
            Environment::Development
        } else {
            Environment::Production
        };
        assert_eq!(environment(), expected);
    }
}
