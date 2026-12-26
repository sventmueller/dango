//! `docker` of a remote workspace, on its server (E216): each call starts there through the workspace's master
//! connection once the user let it run programs there, with the copy's paths of Compose files named as the ones there,
//! and nothing of this Mac's environment; its contexts are the server's.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use ide_process::complete;
use ide_process::{Ending, Kind, ProcessId, Supervisor};
use ide_ui_remote::{Mirror, Start};

use super::{DockerError, Purpose};

/// Where `docker` runs: on this Mac with the login shell's environment, or on a remote workspace's server.
pub(crate) enum Place {
    Here(Vec<(String, String)>),
    There {
        mirror: Mirror,
        /// The copy's folder, where a call without a folder of its own runs.
        root: PathBuf,
        /// A `PATH` there in place of the server's, where the self-test gives a stand-in `docker`.
        path: Option<String>,
    },
}

/// The exit code of a shell that did not find the program.
const NOT_FOUND: i32 = 127;

impl Place {
    pub(crate) fn has_docker(&self) -> bool {
        match self {
            Place::Here(env) => super::program(env).is_some(),
            Place::There { .. } => true,
        }
    }

    /// Runs `args` to its end on the calling thread: its output, or what went wrong.
    pub(crate) fn run(&self, args: &ide_docker::Command, purpose: Purpose) -> Result<String, DockerError> {
        match self {
            Place::Here(env) => super::run(args, env, purpose),
            Place::There { mirror, root, path } => run_there(mirror, &start(mirror, root, path, args), args, purpose),
        }
    }

    /// Starts `docker events` and calls `line` with each line and `ended` once it ends, both on its thread.
    pub(crate) fn watch(
        &self,
        args: &ide_docker::Command,
        line: impl Fn(&str) + Send + 'static,
        ended: impl FnOnce(String) + Send + 'static,
    ) -> Result<ProcessId, DockerError> {
        match self {
            Place::Here(env) => super::watch(args, env, line, ended),
            Place::There { mirror, root, path } => watch_there(mirror, &start(mirror, root, path, args), line, ended),
        }
    }
}

/// The start of `args` there: in its folder, else the workspace's, with every path of the copy named as there.
fn start(mirror: &Mirror, root: &Path, path: &Option<String>, args: &ide_docker::Command) -> Start {
    let there = |path: &Path| {
        mirror
            .there(path)
            .map_or_else(|| path.display().to_string(), |p| p.display().to_string())
    };
    Start {
        dir: args.cwd.clone().unwrap_or_else(|| root.to_path_buf()),
        program: "docker".into(),
        args: args
            .args
            .iter()
            .map(|arg| {
                let path = Path::new(arg);
                if path.is_absolute() && path.starts_with(root) {
                    there(path)
                } else {
                    arg.clone()
                }
            })
            .collect(),
        env: path.iter().map(|path| ("PATH".to_string(), path.clone())).collect(),
        ..Start::default()
    }
}

fn label(args: &ide_docker::Command) -> String {
    format!("docker {}", args.args.get(2).cloned().unwrap_or_default())
}

fn run_there(
    mirror: &Mirror,
    start: &Start,
    args: &ide_docker::Command,
    purpose: Purpose,
) -> Result<String, DockerError> {
    let started = mirror
        .start_there(start, Kind::Tool, &label(args))
        .map_err(DockerError::Start)?;
    // The end of the session's input ends the program there, so it stays open until the call is done.
    let input = started.stdin;
    let complete = complete::Run {
        supervisor: Supervisor::global(),
        limits: super::limits(purpose),
        cancel: None,
    };
    let served = complete.serve(
        complete::Started {
            id: started.id,
            group: None,
            stdin: None,
            stdout: Some(started.stdout),
            stderr: Some(started.stderr),
        },
        None,
    );
    drop(input);
    let finished = served.map_err(DockerError::from)?;
    answer(
        finished.ending,
        String::from_utf8_lossy(&finished.stdout).into_owned(),
        &finished.stderr.text,
    )
}

/// What a call there that ended with `ending` gives: `out` is what the program printed, its errors among it, `err`
/// what went wrong before it started.
fn answer(ending: Ending, out: String, err: &str) -> Result<String, DockerError> {
    match ending {
        Ending::Code(0) => Ok(out),
        Ending::Code(NOT_FOUND) => Err(DockerError::Missing),
        _ => Err(DockerError::Failed(super::said(if out.trim().is_empty() {
            err
        } else {
            &out
        }))),
    }
}

fn watch_there(
    mirror: &Mirror,
    start: &Start,
    line: impl Fn(&str) + Send + 'static,
    ended: impl FnOnce(String) + Send + 'static,
) -> Result<ProcessId, DockerError> {
    let started = mirror
        .start_there(start, Kind::Tool, "docker events")
        .map_err(DockerError::Start)?;
    let (id, stdout, input) = (started.id, started.stdout, started.stdin);
    ide_ui_common::util::spawn("docker-events", move || {
        ide_core::priority::set_qos(ide_core::priority::Qos::Utility);
        let _input = input;
        let mut last = String::new();
        for read in BufReader::new(stdout).lines() {
            match read {
                Ok(text) if text.trim_start().starts_with('{') => line(&text),
                Ok(text) => last = text,
                Err(_) => break,
            }
        }
        ended(last.trim().to_string());
    })
    .map_err(DockerError::NoThread)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_there_answers_with_its_output_or_why_it_failed() {
        assert_eq!(answer(Ending::Code(0), "ok\n".into(), "").unwrap(), "ok\n");
        assert!(matches!(
            answer(Ending::Code(NOT_FOUND), "sh: docker: not found".into(), ""),
            Err(DockerError::Missing)
        ));
        assert!(matches!(
            answer(Ending::Code(1), "Cannot connect to the Docker daemon\n".into(), ""),
            Err(DockerError::Failed(said)) if said == "Cannot connect to the Docker daemon"
        ));
        assert!(matches!(
            answer(Ending::Code(255), String::new(), "ssh: connection closed\n"),
            Err(DockerError::Failed(said)) if said == "ssh: connection closed"
        ));
        assert!(matches!(
            DockerError::from(complete::Failure::Timeout),
            DockerError::TimedOut
        ));
    }

    #[test]
    fn a_call_there_ended_by_a_signal_fails_with_what_it_printed() {
        assert!(matches!(
            answer(Ending::Signal(9), "  killed \n".into(), ""),
            Err(DockerError::Failed(said)) if said == "killed"
        ));
        assert!(
            matches!(answer(Ending::Unknown, String::new(), ""), Err(DockerError::Failed(said)) if said.is_empty())
        );
    }

    #[test]
    fn a_call_is_labelled_by_its_verb_after_the_context() {
        assert_eq!(label(&docker(&["--context", "default", "ps"], None)), "docker ps");
        assert_eq!(label(&docker(&["version"], None)), "docker ");
    }

    use std::sync::mpsc;
    use std::time::Duration;

    use ide_remote_testing::Bench;

    fn docker(args: &[&str], cwd: Option<PathBuf>) -> ide_docker::Command {
        ide_docker::Command {
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
            cwd,
        }
    }

    fn place(bench: &Bench, path: Option<String>) -> Place {
        Place::There {
            mirror: bench.mirror.clone(),
            root: bench.root.clone(),
            path,
        }
    }

    #[test]
    fn a_call_there_names_the_copys_paths_as_the_ones_there_and_starts_in_the_copys_folder() {
        let bench = Bench::new("docker-there-start");
        bench.synced();
        let compose = bench.root.join("deploy/compose.yaml");
        let args = docker(
            &[
                "--context",
                "default",
                "compose",
                "-f",
                &compose.to_string_lossy(),
                "/etc/hosts",
                "ps",
            ],
            None,
        );
        let start = start(&bench.mirror, &bench.root, &Some("/opt/bin".into()), &args);
        let there = bench.mirror.there(&compose).unwrap();
        assert!(there.starts_with(&bench.server), "{}", there.display());
        assert_eq!(start.dir, bench.root);
        assert_eq!(start.program, "docker");
        assert_eq!(
            start.args,
            [
                "--context",
                "default",
                "compose",
                "-f",
                &there.to_string_lossy(),
                "/etc/hosts",
                "ps"
            ]
        );
        assert_eq!(start.env, [("PATH".to_string(), "/opt/bin".to_string())]);

        let sub = bench.root.join("deploy");
        let start = super::start(&bench.mirror, &bench.root, &None, &docker(&["ps"], Some(sub.clone())));
        assert_eq!(start.dir, sub);
        assert!(start.env.is_empty());
        assert_eq!(label(&docker(&["--context", "default", "ps"], None)), "docker ps");
    }

    #[test]
    fn docker_there_answers_with_its_output_its_error_or_that_it_is_missing() {
        let bench = Bench::new("docker-there-run");
        let bin = bench.program(
            "docker",
            "#!/bin/sh\nif [ \"$3\" = fail ]; then echo 'no such context' >&2; exit 1; fi\necho \"$(pwd -P) $*\"\n",
        );
        bench.allowed();
        let path = format!("{}:/usr/bin:/bin", bin.display());
        let docker_there = place(&bench, Some(path));
        assert!(docker_there.has_docker());
        let compose = bench.root.join("compose.yaml");
        let out = docker_there
            .run(
                &docker(
                    &["--context", "default", "compose", "-f", &compose.to_string_lossy()],
                    None,
                ),
                Purpose::Action,
            )
            .unwrap();
        assert_eq!(
            out,
            format!(
                "{} --context default compose -f {}\n",
                bench.server.display(),
                bench.server.join("compose.yaml").display()
            )
        );
        assert!(matches!(
            docker_there.run(&docker(&["--context", "default", "fail"], None), Purpose::Read),
            Err(DockerError::Failed(said)) if said == "no such context"
        ));
        let without = place(&bench, Some("/usr/bin:/bin".into()));
        assert!(matches!(
            without.run(&docker(&["--context", "default", "ps"], None), Purpose::Read),
            Err(DockerError::Missing)
        ));
    }

    #[test]
    fn docker_events_there_hand_on_each_event_and_end_with_the_last_other_line() {
        let bench = Bench::new("docker-there-watch");
        let bin = bench.program(
            "docker",
            "#!/bin/sh\necho '{\"status\":\"start\"}'\necho '  {\"status\":\"die\"}'\necho 'Cannot connect'\n",
        );
        bench.allowed();
        let docker_there = place(&bench, Some(format!("{}:/usr/bin:/bin", bin.display())));
        let (lines, heard) = mpsc::channel();
        let (end, ended) = mpsc::channel();
        docker_there
            .watch(
                &docker(&["--context", "default", "events", "--format", "{{json .}}"], None),
                move |line| lines.send(line.to_string()).unwrap(),
                move |last| end.send(last).unwrap(),
            )
            .unwrap();
        let last = ended.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(last, "Cannot connect");
        let events: Vec<String> = heard.try_iter().collect();
        assert_eq!(events, ["{\"status\":\"start\"}", "  {\"status\":\"die\"}"]);
    }

    #[test]
    fn docker_there_starts_nothing_before_the_users_yes() {
        let bench = Bench::new("docker-there-refused");
        bench.synced();
        let docker_there = place(&bench, None);
        assert!(matches!(
            docker_there.run(&docker(&["--context", "default", "ps"], None), Purpose::Read),
            Err(DockerError::Start(error)) if error.kind() == std::io::ErrorKind::PermissionDenied
        ));
        assert!(matches!(
            docker_there.watch(&docker(&["--context", "default", "events"], None), |_| {}, |_| {}),
            Err(DockerError::Start(_))
        ));
    }

    #[test]
    fn docker_here_without_it_on_the_path_is_missing() {
        let here = Place::Here(vec![("PATH".into(), "/nonexistent".into())]);
        assert!(!here.has_docker());
        assert!(matches!(
            here.run(&docker(&["--context", "default", "ps"], None), Purpose::Read),
            Err(DockerError::Missing)
        ));
        assert!(matches!(
            here.watch(&docker(&["--context", "default", "events"], None), |_| {}, |_| {}),
            Err(DockerError::Missing)
        ));
    }
}
