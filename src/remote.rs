//! Remote workspaces (Tapa's E25, E217): a folder window whose folder on this Mac is a read-only copy of one on another
//! machine (E207), where its terminals and agents run through `ide_ui_remote`, and what that crate asks of the app.
//! What needs more than reading the copy is greyed with [`unavailable`] (E215, E101), and nothing a remote workspace
//! starts runs on this Mac (E209).

use std::path::Path;

use ide_terminal::Program;
use ide_ui_remote::Remote;
use objc2::Message;
use objc2_app_kit::NSBeep;

use crate::window::WindowController;

mod tools;

pub(crate) use tools::{open_page, prettier_there, runs_there_changed};

/// Opens `path` with `open` in `controller`'s window: in a remote workspace the file of its copy that a path from
/// there or of the copy names, after fetching one the copy left out (E214, E210), and elsewhere `path` itself. A path
/// outside the folder there opens nothing, as no file of this Mac stands for it (E209).
pub(crate) fn open_via_copy(
    controller: &WindowController,
    path: &Path,
    open: impl FnOnce(&WindowController, &Path) + 'static,
) {
    let Some(remote) = crate::window::remote_of(controller) else {
        open(controller, path);
        return;
    };
    let window = controller.retain();
    let opened = remote.open_in_copy(path, move |here| {
        if !window.is_closed() {
            open(&window, &here);
        }
    });
    if !opened {
        NSBeep();
    }
}

/// The program of a terminal of `remote`'s workspace: the login shell there in `folder` with the shell integration,
/// started through the connection once it is open.
pub(crate) fn terminal_program(remote: &Remote, name: u64, folder: &str) -> Program {
    let shell = ide_terminal::integration::remote_shell(folder);
    let (program, args) =
        remote.terminal_program(&ide_remote::through_server(&shell, &format!("dango-{name:x}"), folder));
    Program::Command { program, args }
}

/// The program that joins the terminal `id` of the server on `remote`'s host, as one of its tabs runs it; it ends with
/// a word why where that terminal does not run (docs/phase-30.md, E440).
pub(crate) fn attach_program(remote: &Remote, id: u64) -> Program {
    let script = ide_remote::with_server(&format!(r#"exec "$_ide_server" run --id {id}"#));
    let (program, args) = remote.terminal_program(&script);
    Program::Command { program, args }
}

/// Ends the terminal named `name` in the server of `remote`'s host, as closing its tab does; nothing without one.
pub(crate) fn close_terminal(remote: &Remote, name: u64) {
    let script = ide_remote::with_server(&format!(r#""$_ide_server" close --name dango-{name:x}"#));
    let mut command = remote.connection().command(&script);
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Err(error) = ide_process::Supervisor::global().spawn(command, ide_process::Kind::Tool, "ide-server close") {
        ide_core::diag::report("closing a remote terminal", &error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_waits_for_the_connection_and_starts_the_shell_in_the_folder_there() {
        let dir = ide_core::testing::scratch("remote-terminal");
        let workspace = ide_remote_testing::Workspace::new(&dir, "/srv/app");
        let Program::Command { program, args } = terminal_program(&workspace.remote, 0x1f, "/srv/app") else {
            panic!("a remote terminal is a command");
        };
        assert_eq!(program, Path::new("/bin/sh"));
        assert_eq!(args[0], "-c");
        let script = &args[1];
        assert!(script.contains("dev@server.invalid"), "{script}");
        assert!(script.contains("check"), "{script}");
        // The folder goes as base64 of `/srv/app`.
        assert!(script.contains("L3Nydi9hcHA="), "{script}");
        assert!(
            script.contains("\"$_ide_server\" run --name"),
            "the host's server keeps the shell: {script}"
        );
        assert!(script.contains("dango-1f"), "{script}");
        let Program::Command { args, .. } = terminal_program(&workspace.remote, 0x20, "/srv/app/.worktrees/o1") else {
            panic!("a remote terminal is a command");
        };
        assert!(
            args[1].contains("L3Nydi9hcHAvLndvcmt0cmVlcy9vMQ=="),
            "an order's worktree there: {}",
            args[1]
        );
    }

    #[test]
    fn closing_a_terminal_asks_the_server_there_without_opening_a_connection() {
        let dir = ide_core::testing::scratch("remote-close");
        let workspace = ide_remote_testing::Workspace::new(&dir, "/srv/app");
        close_terminal(&workspace.remote, 0x1f);
        assert_eq!(
            workspace.remote.state(),
            ide_remote::State::Closed,
            "it opens no connection of its own"
        );
    }
}
