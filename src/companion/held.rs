//! A remote workspace on its host's Linux server, for the iPhone that reaches that server directly (E304): after each
//! connect the Mac has the server keep the workspace and notes the id the server shows it by, so the iPhone lists it
//! once, and hands the iPhone the server.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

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

/// The connection of a remote workspace was made: has its server there keep the workspace and hands the iPhone the
/// server; a host without one is left alone.
pub(crate) fn connected(connection: Arc<Connection>, held: Held) {
    if !super::entitled() || !Settings::load_user().get(&super::ENABLED) {
        return;
    }
    ide_core::thread::detach_or_run("having a server keep a remote workspace", move || {
        let version = ide_remote::with_server(r#""$_ide_server" version"#);
        if run(&connection, &version, None).is_err() {
            return;
        }
        served(&held.base, hold(&connection, &held.by, &held.workspace));
        super::grant::remote(connection);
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

/// Runs `script` on the server through `connection`, writing `input` to it, and gives what it printed.
pub(super) fn run(connection: &Connection, script: &str, input: Option<&str>) -> Result<String, Explained> {
    let mut command = connection.command(script);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let supervisor = ide_process::Supervisor::global();
    let mut spawned = (supervisor.spawn(command, ide_process::Kind::Tool, "ide-server"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_a_server_keeps_a_workspace_by_is_its_first_line() {
        assert_eq!(first_id("abc.0-w12\n").as_deref(), Some("abc.0-w12"));
        assert_eq!(first_id(""), None, "a server too old to print it");
        assert_eq!(first_id("not an id\n"), None);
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
    fn a_server_ssh_cannot_reach_gives_nothing() {
        let dir = ide_core::testing::Scratch::new("held-unreachable");
        let connection = unreachable(dir.path());
        assert!(run(&connection, "ide-server version", None).is_err());
        assert!(run(&connection, "ide-server hold", Some("{}")).is_err());
    }

    #[test]
    fn a_mac_without_the_iphone_entitlement_leaves_the_server_alone() {
        assert!(
            !super::super::entitled(),
            "a test binary carries no provisioning profile"
        );
        let dir = ide_core::testing::Scratch::new("held-unentitled");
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
}
