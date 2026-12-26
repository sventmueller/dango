//! Scripts on the host that run to their end within one deadline, which covers writing their input, what they print
//! and their end, so a host that hangs holds its caller no longer than that.

use std::io;
use std::process::{Command, Stdio};
use std::time::Duration;

use ide_process::complete::{Failure, Finished, Limits, Run, Started};
use ide_process::{Kind, Supervisor};

use crate::Connection;

impl Connection {
    /// Runs `script` there, listed as `label`, with `input` on its standard input, and stops it once it took longer
    /// than `within`; blocks. With its end comes why it did not take all of `input`, if it did not.
    pub fn run(
        &self,
        script: &str,
        label: &str,
        input: Vec<u8>,
        within: Duration,
    ) -> Result<(Finished, Option<io::Error>), Failure> {
        to_end(self.command(script), label, input, Limits::new(within))
    }
}

/// Runs `command`, listed as `label`, as [`Connection::run`] does.
pub(crate) fn to_end(
    mut command: Command,
    label: &str,
    input: Vec<u8>,
    limits: Limits,
) -> Result<(Finished, Option<io::Error>), Failure> {
    let input = (!input.is_empty()).then_some(input);
    command
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let supervisor = Supervisor::global();
    let spawned = (supervisor.spawn_awaited(command, Kind::Tool, label)).map_err(Failure::Start)?;
    let run = Run {
        supervisor,
        limits,
        cancel: None,
    };
    let started = Started {
        id: spawned.id,
        group: Some(spawned.pid),
        stdin: spawned.stdin,
        stdout: spawned.stdout,
        stderr: spawned.stderr,
    };
    run.serve_to_end(started, input)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use ide_process::Ending;

    use super::*;

    fn sh(script: &str, input: Vec<u8>, within: Duration) -> Result<(Finished, Option<io::Error>), Failure> {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        to_end(command, "test", input, Limits::new(within))
    }

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn the_deadline_covers_a_program_that_prints_nothing_and_one_that_takes_no_input() {
        for input in [Vec::new(), vec![b'x'; 4 * 1024 * 1024]] {
            let began = Instant::now();
            let ended = sh("exec sleep 60", input, Duration::from_millis(300));
            assert!(matches!(ended, Err(Failure::Timeout)), "{ended:?}");
            assert!(began.elapsed() < LONG);
        }
    }

    #[test]
    fn a_program_that_leaves_its_input_still_says_how_it_ended() {
        let (finished, cut_short) = sh("echo no >&2; exit 126", vec![b'x'; 4 * 1024 * 1024], LONG).unwrap();
        assert_eq!(finished.ending, Ending::Code(126));
        assert_eq!(finished.stderr.text.trim(), "no");
        assert!(cut_short.is_some());
        let (finished, cut_short) = sh("cat", b"all".to_vec(), LONG).unwrap();
        assert!(finished.succeeded() && cut_short.is_none());
        assert_eq!(finished.stdout, b"all");
    }
}
