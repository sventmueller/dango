//! A remote workspace on its host's server (E304, docs/phase-25.md E385): after each connect the Mac has that server
//! list the workspace, trusted there once the user let it run programs there (E209), notes the id the server shows it
//! to the iPhone by, so the iPhone lists it once, and hands the iPhone the server.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::settings::Settings;
use ide_ui_remote::Remote;
use ide_wire::{Call, NewWorkspace, Reply};

use crate::context::AppContext;

/// How long the host's server may take for a call.
const ASK: Duration = Duration::from_secs(20);

/// The connection of `remote` was made, or whether it may run programs there changed, as `switched` says: its host's
/// server lists it, trusted there as far as it may (E209). Only the user's switch takes trust back, so a connection
/// keeps the trust the iPhone gave there (docs/phase-25.md, R141).
pub(crate) fn connected(cx: &AppContext, remote: &Rc<Remote>, switched: bool) {
    let Some(bin) = ide_remote::registry::bin_for(&remote.base) else {
        return;
    };
    let store = Some(cx.secrets().store());
    let iphone = super::entitled() && Settings::load_user().get(&super::ENABLED);
    let trusted = remote.runs_there();
    let new = NewWorkspace {
        folder: PathBuf::from(folder_there(&remote.target().folder)),
        name: None,
        make_folder: false,
        trust: trusted,
    };
    let (base, connection) = (remote.base.clone(), remote.connection());
    let target = remote.target();
    let back = cx.back();
    ide_core::thread::detach_or_run("listing a remote workspace on its server", move || {
        let Some(client) = crate::server_agents::connect_host(&bin, store.as_ref()) else {
            return;
        };
        let entry = match client.call(Call::CreateWorkspace(new), ASK) {
            Ok(Reply::Workspace(entry)) => entry,
            other => {
                ide_core::diag::report("listing a remote workspace on its server", format!("{other:?}"));
                return;
            }
        };
        let (listed, workspace, then) = (base.clone(), entry.id.clone(), back.clone());
        ide_core::main_thread::main_soon(move || {
            then.with(|cx| crate::server_tabs::listed_there(cx, &listed, target, workspace));
        });
        if entry.trusted != trusted && (trusted || switched) {
            let trust = Call::TrustWorkspace {
                id: entry.id.clone(),
                trusted,
            };
            if let Err(error) = client.call(trust, ASK) {
                ide_core::diag::report("trusting a remote workspace on its server", error.to_string());
            }
        }
        if trusted {
            // Terminal tabs there that waited for it start now (E441).
            let (back, base) = (back.clone(), base.clone());
            ide_core::main_thread::main_soon(move || {
                let _ = back.with(|cx| crate::server_tabs::trust_changed(cx, &base));
            });
        }
        if !iphone {
            return;
        }
        let prefix = match client.call(Call::CompanionBridge, ASK) {
            Ok(Reply::Companion(json)) => ide_companion::from_json::<Option<String>>(&json).flatten(),
            _ => None,
        };
        let id = prefix.map(|prefix| ide_server::cloud::shown_id(&prefix, &entry.folder));
        drop(client);
        ide_core::main_thread::main_soon(move || served(&base, id));
        super::grant::remote(connection);
    });
}

/// The folder as the host's server takes it: one below the home folder there is relative.
fn folder_there(folder: &str) -> &str {
    match folder.strip_prefix("~/") {
        Some(rest) => rest,
        None if folder == "~" => "",
        None => folder,
    }
}

fn served(base: &Path, id: Option<String>) {
    if let Some(remote) = ide_ui_remote::remote_of(base)
        && remote.served() != id
    {
        remote.set_served(id);
        ide_ui_companion::changed();
    }
}

/// Runs `script` on the host through `connection`, writing `input` to it, and gives what it printed.
pub(super) fn run(
    connection: &ide_remote::Connection,
    script: &str,
    input: Option<&str>,
) -> Result<String, ide_core::explain::Explained> {
    use ide_core::explain::Explained;
    use std::io::{Read, Write};
    use std::process::Stdio;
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
    match supervisor.wait(spawned.id, ASK) {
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
    fn a_folder_below_home_there_goes_to_the_server_relative() {
        assert_eq!(folder_there("~/src/app"), "src/app");
        assert_eq!(folder_there("~"), "");
        assert_eq!(folder_there("/opt/app"), "/opt/app");
        assert_eq!(folder_there("src/app"), "src/app");
    }

    /// A connection whose ssh reads no configuration and has no master to go through, so it fails at once.
    #[test]
    fn a_host_ssh_cannot_reach_gives_nothing() {
        let dir = ide_core::testing::Scratch::new("served-unreachable");
        let target = ide_remote::Target {
            host: "box".into(),
            port: None,
            user: None,
            folder: String::new(),
        };
        let options = vec!["-F".to_owned(), "/dev/null".to_owned()];
        let connection = ide_remote::Connection::with_options(target, dir.path().join("c"), Vec::new(), options, None);
        assert!(run(&connection, "ide-server version", None).is_err());
    }
}
