//! Running `docker` for the Containers panel: every call through the supervisor with the login shell's environment
//! (E10, E23), the reads on a worker thread, `docker events` as a long-running process whose lines arrive one by one.
//! A remote workspace's `docker` runs on its server (E216), through `there`.

mod there;

pub(crate) use there::Place;

use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::time::Duration;

use ide_core::explain::{Explain, Explained};
use ide_process::complete::{self, Failure, Limits};
use ide_process::tail::Tail;
use ide_process::{Ending, Kind, Supervisor};
use splat_i18n::t;

use crate::flow::{Read as Everything, context_of};
use crate::model::{Lists, Reach};

/// How long a read may take.
const READ_LIMIT: Duration = Duration::from_secs(120);
/// How long an action may take, as building an image or pulling a large one takes its time.
const ACTION_LIMIT: Duration = Duration::from_secs(12 * 60 * 60);

/// What a call does, which says how long it may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    Read,
    Action,
}

/// The most a call may answer with; lists of containers, images and volumes stay far below it.
const OUTPUT: usize = 64 * 1024 * 1024;

/// The most of what docker printed that a message about its failure keeps.
const SAID: usize = 64 * 1024;

/// Reads everything the panel shows of `context`, or of the current one where none is `chosen`, on the calling thread; the
/// Compose files are those below `root`.
pub(crate) fn read_all(place: &Place, chosen: Option<&str>, root: &std::path::Path) -> Everything {
    let ask = |command: ide_docker::Command| {
        place
            .run(&command, Purpose::Read)
            .map_err(|error| Explained::of(&error))
    };
    let installed = place.has_docker();
    let mut contexts = Vec::new();
    let unread_contexts = installed
        .then(|| crate::model::take(ask(ide_docker::list_contexts()), ide_docker::contexts, &mut contexts))
        .flatten();
    let context = context_of(chosen, &contexts);
    let reach = match installed.then(|| ask(ide_docker::server_version(&context))) {
        None => Reach::Missing,
        Some(Err(reason)) => Reach::NotRunning(reason.0),
        Some(Ok(version)) if ide_docker::supported(&version) => Reach::Ready,
        Some(Ok(version)) => Reach::TooOld(version.trim().to_string()),
    };
    let lists = (reach == Reach::Ready).then(|| Lists {
        containers: ask(ide_docker::list_containers(&context)),
        images: ask(ide_docker::list_images(&context)),
        volumes: ask(ide_docker::list_volumes(&context)),
    });
    Everything {
        contexts,
        unread_contexts,
        context,
        reach,
        lists,
        files: ide_docker::compose_files(root),
    }
}

/// The `docker` program on the login shell's PATH.
pub(crate) fn program(env: &[(String, String)]) -> Option<std::path::PathBuf> {
    ide_process::tool::which("docker", ide_process::tool::var(env, "PATH"))
}

fn command(program: &std::path::Path, args: &ide_docker::Command, env: &[(String, String)]) -> Command {
    let mut process = Command::new(program);
    process
        .args(&args.args)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = &args.cwd {
        process.current_dir(cwd);
    }
    process
}

/// Why a docker command gave no answer.
#[derive(Debug)]
pub(crate) enum DockerError {
    /// No `docker` on the user's PATH.
    Missing,
    Start(std::io::Error),
    /// No thread could watch it.
    NoThread(Explained),
    /// It ran past its time limit and was stopped.
    TimedOut,
    /// Its answer was larger than the most a call may answer with.
    TooLarge,
    /// Its answer could not be read to its end.
    Incomplete,
    /// It ended with an error, which it printed in its own words.
    Failed(String),
}

impl Explain for DockerError {
    fn explain(&self) -> String {
        match self {
            DockerError::Missing => t("Docker ist nicht installiert.").to_string(),
            DockerError::Start(error) => error.explain(),
            DockerError::NoThread(why) => why.explain(),
            DockerError::TimedOut => t("Docker hat nicht rechtzeitig geantwortet.").to_string(),
            DockerError::TooLarge => t("Docker hat mehr ausgegeben, als sich anzeigen lässt.").to_string(),
            DockerError::Incomplete => t("Die Antwort von Docker ließ sich nicht vollständig lesen.").to_string(),
            DockerError::Failed(said) => said.clone(),
        }
    }
}

/// Runs `args` to its end on the calling thread: its output, or what went wrong.
pub(crate) fn run(
    args: &ide_docker::Command,
    env: &[(String, String)],
    purpose: Purpose,
) -> Result<String, DockerError> {
    run_with(Supervisor::global(), args, env, limits(purpose))
}

/// How far a call may go: its time by its `purpose`, [`OUTPUT`] of answer.
fn limits(purpose: Purpose) -> Limits {
    let deadline = match purpose {
        Purpose::Read => READ_LIMIT,
        Purpose::Action => ACTION_LIMIT,
    };
    Limits {
        stdout: OUTPUT,
        ..Limits::new(deadline)
    }
}

fn run_with(
    supervisor: &Supervisor,
    args: &ide_docker::Command,
    env: &[(String, String)],
    limits: Limits,
) -> Result<String, DockerError> {
    let program = program(env).ok_or(DockerError::Missing)?;
    let label = format!("docker {}", args.args.get(2).cloned().unwrap_or_default());
    let complete = complete::Run {
        supervisor,
        limits,
        cancel: None,
    };
    let finished = complete
        .command(command(&program, args, env), Kind::Tool, label, None)
        .map_err(DockerError::from)?;
    let out = String::from_utf8_lossy(&finished.stdout).into_owned();
    match finished.ending {
        Ending::Code(0) => Ok(out),
        _ => Err(DockerError::Failed(said(if finished.stderr.text.trim().is_empty() {
            &out
        } else {
            &finished.stderr.text
        }))),
    }
}

/// The end of what a failed call printed, as long as a message may be.
fn said(text: &str) -> String {
    let mut tail = Tail::new(SAID);
    tail.push(text.trim().as_bytes());
    tail.text().trim().to_string()
}

impl From<Failure> for DockerError {
    fn from(failure: Failure) -> DockerError {
        match failure {
            Failure::Start(error) => DockerError::Start(error),
            Failure::Timeout => DockerError::TimedOut,
            Failure::TooLarge { .. } => DockerError::TooLarge,
            Failure::Input(_) | Failure::Output(_) | Failure::Cancelled => DockerError::Incomplete,
        }
    }
}

/// Starts `docker events` and calls `line` with each line it prints and `ended` once it ends, both on its thread.
pub(crate) fn watch(
    args: &ide_docker::Command,
    env: &[(String, String)],
    line: impl Fn(&str) + Send + 'static,
    ended: impl FnOnce(String) + Send + 'static,
) -> Result<ide_process::ProcessId, DockerError> {
    let program = program(env).ok_or(DockerError::Missing)?;
    let mut spawned = Supervisor::global()
        .spawn(command(&program, args, env), Kind::Tool, "docker events")
        .map_err(DockerError::Start)?;
    let id = spawned.id;
    let stdout = spawned.stdout.take();
    let mut stderr = spawned.stderr.take();
    ide_ui_common::util::spawn("docker-events", move || {
        ide_core::priority::set_qos(ide_core::priority::Qos::Utility);
        if let Some(stdout) = stdout {
            for read in BufReader::new(stdout).lines() {
                match read {
                    Ok(text) => line(&text),
                    Err(_) => break,
                }
            }
        }
        let mut error = Tail::new(SAID);
        if let Some(stderr) = stderr.as_mut() {
            let mut buffer = [0u8; 8192];
            while let Ok(n) = stderr.read(&mut buffer)
                && n > 0
            {
                error.push(&buffer[..n]);
            }
        }
        ended(error.text().trim().to_string());
    })
    .map_err(DockerError::NoThread)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::mpsc::channel;

    use super::*;

    /// A `docker` in `dir` that answers `ps`, fails `rm` in its own words, and prints two events.
    fn stand_in(dir: &std::path::Path) -> Vec<(String, String)> {
        let script = dir.join("docker");
        std::fs::write(
            &script,
            "#!/bin/sh\ncase \"$3\" in\n  ps) echo \"web running in $PWD\" ;;\n  rm) echo 'no such container' >&2; exit 1 ;;\n  \
             quiet) echo 'said on stdout'; exit 2 ;;\n  events) echo start; echo stop; echo 'daemon gone' >&2 ;;\n  \
             big) /usr/bin/yes ;;\n  hold) /usr/bin/perl -e 'setpgrp(0, 0); sleep 4' & echo started ;;\n  \
             noisy) i=0; while [ $i -lt 8000 ]; do echo \"warning $i\" >&2; i=$((i+1)); done; echo 'the end' >&2; \
             exit 1 ;;\nesac\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        vec![("PATH".to_string(), dir.to_string_lossy().into_owned())]
    }

    fn call(verb: &str, cwd: Option<&std::path::Path>) -> ide_docker::Command {
        ide_docker::Command {
            args: vec!["--context".into(), "default".into(), verb.into()],
            cwd: cwd.map(std::path::Path::to_path_buf),
        }
    }

    #[test]
    fn a_call_answers_with_its_output_or_its_own_words_for_a_failure() {
        let scratch = ide_core::testing::scratch("docker-run");
        let env = stand_in(&scratch);
        assert_eq!(
            run(&call("ps", Some(&scratch)), &env, Purpose::Read).unwrap(),
            format!("web running in {}\n", scratch.display())
        );
        let failed = run(&call("rm", None), &env, Purpose::Read).unwrap_err();
        assert!(matches!(&failed, DockerError::Failed(said) if said == "no such container"));
        assert_eq!(failed.explain(), "no such container");
        let quiet = run(&call("quiet", None), &env, Purpose::Read).unwrap_err();
        assert_eq!(
            quiet.explain(),
            "said on stdout",
            "without words on stderr the output says why"
        );
    }

    #[test]
    fn an_answer_past_the_limit_or_a_pipe_held_open_gives_no_answer_in_bounded_time() {
        let scratch = ide_core::testing::scratch("docker-bounds");
        let env = stand_in(&scratch);
        let supervisor = Supervisor::new();
        let small = Limits {
            stdout: 64 * 1024,
            ..Limits::new(Duration::from_secs(20))
        };
        let too_large = run_with(&supervisor, &call("big", None), &env, small).unwrap_err();
        assert!(matches!(too_large, DockerError::TooLarge), "{too_large:?}");
        assert_eq!(
            too_large.explain(),
            t("Docker hat mehr ausgegeben, als sich anzeigen lässt.")
        );
        let deadline = Duration::from_millis(1200);
        let started = std::time::Instant::now();
        let held = run_with(&supervisor, &call("hold", None), &env, Limits::new(deadline)).unwrap_err();
        assert!(matches!(held, DockerError::TimedOut), "{held:?}");
        assert!(started.elapsed() < deadline + Duration::from_secs(2));
        assert_eq!(
            DockerError::from(Failure::Output(std::io::ErrorKind::BrokenPipe.into())).explain(),
            t("Die Antwort von Docker ließ sich nicht vollständig lesen.")
        );
    }

    #[test]
    fn an_action_may_build_for_hours_where_a_read_gives_up_soon() {
        assert_eq!(limits(Purpose::Read).deadline, Duration::from_secs(120));
        assert!(limits(Purpose::Action).deadline >= Duration::from_secs(3600));
    }

    #[test]
    fn a_long_failure_keeps_its_last_words_within_bounds() {
        let scratch = ide_core::testing::scratch("docker-noisy");
        let env = stand_in(&scratch);
        let failed = run(&call("noisy", None), &env, Purpose::Read).unwrap_err();
        let DockerError::Failed(said) = failed else {
            panic!("{failed:?}")
        };
        assert!(said.len() <= SAID, "{} bytes", said.len());
        assert!(
            said.starts_with("warning ") && said.ends_with("the end"),
            "kept from a whole line to the end"
        );
    }

    #[test]
    fn without_docker_on_the_path_nothing_runs() {
        let env = [("PATH".to_string(), "/nonexistent".to_string())];
        assert!(program(&env).is_none());
        let missing = run(&call("ps", None), &env, Purpose::Read).unwrap_err();
        assert!(matches!(missing, DockerError::Missing));
        assert_eq!(missing.explain(), t("Docker ist nicht installiert."));
        assert!(matches!(
            watch(&call("events", None), &env, |_| {}, |_| {}),
            Err(DockerError::Missing)
        ));
        assert_eq!(
            DockerError::TimedOut.explain(),
            t("Docker hat nicht rechtzeitig geantwortet.")
        );
    }

    #[test]
    fn events_arrive_line_by_line_and_the_end_says_why() {
        let scratch = ide_core::testing::scratch("docker-events");
        let env = stand_in(&scratch);
        let (lines, heard) = channel();
        let (end, ended) = channel();
        watch(
            &call("events", None),
            &env,
            move |line| drop(lines.send(line.to_string())),
            move |why| drop(end.send(why)),
        )
        .unwrap();
        let why = ended.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(why, "daemon gone");
        assert_eq!(heard.try_iter().collect::<Vec<_>>(), ["start", "stop"]);
    }
}
