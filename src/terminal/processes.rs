//! The programs the terminal's suggestions ask, such as `docker ps`, in the app's supervisor (E10, E23): from the login
//! shell's `PATH` with its environment and within their deadline. The shells themselves go to the supervisor as the
//! `ide_core::Spawner` it is.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use ide_process::complete::{Limits, Run};
use ide_process::{Kind, Supervisor};
use ide_ui_terminal::PortHolder;

/// The most a program may print for the suggestions; a longer list is no list of them.
const OUTPUT: usize = 1024 * 1024;

/// The programs of the suggestions, run as the app runs its helpers.
pub(crate) struct Programs;

impl ide_suggest::Programs for Programs {
    fn path(&self) -> Option<OsString> {
        path_in(crate::environment::get()?)
    }

    fn output(&self, program: &Path, args: &[&str], folder: &Path, deadline: Instant) -> Option<String> {
        output_in(crate::environment::get()?, program, args, folder, deadline)
    }
}

/// How long `lsof` may take to name the program that holds a port.
const LSOF_TIME: Duration = Duration::from_secs(3);

/// Finds the program that listens on TCP `port` of this Mac with `lsof` on the work lane and hands it to `answer` on
/// the main thread, for the terminal's suggestion after a command found the port taken (E348).
pub(crate) fn port_holder(port: u16, answer: Box<dyn FnOnce(Option<PortHolder>)>) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return answer(None);
    };
    let answer = dispatch2::MainThreadBound::new(answer, mtm);
    let look = move || holder_in(crate::environment::get()?, port);
    let queued = ide_core::lane::WORK.ask(look, move |holder: Option<Option<PortHolder>>| {
        crate::util::main_soon(move || {
            if let Some(mtm) = objc2::MainThreadMarker::new() {
                (answer.into_inner(mtm))(holder.flatten());
            }
        });
    });
    if queued.is_err() {
        crate::diag::report(
            "looking for the program that holds a port",
            "the work lane took no more work",
        );
    }
}

fn holder_in(env: &[(String, String)], port: u16) -> Option<PortHolder> {
    let filter = format!("-iTCP:{port}");
    let args = ["-nP", filter.as_str(), "-sTCP:LISTEN", "-Fpc"];
    let deadline = Instant::now() + LSOF_TIME;
    holder_of(&output_in(
        env,
        Path::new("/usr/sbin/lsof"),
        &args,
        Path::new("/"),
        deadline,
    )?)
}

/// The first process in what `lsof -Fpc` printed: its id after `p`, its name after `c`.
fn holder_of(printed: &str) -> Option<PortHolder> {
    let mut pid = None;
    for line in printed.lines() {
        if let Some(number) = line.strip_prefix('p') {
            pid = number.parse().ok();
        } else if let (Some(name), Some(pid)) = (line.strip_prefix('c'), pid) {
            return Some(PortHolder {
                pid,
                name: name.to_string(),
            });
        }
    }
    None
}

fn path_in(env: &[(String, String)]) -> Option<OsString> {
    ide_process::tool::var(env, "PATH").map(OsString::from)
}

/// What `program args` prints in `folder` with the environment `env`, if it succeeds by `deadline`.
fn output_in(
    env: &[(String, String)],
    program: &Path,
    args: &[&str],
    folder: &Path,
    deadline: Instant,
) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(folder)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)));
    let run = Run {
        supervisor: Supervisor::global(),
        limits: Limits {
            stdout: OUTPUT,
            ..Limits::new(deadline.saturating_duration_since(Instant::now()))
        },
        cancel: None,
    };
    let label = program
        .file_name()
        .map_or_else(|| program.display().to_string(), |n| n.to_string_lossy().into_owned());
    let finished = run.command(command, Kind::Tool, label, None).ok()?;
    finished
        .succeeded()
        .then(|| String::from_utf8_lossy(&finished.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_holder_of_a_port_is_the_first_process_lsof_names() {
        let printed = "p812\ncnode\nf23\np900\ncother\n";
        assert_eq!(
            holder_of(printed),
            Some(PortHolder {
                pid: 812,
                name: "node".into()
            })
        );
        assert_eq!(holder_of(""), None);
    }

    fn env() -> Vec<(String, String)> {
        vec![
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("TAPA_WORD".into(), "suggested".into()),
        ]
    }

    #[test]
    fn the_programs_are_looked_up_on_the_path_of_the_login_shell() {
        assert_eq!(path_in(&env()), Some(OsString::from("/usr/bin:/bin")));
        assert_eq!(path_in(&[]), None);
    }

    #[test]
    fn a_program_answers_with_what_it_prints_in_the_folder_with_the_environment_given() {
        let folder = std::env::temp_dir().canonicalize().unwrap();
        let later = || Instant::now() + Duration::from_secs(10);
        let printed = output_in(
            &env(),
            Path::new("/bin/sh"),
            &["-c", "echo $TAPA_WORD; pwd -P"],
            &folder,
            later(),
        );
        assert_eq!(printed, Some(format!("suggested\n{}\n", folder.display())));
        assert_eq!(
            output_in(&env(), Path::new("/usr/bin/false"), &[], &folder, later()),
            None
        );
    }

    #[test]
    fn a_program_past_its_deadline_answers_nothing() {
        let folder = std::env::temp_dir();
        let soon = Instant::now() + Duration::from_millis(100);
        assert_eq!(output_in(&env(), Path::new("/bin/sleep"), &["5"], &folder, soon), None);
    }

    #[test]
    fn a_list_longer_than_the_limit_answers_nothing_rather_than_a_part() {
        let folder = std::env::temp_dir();
        let later = Instant::now() + Duration::from_secs(20);
        assert_eq!(
            output_in(&env(), Path::new("/usr/bin/yes"), &["name"], &folder, later),
            None
        );
    }
}
