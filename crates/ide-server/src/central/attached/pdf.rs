//! The text of a PDF: another program reads it, so a file made to break its reader does not break the server.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use ide_process::complete::{Failure, Limits, Run};
use ide_process::{Kind, Supervisor};

use crate::hub::Hub;

/// The command of the Mac's server app that reads a PDF from its input.
pub const COMMAND: &str = "read-pdf";

/// macOS takes about a minute to load what recognizes text in pictures when that is used for the first time.
const LONGEST: Duration = Duration::from_secs(150);

/// Why a PDF gave no text, in words for the agent.
#[derive(Debug)]
pub(super) enum Unread {
    NoReader,
    Damaged,
    NoText,
    /// What the reader said itself.
    Said(String),
    Failed(Failure),
}

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unread::NoReader => f.write_str("it takes the program `pdftotext`, which is not installed on the server"),
            Unread::Damaged => f.write_str("it is damaged"),
            Unread::NoText => f.write_str("it holds no text, only pictures of pages"),
            Unread::Said(why) => f.write_str(why),
            Unread::Failed(Failure::Timeout) => f.write_str("it took too long, which another try may not"),
            Unread::Failed(failure) => write!(f, "{failure}"),
        }
    }
}

/// The text of the PDF `content`.
pub(super) fn text(hub: &Hub, content: Vec<u8>) -> Result<String, Unread> {
    let environment = hub.agents().login_environment();
    let own = std::env::current_exe().ok();
    // Under Linux, in a test and as the bare program, the server has no reader of its own.
    let own = own.filter(|own| cfg!(all(target_os = "macos", not(test))) && !own.ends_with("ide-server"));
    let command = match own {
        Some(own) => {
            let mut command = Command::new(own);
            command.arg(COMMAND);
            command
        }
        None => {
            let path = ide_process::tool::var(&environment, "PATH");
            let program = ide_process::tool::which("pdftotext", path);
            let program = program.ok_or(Unread::NoReader)?;
            let mut command = Command::new(program);
            command.args(["-enc", "UTF-8", "-", "-"]);
            command
                .env_clear()
                .envs(environment.iter().map(|(name, value)| (name, value)));
            command
        }
    };
    read(command, content, LONGEST)
}

fn read(mut command: Command, content: Vec<u8>, deadline: Duration) -> Result<String, Unread> {
    command.current_dir(Path::new("/"));
    let run = Run {
        supervisor: Supervisor::global(),
        limits: Limits::new(deadline),
        cancel: None,
    };
    let finished = run.command(command, Kind::Tool, "PDF", Some(content));
    let finished = match finished {
        Ok(finished) => finished,
        // A reader that gives up on a broken file need not take all of it.
        Err(Failure::Input(_)) => return Err(Unread::Damaged),
        Err(failure) => return Err(Unread::Failed(failure)),
    };
    if !finished.succeeded() {
        let why = finished.stderr.text.trim();
        return Err(if why.is_empty() {
            Unread::Damaged
        } else {
            Unread::Said(why.to_owned())
        });
    }
    // `pdftotext` ends each page with a form feed.
    let text = String::from_utf8_lossy(&finished.stdout).replace('\u{c}', "\n");
    if text.trim().is_empty() {
        return Err(Unread::NoText);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(script: &str, deadline: Duration) -> Result<String, Unread> {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        read(command, b"%PDF of the user".to_vec(), deadline)
    }

    #[test]
    fn what_the_reader_says_is_the_text_and_its_failure_the_reason() {
        let long = Duration::from_secs(20);
        assert_eq!(reader("cat", long).unwrap(), "%PDF of the user");
        let failed = |script: &str, deadline| reader(script, deadline).unwrap_err().to_string();
        assert_eq!(
            failed("cat >/dev/null; printf 'it needs a password' >&2; exit 1", long),
            "it needs a password"
        );
        assert_eq!(failed("cat >/dev/null; exit 1", long), "it is damaged");
        assert!(failed("cat >/dev/null", long).contains("no text"));
        assert_eq!(
            failed("cat >/dev/null; sleep 30", Duration::from_millis(300)),
            "it took too long, which another try may not"
        );
    }
}
