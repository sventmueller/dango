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

/// The remote workspaces this Mac has open on one machine, as its server there keeps them for the iPhone.
pub(crate) struct Held {
    /// This Mac's name, which the server keeps the workspaces for.
    pub by: String,
    /// Each with its copy on this Mac, by which the app finds the workspace again.
    pub workspaces: Vec<(PathBuf, ide_wire::HeldWorkspace)>,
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
        served(&held, hold(&connection, &held));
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
        served(&held, hold(&connection, &held));
    });
}

/// Has the server through `connection` keep `held` for the iPhone, and the ids it shows them by, in their order; a
/// server too old for `hold` keeps nothing, and one too old to print the ids gives none.
fn hold(connection: &Connection, held: &Held) -> Vec<Option<String>> {
    let workspaces: Vec<&ide_wire::HeldWorkspace> = held.workspaces.iter().map(|(_, workspace)| workspace).collect();
    let input = serde_json::json!({ "by": held.by, "workspaces": workspaces }).to_string();
    let script = ide_remote::with_server(r#""$_ide_server" hold"#);
    match run(connection, &script, Some(&input)) {
        Ok(printed) => ids(&printed),
        Err(why) => {
            ide_core::diag::report("having a server keep a remote workspace", why.0);
            Vec::new()
        }
    }
}

/// The ids `hold` printed, one a line.
fn ids(printed: &str) -> Vec<Option<String>> {
    (printed.lines())
        .map(str::trim)
        .map(|id| (!id.is_empty() && !id.contains(char::is_whitespace)).then(|| id.to_owned()))
        .collect()
}

/// Notes on the main thread the ids the server shows the workspaces of `held` to the iPhone by.
fn served(held: &Held, ids: Vec<Option<String>>) {
    let bases: Vec<PathBuf> = held.workspaces.iter().map(|(base, _)| base.clone()).collect();
    ide_core::main_thread::main_soon(move || {
        let mut changed = false;
        for (at, base) in bases.iter().enumerate() {
            let id = ids.get(at).cloned().flatten();
            if let Some(remote) = ide_ui_remote::remote_of(base)
                && remote.served() != id
            {
                remote.set_served(id);
                changed = true;
            }
        }
        if changed {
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
    fn the_ids_a_server_keeps_the_workspaces_by_are_its_lines() {
        assert_eq!(
            ids("abc.0-w12\nabc.0-w34\n"),
            vec![Some("abc.0-w12".to_owned()), Some("abc.0-w34".to_owned())]
        );
        assert!(ids("").is_empty(), "a server too old to print them");
        assert_eq!(ids("not an id\n"), vec![None]);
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
            by: "Mac".to_owned(),
            workspaces: vec![(
                dir.path().join("copy"),
                ide_wire::HeldWorkspace {
                    folder: "work".into(),
                    name: "work".to_owned(),
                    trusted: true,
                },
            )],
        };
        connected(unreachable(dir.path()), held);
    }
}
