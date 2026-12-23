//! Agents of a remote workspace (E25): a folder of stand-ins, one small script per agent program installed there,
//! comes first in the `PATH` the workspace's agents get. The agent crates find, check and start a stand-in as they
//! would the program; the stand-in starts the app's executable in a mode that runs the program there over ssh, its
//! pipes passed through unchanged.

use std::io;
use std::path::Path;

use crate::forward::FORWARD;
pub use crate::forward::Forward;
use crate::script::{agent_script, quote, through_any_shell};
use crate::session;

/// The first argument of the app's executable in the stand-in mode.
pub const MODE: &str = "--remote-stand-in";
/// The first argument of the app's executable in the mode that runs a terminal's shell there.
pub const TERMINAL_MODE: &str = "--remote-terminal";

/// Whether a variable of the agent's environment may travel to the other machine: the agents' own settings, never
/// what looks like a secret (R24), as the command line there is visible to every user in `ps`.
pub fn travels(name: &str) -> bool {
    const OWN: [&str; 4] = ["CLAUDE_CODE_", "CLAUDE_AGENT_", "CODEX_", "MCP_"];
    const SECRET: [&str; 5] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "AUTH"];
    let upper = name.to_ascii_uppercase();
    OWN.iter().any(|own| upper.starts_with(own)) && !SECRET.iter().any(|secret| upper.contains(secret))
}

/// Writes a stand-in for each of `programs` into `bin`, which starts `app` in the stand-in mode, and the forward they
/// read beside them, each whole at any moment for the terminals that start meanwhile; earlier stand-ins of other
/// programs go.
pub fn write(bin: &Path, app: &Path, forward: &Forward, programs: &[String]) -> io::Result<()> {
    forward.save(bin)?;
    for entry in std::fs::read_dir(bin)? {
        let entry = entry?;
        let name = entry.file_name();
        if name != FORWARD && !programs.iter().any(|program| name == program.as_str()) {
            std::fs::remove_file(entry.path())?;
        }
    }
    let spec = bin.join(FORWARD);
    for program in programs {
        if program.is_empty() || program.contains('/') || program.starts_with('.') {
            continue;
        }
        let path = bin.join(program);
        let script = format!(
            "#!/bin/sh\nexec {} {MODE} {} {} \"$@\"\n",
            quote(&app.to_string_lossy()),
            quote(&spec.to_string_lossy()),
            quote(program)
        );
        ide_core::atomic_write::write_script(&path, &script)?;
    }
    Ok(())
}

/// The stand-in mode: `args` after `MODE` are the forward's file, the program and its arguments. Runs the program
/// there over ssh, in the folder there this process works in, with the variables of this process that travel, and
/// returns its exit status.
pub fn run(args: &[String]) -> i32 {
    let [spec, program, rest @ ..] = args else {
        eprintln!("stand-in: a stand-in needs its forward and program");
        return 2;
    };
    let forward = match Forward::read(spec) {
        Ok(forward) => forward,
        Err(error) => {
            eprintln!("stand-in: {spec}: {error}");
            return 2;
        }
    };
    let env: Vec<(String, String)> = std::env::vars().filter(|(name, _)| travels(name)).collect();
    let folder = std::env::current_dir().map_or_else(|_| forward.target.folder.clone(), |cwd| forward.folder(&cwd));
    let script = agent_script(&folder, program, rest, &env);
    session::run(&forward, false, &through_any_shell(&script))
}

/// The terminal mode: `args` after `TERMINAL_MODE` are the forward's file and the command there. Runs it in this
/// process's terminal and returns its exit status.
pub fn run_terminal(args: &[String]) -> i32 {
    let [spec, command] = args else {
        eprintln!("terminal: a remote terminal needs its forward and command");
        return 2;
    };
    match Forward::read(spec) {
        Ok(forward) => session::run(&forward, true, command),
        Err(error) => {
            eprintln!("terminal: {spec}: {error}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    use super::*;
    use crate::Target;

    #[test]
    fn only_the_agents_own_settings_travel() {
        assert!(travels("CLAUDE_CODE_ENTRYPOINT"));
        assert!(travels("CODEX_HOME"));
        assert!(!travels("CLAUDE_CODE_OAUTH_TOKEN"));
        assert!(!travels("ANTHROPIC_API_KEY"));
        assert!(!travels("PATH"));
        assert!(!travels("MCP_SECRET_X"));
    }

    #[test]
    fn a_stand_in_starts_the_app_in_its_mode_with_the_programs_arguments() {
        let dir = ide_core::testing::scratch("remote-stand-in");
        let app = dir.join("fake app");
        std::fs::write(&app, "#!/bin/sh\nprintf '%s|' \"$@\"\n").unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        let bin = dir.join("bin");
        let forward = Forward {
            target: Target {
                host: "box".into(),
                ..Target::default()
            },
            control: dir.join("c"),
            options: Vec::new(),
            base: None,
        };
        write(&bin, &app, &forward, &["claude".into(), "../evil".into()]).unwrap();
        assert!(!bin.join("../evil").exists());
        let output = Command::new(bin.join("claude"))
            .args(["--print", "a b"])
            .output()
            .unwrap();
        let shown = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            shown,
            format!("{MODE}|{}|claude|--print|a b|", bin.join(".forward.json").display())
        );
        let read: Forward = serde_json::from_slice(&std::fs::read(bin.join(".forward.json")).unwrap()).unwrap();
        assert_eq!(read, forward);
        write(&bin, &app, &forward, &["codex".into()]).unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&bin)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, [FORWARD, "codex"]);
        let mode = std::fs::metadata(bin.join("codex")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
}
