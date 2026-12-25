//! Terminals whose shell runs in the app's server (docs/phase-22.md, E290): the view runs this program in its own PTY
//! as `--server-attach`, which joins it to the server's terminal, so the shell lives on when the app quits.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_servers::terminals::{Front, program_name};
use ide_terminal::{Options, Program, Relayed};
use ide_wire::Call;

use crate::window::AppContext;

/// The argument that makes this program join a server's terminal: its id and the folder of the server's socket follow.
pub(crate) const ATTACH_MODE: &str = "--server-attach";

/// How long the server may take to close a terminal.
const CLOSE: Duration = Duration::from_secs(3);

/// The way of view `view` into the server's terminal that was asked for off the main thread before its shell starts
/// (docs/phase-30.md, E437); `None` where its shell runs in the app.
pub(crate) fn relay_view(cx: &AppContext, view: u64, options: &Options) -> Option<ide_ui_terminal::Relay> {
    let terminal = cx.server_tabs().starts.take_prepared(view)?;
    joined(cx, options, terminal)
}

/// The view's way into the server's terminal `terminal`.
fn joined(cx: &AppContext, options: &Options, terminal: u64) -> Option<ide_ui_terminal::Relay> {
    let client = cx.server().client()?;
    cx.server().fronts().started(terminal, 0);
    let program = attach_program(terminal, &ide_server::endpoint().dir())?;
    Some(ide_ui_terminal::Relay {
        terminal,
        program,
        front: Relayed(Arc::new(Front {
            id: terminal,
            fronts: cx.server().fronts(),
            label: Some(program_name(&options.program)),
            close: Some(Box::new(move || {
                let client = Arc::clone(&client);
                crate::server_link::off_main(move || {
                    let _ = client.call(Call::CloseTerminal { id: terminal }, CLOSE);
                });
            })),
        })),
    })
}

/// Ends the server's terminal `id`, as closing its tab does.
pub(crate) fn close(cx: &AppContext, id: u64) {
    if let Some(client) = cx.server().client() {
        crate::server_link::off_main(move || {
            let _ = client.call(Call::CloseTerminal { id }, CLOSE);
        });
    }
}

fn attach_program(terminal: u64, folder: &Path) -> Option<Program> {
    Some(Program::Command {
        program: std::env::current_exe().ok()?,
        args: vec![
            ATTACH_MODE.to_string(),
            terminal.to_string(),
            folder.to_string_lossy().into_owned(),
        ],
    })
}

/// The `--server-attach` mode: joins standard input and output to the terminal `args` name; the exit code.
pub(crate) fn attach(args: &[String]) -> i32 {
    let (Some(id), Some(folder)) = (args.first().and_then(|id| id.parse().ok()), args.get(1)) else {
        eprintln!("usage: {ATTACH_MODE} <terminal> <socket folder>");
        return 2;
    };
    let folder = Path::new(folder);
    ide_server::attach::run(&ide_wire::Endpoint::new(folder, folder), id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_runs_this_program_to_join_the_servers_terminal() {
        let Some(Program::Command { program, args }) = attach_program(9, Path::new("/tmp/server")) else {
            panic!("this program has a path");
        };
        assert_eq!(Some(program), std::env::current_exe().ok());
        assert_eq!(args, vec![ATTACH_MODE.to_string(), "9".into(), "/tmp/server".into()]);
    }

    #[test]
    fn joining_without_a_terminal_and_a_folder_is_a_usage_error() {
        assert_eq!(attach(&[]), 2);
        assert_eq!(attach(&["seven".into(), "/tmp".into()]), 2);
        assert_eq!(attach(&["7".into()]), 2);
    }
}
