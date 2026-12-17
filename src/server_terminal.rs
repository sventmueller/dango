//! Terminals whose shell runs in the app's server (docs/phase-22.md, E290): the view runs this program in its own PTY
//! as `--server-attach`, which joins it to the server's terminal, so the shell lives on when the app quits.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_terminal::{Agent, Foreground, Options, Program, Relayed};
use ide_wire::{Call, Reply, TerminalFront, TerminalProgram, TerminalSpec};

use crate::context::AppContext;

/// The argument that makes this program join a server's terminal: its id and the folder of the server's socket follow.
pub(crate) const ATTACH_MODE: &str = "--server-attach";

/// How long starting a terminal in the server may take; it holds up the view, so it is short.
const OPEN: Duration = Duration::from_secs(3);

/// What runs in front of each of the server's terminals, as the server last said.
#[derive(Default)]
pub(crate) struct Fronts(Mutex<HashMap<u64, (TerminalFront, bool, u32)>>, AtomicBool);

impl Fronts {
    pub(crate) fn heard(&self, id: u64, front: TerminalFront, password: bool, pid: u32) {
        self.0.lock_ignoring_poison().insert(id, (front, password, pid));
    }

    /// Notes the process number of the terminal `id` the server just started or still runs, before it says more.
    pub(crate) fn started(&self, id: u64, pid: u32) {
        let mut fronts = self.0.lock_ignoring_poison();
        let entry = fronts.entry(id).or_insert((TerminalFront::Unknown, false, 0));
        if pid != 0 {
            entry.2 = pid;
        }
    }

    pub(crate) fn ended(&self, id: u64) {
        self.0.lock_ignoring_poison().remove(&id);
    }

    /// The app quits: the supervisor's shutdown stops the attach helpers, which must leave the server's terminals on.
    pub(crate) fn leave(&self) {
        self.1.store(true, Ordering::SeqCst);
    }
}

/// The front of one terminal, which its view's session asks.
struct Front {
    id: u64,
    fronts: Arc<Fronts>,
    /// The name of the program the server runs.
    label: Option<String>,
    /// Ends the terminal in the server.
    close: Option<Box<dyn Fn() + Send + Sync>>,
}

impl ide_terminal::Front for Front {
    fn foreground(&self) -> Foreground {
        let fronts = self.fronts.0.lock_ignoring_poison();
        match fronts.get(&self.id).map(|(front, ..)| front.clone()) {
            Some(TerminalFront::Agent(binary)) => {
                Agent::from_binary(&binary).map_or(Foreground::Other(binary), Foreground::Agent)
            }
            Some(TerminalFront::Remote(name)) => Foreground::Remote(name),
            Some(TerminalFront::Shell(name)) => Foreground::Shell(name),
            Some(TerminalFront::Other(name)) => Foreground::Other(name),
            Some(TerminalFront::Unknown) | None => Foreground::Unknown,
        }
    }

    fn reads_password(&self) -> bool {
        self.fronts
            .0
            .lock_ignoring_poison()
            .get(&self.id)
            .is_some_and(|(_, password, _)| *password)
    }

    fn label(&self) -> Option<String> {
        self.label.clone()
    }

    fn stop(&self) {
        if let Some(close) = self.close.as_ref().filter(|_| !self.fronts.1.load(Ordering::SeqCst)) {
            close();
        }
    }

    fn pid(&self) -> Option<u32> {
        let fronts = self.fronts.0.lock_ignoring_poison();
        fronts.get(&self.id).map(|(.., pid)| *pid).filter(|pid| *pid != 0)
    }
}

/// [`relay`] for the program of view `view`: one whose server tab answered runs as its terminal (docs/phase-30.md,
/// E437).
pub(crate) fn relay_view(
    cx: &AppContext,
    view: u64,
    options: &Options,
    env: &[(String, String)],
    known: Option<u64>,
) -> Option<ide_ui_terminal::Relay> {
    match crate::server_tabs::prepared(cx, view) {
        Some(terminal) => joined(cx, options, terminal, 0),
        None => relay(cx, options, env, known),
    }
}

/// Starts `options` in the server, or joins its terminal `known` while that still runs; `None` without a server.
pub(crate) fn relay(
    cx: &AppContext,
    options: &Options,
    env: &[(String, String)],
    known: Option<u64>,
) -> Option<ide_ui_terminal::Relay> {
    let client = cx.server().client()?;
    let running = known.and_then(|id| match client.call(Call::Terminals, OPEN) {
        Ok(Reply::Terminals(list)) => list
            .into_iter()
            .find(|terminal| terminal.id == id && terminal.running)
            .map(|terminal| (id, terminal.pid)),
        _ => None,
    });
    let (terminal, pid) = match running {
        Some(running) => running,
        None => match client.call(Call::OpenTerminal(spec(options, env)), OPEN) {
            Ok(Reply::Terminal { id, pid }) => (id, pid),
            Ok(_) | Err(_) => return None,
        },
    };
    joined(cx, options, terminal, pid)
}

/// The view's way into the server's terminal `terminal`, whose shell is `pid` where known.
fn joined(cx: &AppContext, options: &Options, terminal: u64, pid: u32) -> Option<ide_ui_terminal::Relay> {
    let client = cx.server().client()?;
    cx.server().fronts().started(terminal, pid);
    let program = attach_program(terminal, ide_server::endpoint().dir())?;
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
                    let _ = client.call(Call::CloseTerminal { id: terminal }, OPEN);
                });
            })),
        })),
    })
}

/// Ends the server's terminal `id`, as closing its tab does.
pub(crate) fn close(cx: &AppContext, id: u64) {
    if let Some(client) = cx.server().client() {
        crate::server_link::off_main(move || {
            let _ = client.call(Call::CloseTerminal { id }, OPEN);
        });
    }
}

/// The name the activity shows for `program`, as a terminal that runs it here is named.
fn program_name(program: &Program) -> String {
    let path = match program {
        Program::LoginShell(path) | Program::Command { program: path, .. } => path,
        Program::Ssh(_) => return "ssh".into(),
    };
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

/// What the server starts for `options` with `env`.
pub(crate) fn spec(options: &Options, env: &[(String, String)]) -> TerminalSpec {
    TerminalSpec {
        program: match &options.program {
            Program::LoginShell(shell) => TerminalProgram::LoginShell(shell.clone()),
            Program::Command { program, args } => TerminalProgram::Command {
                program: program.clone(),
                args: args.clone(),
            },
            Program::Ssh(args) => TerminalProgram::Ssh(args.clone()),
        },
        cwd: options.cwd.clone(),
        columns: options.size.columns,
        rows: options.size.lines,
        env: env.to_vec(),
        shell_integration: options.shell_integration.is_some(),
        ssh_integration: options.ssh_integration,
        scrollback: options.scrollback,
        name: None,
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
    use ide_terminal::Front as _;

    use super::*;

    fn front(fronts: &Arc<Fronts>, id: u64) -> Front {
        Front {
            id,
            fronts: Arc::clone(fronts),
            label: None,
            close: None,
        }
    }

    #[test]
    fn the_activity_names_the_program_the_server_runs_and_stop_ends_it_there() {
        assert_eq!(program_name(&Program::LoginShell("/bin/zsh".into())), "zsh");
        assert_eq!(
            program_name(&Program::Command {
                program: "/usr/bin/top".into(),
                args: Vec::new()
            }),
            "top"
        );
        assert_eq!(program_name(&Program::Ssh(vec!["host".into()])), "ssh");
        let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = Arc::clone(&closed);
        let named = Front {
            label: Some("zsh".into()),
            close: Some(Box::new(move || seen.store(true, std::sync::atomic::Ordering::SeqCst))),
            ..front(&Arc::new(Fronts::default()), 7)
        };
        assert_eq!(named.label().as_deref(), Some("zsh"));
        named.stop();
        assert!(closed.load(std::sync::atomic::Ordering::SeqCst));
        front(&Arc::new(Fronts::default()), 7).stop();
    }

    #[test]
    fn a_quitting_app_leaves_the_servers_terminal_running() {
        let closed = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&closed);
        let fronts = Arc::new(Fronts::default());
        let named = Front {
            close: Some(Box::new(move || seen.store(true, Ordering::SeqCst))),
            ..front(&fronts, 7)
        };
        fronts.leave();
        named.stop();
        assert!(!closed.load(Ordering::SeqCst));
    }

    #[test]
    fn a_terminals_front_is_what_the_server_said_last() {
        let fronts = Arc::new(Fronts::default());
        let seven = front(&fronts, 7);
        assert_eq!(seven.foreground(), Foreground::Unknown, "nothing heard yet");
        fronts.heard(7, TerminalFront::Agent("claude".into()), false, 0);
        assert_eq!(seven.foreground(), Foreground::Agent(Agent::Claude));
        fronts.heard(7, TerminalFront::Agent("vim".into()), false, 0);
        assert_eq!(
            seven.foreground(),
            Foreground::Other("vim".into()),
            "a binary no agent has is another program"
        );
        fronts.heard(7, TerminalFront::Remote("ssh".into()), false, 0);
        assert_eq!(seven.foreground(), Foreground::Remote("ssh".into()));
        fronts.heard(7, TerminalFront::Shell("zsh".into()), false, 0);
        assert_eq!(seven.foreground(), Foreground::Shell("zsh".into()));
        fronts.heard(7, TerminalFront::Other("top".into()), false, 0);
        assert_eq!(seven.foreground(), Foreground::Other("top".into()));
        fronts.heard(7, TerminalFront::Unknown, false, 0);
        assert_eq!(seven.foreground(), Foreground::Unknown);
        assert_eq!(
            front(&fronts, 8).foreground(),
            Foreground::Unknown,
            "another terminal's front is not this one's"
        );
    }

    #[test]
    fn the_shell_the_server_names_leads_the_terminal_and_an_unnamed_one_none() {
        let fronts = Arc::new(Fronts::default());
        let seven = front(&fronts, 7);
        assert_eq!(seven.pid(), None);
        fronts.heard(7, TerminalFront::Shell("zsh".into()), false, 0);
        assert_eq!(seven.pid(), None, "an older server says no process number");
        fronts.heard(7, TerminalFront::Shell("zsh".into()), false, 4242);
        assert_eq!(seven.pid(), Some(4242));
        fronts.ended(7);
        fronts.started(7, 4343);
        assert_eq!(
            seven.pid(),
            Some(4343),
            "known from the start, before the server says what runs in front"
        );
        assert_eq!(seven.foreground(), Foreground::Unknown);
        fronts.ended(7);
        assert_eq!(seven.pid(), None);
    }

    #[test]
    fn a_password_prompt_is_known_until_the_terminal_ended() {
        let fronts = Arc::new(Fronts::default());
        let seven = front(&fronts, 7);
        assert!(!seven.reads_password());
        fronts.heard(7, TerminalFront::Shell("sudo".into()), true, 0);
        assert!(seven.reads_password());
        fronts.ended(7);
        assert!(!seven.reads_password());
        assert_eq!(seven.foreground(), Foreground::Unknown);
    }

    #[test]
    fn the_server_starts_the_program_the_view_would_have_started() {
        let mut options = Options::new("/w");
        options.program = Program::Command {
            program: "/usr/bin/top".into(),
            args: vec!["-o".into(), "cpu".into()],
        };
        options.size.columns = 120;
        options.size.lines = 40;
        options.shell_integration = None;
        options.ssh_integration = false;
        let env = vec![("TERM".to_string(), "xterm-256color".to_string())];
        let spec = spec(&options, &env);
        assert_eq!(
            spec.program,
            TerminalProgram::Command {
                program: "/usr/bin/top".into(),
                args: vec!["-o".into(), "cpu".into()],
            }
        );
        assert_eq!((spec.columns, spec.rows), (120, 40));
        assert_eq!(spec.cwd, Path::new("/w"));
        assert_eq!(spec.env, env);
        assert!(!spec.shell_integration && !spec.ssh_integration);
        assert_eq!(spec.scrollback, options.scrollback);
        assert_eq!(spec.name, None);
    }

    #[test]
    fn a_login_shell_and_ssh_cross_as_themselves() {
        let mut options = Options::new("/w");
        options.program = Program::LoginShell("/bin/zsh".into());
        assert_eq!(
            spec(&options, &[]).program,
            TerminalProgram::LoginShell("/bin/zsh".into())
        );
        assert!(spec(&options, &[]).shell_integration);
        options.program = Program::Ssh(vec!["kiri".into()]);
        assert_eq!(spec(&options, &[]).program, TerminalProgram::Ssh(vec!["kiri".into()]));
    }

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
