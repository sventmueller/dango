//! Running a short-lived program to its end through the supervisor (E319, E326): its input written in full, its
//! standard output read to its end within a limit, its standard error kept as bounded diagnostics. One deadline
//! covers writing the input, the program's end and the closing of its output pipes. A run past the deadline,
//! cancelled, whose input was cut short, whose output failed or outgrew its limit gives no output at all, so no part
//! of one counts as a result. Once the program ended, what is left of its process group is ended, and a grandchild
//! outside it that holds a pipe holds the caller no longer than the deadline.
//!
//! ```
//! use std::process::Command;
//! use std::time::Duration;
//!
//! use ide_process::complete::{Limits, Run};
//! use ide_process::{Kind, Supervisor};
//!
//! let supervisor = Supervisor::new();
//! let run = Run { supervisor: &supervisor, limits: Limits::new(Duration::from_secs(10)), cancel: None };
//! let finished = run.command(Command::new("/bin/cat"), Kind::Tool, "cat", Some(b"hello".to_vec()))?;
//! assert!(finished.succeeded());
//! assert_eq!(finished.stdout, b"hello");
//! assert!(!finished.stderr.truncated);
//! # Ok::<(), ide_process::complete::Failure>(())
//! ```

use std::io;
use std::process::{ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use ide_core::Cancel;

use crate::pipes::{Pipes, Stream};
use crate::supervisor::{Ending, Kind, ProcessId, Supervisor};
use crate::tail::Tail;

/// How often a run looks at its program's end, its cancel and its deadline while nothing arrives.
const POLL: Duration = Duration::from_millis(50);

/// How long the pipes of a program that ended may stay open before what is left of its process group is ended.
const AFTERMATH: Duration = Duration::from_millis(500);

/// How long a stopped program, or what is left of its group, gets between SIGTERM and SIGKILL.
const GRACE: Duration = Duration::from_millis(500);

/// How far a run may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How long the whole run may take: input, end and the closing of the outputs.
    pub deadline: Duration,
    /// The most bytes of standard output the caller needs; more fails the run.
    pub stdout: usize,
    /// How many bytes of the end of standard error are kept.
    pub stderr: usize,
}

impl Limits {
    /// `deadline` with 64 MiB of standard output and 64 KiB of diagnostics.
    pub fn new(deadline: Duration) -> Limits {
        Limits {
            deadline,
            stdout: 64 * 1024 * 1024,
            stderr: 64 * 1024,
        }
    }
}

/// The end of a program's standard error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostics {
    /// What was kept, from a whole line once something was dropped.
    pub text: String,
    /// Whether its start was dropped for the limit.
    pub truncated: bool,
}

/// A program that ended on its own, after its pipes closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub ending: Ending,
    /// Its whole standard output.
    pub stdout: Vec<u8>,
    /// The end of its standard error.
    pub stderr: Diagnostics,
}

impl Finished {
    /// Whether it ended with exit code 0.
    pub fn succeeded(&self) -> bool {
        self.ending == Ending::Code(0)
    }
}

/// Why a run gave no output.
#[derive(Debug)]
pub enum Failure {
    /// The program could not be started.
    Start(io::Error),
    /// Its input could not be written in full; `UnexpectedEof` when the program ended without taking all of it.
    Input(io::Error),
    /// Reading an output failed before its end.
    Output(io::Error),
    /// Its standard output outgrew `limit` bytes, and it was stopped.
    TooLarge {
        /// The limit it outgrew.
        limit: usize,
    },
    /// It, or a pipe of it, was still open at the deadline, and it was stopped.
    Timeout,
    /// The run was cancelled, and it was stopped.
    Cancelled,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Start(error) => write!(f, "could not start: {error}"),
            Failure::Input(error) => write!(f, "did not take all of its input: {error}"),
            Failure::Output(error) => write!(f, "its output could not be read: {error}"),
            Failure::TooLarge { limit } => write!(f, "printed more than {limit} bytes"),
            Failure::Timeout => f.write_str("took too long"),
            Failure::Cancelled => f.write_str("was cancelled"),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Failure::Start(error) | Failure::Input(error) | Failure::Output(error) => Some(error),
            Failure::TooLarge { .. } | Failure::Timeout | Failure::Cancelled => None,
        }
    }
}

/// A program already started through the supervisor, such as one on a remote workspace's server.
pub struct Started {
    /// Its id in the supervisor.
    pub id: ProcessId,
    /// Its process group, which is ended once it ended; `None` when that group is not this run's to end.
    pub group: Option<u32>,
    /// Its input, which [`Run::serve`] writes and closes.
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

/// How programs are run to their end: through `supervisor`, within `limits`, stopped once `cancel` is.
#[derive(Clone, Copy)]
pub struct Run<'a> {
    /// The supervisor the programs run under.
    pub supervisor: &'a Supervisor,
    /// How far each run may go.
    pub limits: Limits,
    /// What stops a run early.
    pub cancel: Option<&'a Cancel>,
}

impl Run<'_> {
    /// Starts `command`, whose standard streams this sets, listed as `label`, writes `input` to it and runs it to its
    /// end.
    pub fn command(
        &self,
        mut command: Command,
        kind: Kind,
        label: impl Into<String>,
        input: Option<Vec<u8>>,
    ) -> Result<Finished, Failure> {
        command
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let spawned = self
            .supervisor
            .spawn_awaited(command, kind, label)
            .map_err(Failure::Start)?;
        self.serve(
            Started {
                id: spawned.id,
                group: Some(spawned.pid),
                stdin: spawned.stdin,
                stdout: spawned.stdout,
                stderr: spawned.stderr,
            },
            input,
        )
    }

    /// Writes `input` to `started` and serves its pipes on this thread until it ended and they closed.
    pub fn serve(&self, started: Started, input: Option<Vec<u8>>) -> Result<Finished, Failure> {
        match self.serve_to_end(started, input)? {
            (finished, None) => Ok(finished),
            (_, Some(error)) => Err(Failure::Input(error)),
        }
    }

    /// [`Run::serve`] for a caller to whom the end of a program that did not take all of `input` still says something,
    /// such as a shell's exit code: that end, with why the input was cut short.
    pub fn serve_to_end(
        &self,
        started: Started,
        input: Option<Vec<u8>>,
    ) -> Result<(Finished, Option<io::Error>), Failure> {
        let deadline = Instant::now() + self.limits.deadline;
        let group = started.group.and_then(|pid| libc::pid_t::try_from(pid).ok());
        let pipes = match Pipes::new(started.stdin, input, started.stdout, started.stderr) {
            Ok(pipes) => pipes,
            Err(error) => {
                self.give_up(started.id, group);
                return Err(Failure::Start(error));
            }
        };
        let mut serving = Serving {
            run: self,
            id: started.id,
            group,
            deadline,
            pipes,
            stdout: Vec::new(),
            stderr: Tail::new(self.limits.stderr),
            outgrown: false,
        };
        match serving.until_closed() {
            Ok(ending) => {
                let cut_short = serving.input_cut_short();
                let Serving { stdout, stderr, .. } = serving;
                let finished = Finished {
                    ending,
                    stdout,
                    stderr: Diagnostics {
                        text: stderr.text(),
                        truncated: stderr.dropped() > 0,
                    },
                };
                Ok((finished, cut_short))
            }
            Err(failure) => {
                self.give_up(started.id, group);
                Err(failure)
            }
        }
    }

    /// Stops the program `id` and what is left of its group, and gives up its end, for a run that no longer waits.
    fn give_up(&self, id: ProcessId, group: Option<libc::pid_t>) {
        self.supervisor.stop(id, GRACE);
        self.supervisor.release(id);
        if let Some(group) = group {
            signal_group(group, libc::SIGKILL);
        }
    }
}

/// One run while its program runs.
struct Serving<'r, 'a> {
    run: &'r Run<'a>,
    id: ProcessId,
    group: Option<libc::pid_t>,
    deadline: Instant,
    pipes: Pipes,
    stdout: Vec<u8>,
    stderr: Tail,
    outgrown: bool,
}

/// What is left of a program's group after it ended while its pipes stay open.
#[derive(Clone, Copy)]
enum Leftovers {
    /// Waiting until the instant to ask them to end.
    Wait(Instant),
    /// Asked with SIGTERM; SIGKILL at the instant.
    Asked(Instant),
    /// Killed, or none to end.
    Done,
}

impl Serving<'_, '_> {
    /// Serves the pipes until the program ended and they closed; the program's end, or why the run failed.
    fn until_closed(&mut self) -> Result<Ending, Failure> {
        let mut ended: Option<(Ending, Leftovers)> = None;
        loop {
            self.check()?;
            let now = Instant::now();
            let open = self.pipes.open();
            if ended.is_none() {
                let look = if open {
                    Duration::ZERO
                } else {
                    POLL.min(self.deadline.saturating_duration_since(now))
                };
                if let Some(ending) = self.run.supervisor.wait(self.id, look) {
                    ended = Some((ending, Leftovers::Wait(Instant::now() + AFTERMATH)));
                }
            }
            if let Some((ending, leftovers)) = &mut ended {
                if !open {
                    return Ok(*ending);
                }
                *leftovers = self.end_leftovers(*leftovers, now);
            }
            if open {
                self.step(POLL.min(self.deadline.saturating_duration_since(now)))?;
            }
        }
    }

    /// Fails the run once it was cancelled, passed its deadline, outgrew its limit or could not read an output.
    fn check(&mut self) -> Result<(), Failure> {
        if let Some(error) = self.pipes.take_output_error() {
            return Err(Failure::Output(error));
        }
        if self.outgrown {
            return Err(Failure::TooLarge {
                limit: self.run.limits.stdout,
            });
        }
        if self.run.cancel.is_some_and(Cancel::is_cancelled) {
            return Err(Failure::Cancelled);
        }
        if Instant::now() >= self.deadline {
            return Err(Failure::Timeout);
        }
        Ok(())
    }

    fn step(&mut self, look: Duration) -> Result<(), Failure> {
        let (stdout, stderr, outgrown) = (&mut self.stdout, &mut self.stderr, &mut self.outgrown);
        let limit = self.run.limits.stdout;
        self.pipes
            .step(Some(look), &mut |stream, bytes| match stream {
                Stream::Stdout if !*outgrown => {
                    if stdout.len() + bytes.len() > limit {
                        *outgrown = true;
                        stdout.clear();
                    } else {
                        stdout.extend_from_slice(bytes);
                    }
                }
                Stream::Stdout => {}
                Stream::Stderr => stderr.push(bytes),
            })
            .map_err(Failure::Output)
    }

    /// Why the program that ended did not take all of its input, `None` where it did.
    fn input_cut_short(&mut self) -> Option<io::Error> {
        (self.pipes.take_input_error())
            .or_else(|| (!self.pipes.input_complete()).then(|| io::ErrorKind::UnexpectedEof.into()))
    }

    /// Ends what is left of the group of a program that ended once [`AFTERMATH`] passed: SIGTERM, then SIGKILL.
    fn end_leftovers(&self, leftovers: Leftovers, now: Instant) -> Leftovers {
        let Some(group) = self.group else {
            return Leftovers::Done;
        };
        match leftovers {
            Leftovers::Wait(at) if now >= at => {
                signal_group(group, libc::SIGTERM);
                Leftovers::Asked(now + GRACE)
            }
            Leftovers::Asked(at) if now >= at => {
                signal_group(group, libc::SIGKILL);
                Leftovers::Done
            }
            other => other,
        }
    }
}

/// Sends `signal` to process group `group` while it has members.
fn signal_group(group: libc::pid_t, signal: libc::c_int) {
    if ide_core::system::group_exists(group) {
        ide_core::system::signal_group(group, signal);
    }
}

#[cfg(test)]
mod tests;
