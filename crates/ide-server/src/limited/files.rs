//! The files of a project for work that nobody watches (E647): a program of its own reads them in a hull that shows it
//! nothing else, so a trick in what the model asks for ends there.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use ide_agent::ToolSpec;
use ide_agent::reading::ProjectFiles;
use ide_process::sandbox::{Hull, launcher};
use ide_process::{Kind, ProcessId, Supervisor};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The command of `ide-server` that [`serve`] answers.
pub const COMMAND: &str = "limited-files";

/// How long one call may take.
const LONGEST: Duration = Duration::from_secs(60);
/// The most of an answer the model gets, in bytes.
const MOST: usize = 60_000;
/// The most the program may say in one line.
const LINE: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Asked {
    tool: String,
    input: Value,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Found {
    pub(crate) text: String,
    pub(crate) failed: bool,
}

impl Found {
    fn failed(text: &str) -> Found {
        Found {
            text: text.to_owned(),
            failed: true,
        }
    }
}

/// The program in the hull: answers each line of standard input about the project it was started in.
pub fn serve() -> std::io::Result<()> {
    let files = ProjectFiles::open(&std::env::current_dir()?)?;
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let found = match serde_json::from_str::<Asked>(&line?) {
            Ok(Asked { tool, input }) => {
                let (text, failed) = files.run(&tool, &input);
                Found { text, failed }
            }
            Err(error) => Found::failed(&error.to_string()),
        };
        serde_json::to_writer(&mut out, &found)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}

/// The running program; dropping it ends it.
pub(crate) struct Files {
    supervisor: Supervisor,
    id: ProcessId,
    asks: ChildStdin,
    answers: Receiver<Found>,
}

impl Files {
    /// Starts `program` for `project`, of which it does not see what it `hides`, with folders of its own in `scratch`.
    /// `path` is the `PATH` that finds bubblewrap.
    pub(crate) fn start(
        (program, scratch): (&Path, &Path),
        (project, hides): (&Path, &[PathBuf]),
        path: Option<&str>,
    ) -> std::io::Result<Files> {
        let (home, temp) = (scratch.join("home"), scratch.join("temp"));
        for folder in [&home, &temp] {
            std::fs::create_dir_all(folder)?;
        }
        let shell = launcher(path.map(std::ffi::OsStr::new));
        let shell = shell.ok_or_else(|| std::io::Error::other("bubblewrap (`bwrap`) is not installed"))?;
        let project = [PathBuf::from(project)];
        let hull = Hull::new(&[program.to_owned()], &home, &temp)
            .reads(&project)
            .hides(hides)
            .launcher(&shell);
        let [project] = &project;
        let mut command = hull.command(program, project)?;
        (command.arg(COMMAND).stdin(Stdio::piped()).stdout(Stdio::piped())).stderr(Stdio::null());
        let supervisor = Supervisor::global().clone();
        let mut started = supervisor.spawn(command, Kind::Tool, "files of an automation")?;
        let (Some(asks), Some(says)) = (started.stdin.take(), started.stdout.take()) else {
            supervisor.stop(started.id, Duration::ZERO);
            return Err(std::io::Error::other("it has no pipes"));
        };
        let (tell, answers) = channel();
        let files = Files {
            supervisor,
            id: started.id,
            asks,
            answers,
        };
        std::thread::Builder::new()
            .name("server-limited-files".into())
            .spawn(move || {
                let mut says = BufReader::new(says);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    let read = says.by_ref().take(LINE).read_until(b'\n', &mut line);
                    if !read.is_ok_and(|read| read > 0) {
                        return;
                    }
                    let found =
                        serde_json::from_slice(&line).unwrap_or_else(|_| Found::failed("The answer was damaged."));
                    if tell.send(found).is_err() {
                        return;
                    }
                }
            })?;
        Ok(files)
    }

    pub(crate) fn tools() -> Vec<ToolSpec> {
        ProjectFiles::tools()
    }

    /// What `tool` finds; none once the program no longer answers.
    pub(crate) fn run(&mut self, tool: &str, input: &Value) -> Option<Found> {
        let asked = Asked {
            tool: tool.to_owned(),
            input: input.clone(),
        };
        let mut line = serde_json::to_vec(&asked).ok()?;
        line.push(b'\n');
        self.asks.write_all(&line).ok()?;
        match self.answers.recv_timeout(LONGEST) {
            Ok(found) => Some(Found {
                text: start(&found.text, MOST),
                ..found
            }),
            // A late answer would be taken for that of the next call.
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                self.supervisor.stop(self.id, Duration::ZERO);
                None
            }
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        self.supervisor.stop(self.id, Duration::ZERO);
    }
}

/// The start of `text`, at most `most` bytes, saying where it was cut.
pub(crate) fn start(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let mut to = most;
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    format!("{}\n[cut here]", text.get(..to).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `script` in place of the program answers to two calls; none where this system starts no hull.
    fn answers(name: &str, script: &str) -> Option<[Option<Found>; 2]> {
        let path = std::env::var("PATH").ok();
        let shell = launcher(path.as_deref().map(std::ffi::OsStr::new))?;
        let probed = ide_process::sandbox::probe(&shell).ok()?.status();
        probed.is_ok_and(|status| status.success()).then_some(())?;
        let dir = ide_core::testing::scratch(name);
        std::fs::create_dir_all(dir.join("project")).unwrap();
        let program = ide_core::testing::script(dir.path(), "files", script);
        let started = Files::start(
            (&program, &dir.join("own")),
            (&dir.join("project"), &[]),
            path.as_deref(),
        );
        let mut files = started.expect("starts");
        Some([(); 2].map(|()| files.run("grep", &serde_json::json!({"pattern": "x"}))))
    }

    #[test]
    fn an_answer_is_cut_and_a_program_that_ended_gives_none() {
        let long = "#!/bin/sh\nread -r line\nprintf '{\"text\":\"'\nhead -c 70000 /dev/zero | tr '\\0' 'a'\nprintf '\",\"failed\":false}\\n'";
        let Some([first, second]) = answers("limited-files-long", long) else {
            return;
        };
        let first = first.expect("answers");
        assert!(first.text.len() < 70_000 && first.text.ends_with("[cut here]") && !first.failed);
        assert_eq!(second, None);
        let [damaged, _] = answers("limited-files-damaged", "#!/bin/sh\nread -r line\necho nonsense").unwrap();
        assert!(damaged.expect("answers").failed);
    }
}
