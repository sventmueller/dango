//! Prettier as the formatter of a document (E133): run with `--stdin-filepath` through the supervisor with the login
//! shell's environment, only in trusted folders since Prettier loads plugins from the project, and applied only to
//! the revision it was asked for, as one undo step. In a remote workspace's copy it runs on the server, once the user
//! let the workspace run programs there (E216).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use ide_core::settings::Settings;
use ide_process::complete::{self, Failure, Limits};
use ide_process::{Ending, Kind, Supervisor};
use ide_project::prettier::{self, Formatter, Outcome};
use splat_i18n::{t, tf};

use super::LspState;
use super::rename::Then;
use crate::editor::Editor;
use crate::formatting::{By, Owed, Prepared, settle};

/// How long Prettier may take before the document is saved without it.
const WAIT: Duration = Duration::from_secs(5);

/// The most Prettier may answer with, the whole formatted document.
const OUTPUT: usize = 256 * 1024 * 1024;

/// What a run needs: the program, the folder it runs in and the file it formats.
struct Run {
    program: PathBuf,
    dir: PathBuf,
    file: PathBuf,
    /// The server that runs it for a file of a remote workspace's copy, in place of `program` here.
    there: Option<Arc<dyn FormatThere>>,
}

/// Prettier on the server of a remote workspace (E216).
pub trait FormatThere: Send + Sync {
    /// Formats `text` as the file `file` of the copy, waiting at most `limit`.
    fn format(&self, file: &Path, text: &str, limit: Duration) -> Outcome;
}

/// The run of Prettier for `view` when Prettier formats its file, else `None` and the server does.
fn run_for(view: &dyn Editor) -> Option<Run> {
    let file = view.document().path()?.to_path_buf();
    let root = view.project_root()?;
    let there = crate::host::prettier_there(&root);
    if there.is_none() && !crate::host::is_trusted(&root) {
        return None;
    }
    let language = view
        .document()
        .language()
        .map(|l| l.name().to_string())
        .unwrap_or_default();
    let setting = Settings::load_user()
        .in_project(&root)
        .get(&ide_core::settings::keys::FORMATTER);
    if prettier::choose(&file, &root, &language, &setting) != Formatter::Prettier {
        return None;
    }
    if there.is_some() {
        return Some(Run {
            program: PathBuf::new(),
            dir: root,
            file,
            there,
        });
    }
    let env = ide_ui_common::workspace_host::try_environment(Duration::ZERO).unwrap_or_default();
    let path = ide_process::tool::var(&env, "PATH");
    let (program, dir) = prettier::program(&file, &root, path)?;
    Some(Run {
        program,
        dir,
        file,
        there: None,
    })
}

/// Whether Prettier formats the document of `view`.
pub(crate) fn formats(view: &dyn Editor) -> bool {
    run_for(view).is_some()
}

/// Whether formatting may change `file` beside a running server: the server formats documents, or Prettier formats
/// files of its kind, as far as a menu can tell without reading the project's configuration from the disk.
pub(crate) fn may_format(server_formats: bool, file: Option<&Path>) -> bool {
    server_formats || file.is_some_and(prettier::knows)
}

/// Formats `view` with Prettier and calls `then` afterwards, also when it failed, took too long or the text changed
/// meanwhile; `false` when Prettier does not format this document, and `then` was not called.
pub(crate) fn format(state: &LspState, view: &dyn Editor, then: Option<Then>) -> Result<(), Option<Then>> {
    let Some(run) = run_for(view) else { return Err(then) };
    let serial = view.lsp().borrow().serial;
    let revision = view.document().revision();
    let text = view.document().text().clone();
    let id = super::next_id(state);
    state.formatting.start(serial, id, revision, then);
    let owed = Owed::new(serial, id, By::Prettier, revision);
    let spawned = ide_ui_common::util::spawn("prettier", move || {
        let env = ide_ui_common::workspace_host::environment(Duration::from_secs(10));
        let input = text.to_string();
        let outcome = format_text(&run, &input, &env);
        drop(input);
        match outcome {
            Outcome::Formatted(formatted) => owed.plan(text, formatted),
            Outcome::Failed(why) => owed.answer(Prepared::Note(tf("Prettier: {}", &[&why]))),
        }
    });
    if let Err(error) = spawned {
        let note = tf("Prettier: {}", &[&error.to_string()]);
        settle(serial, id, By::Prettier, Prepared::Note(note));
    }
    Ok(())
}

/// Runs Prettier on `text` and waits up to `WAIT` for it.
fn format_text(run: &Run, text: &str, env: &[(String, String)]) -> Outcome {
    if let Some(there) = &run.there {
        return there.format(&run.file, text, WAIT);
    }
    let limits = Limits {
        stdout: OUTPUT,
        ..Limits::new(WAIT)
    };
    run_here(Supervisor::global(), run, text.as_bytes().to_vec(), env, limits)
}

/// Runs Prettier on this Mac within `limits`: its answer counts only when it took all of `input`, its output was read
/// to its end and it exited with 0 (E318).
fn run_here(supervisor: &Supervisor, run: &Run, input: Vec<u8>, env: &[(String, String)], limits: Limits) -> Outcome {
    let mut command = Command::new(&run.program);
    command
        .arg("--stdin-filepath")
        .arg(&run.file)
        .current_dir(&run.dir)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)));
    let complete = complete::Run {
        supervisor,
        limits,
        cancel: None,
    };
    match complete.command(command, Kind::Tool, "prettier", Some(input)) {
        Ok(finished) => {
            let code = match finished.ending {
                Ending::Code(code) => Some(code),
                _ => None,
            };
            prettier::outcome(code, finished.stdout, finished.stderr.text.as_bytes())
        }
        Err(Failure::Timeout) => Outcome::Failed(t("Prettier hat nicht rechtzeitig geantwortet").to_string()),
        Err(Failure::Input(_)) => Outcome::Failed(t("Prettier hat den Text nicht vollständig gelesen").to_string()),
        Err(Failure::Output(_) | Failure::TooLarge { .. } | Failure::Cancelled) => {
            Outcome::Failed(t("Prettier hat keine vollständige Antwort gegeben").to_string())
        }
        Err(Failure::Start(error)) => Outcome::Failed(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_is_offered_where_the_server_formats_or_prettier_knows_the_kind_of_file() {
        assert!(!may_format(false, Some(Path::new("/p/main.py"))));
        assert!(may_format(true, Some(Path::new("/p/main.py"))));
        assert!(may_format(false, Some(Path::new("/p/app.ts"))));
        assert!(!may_format(false, None));
    }

    /// A stand-in for Prettier running `script`, in a file of its own that goes with it.
    struct StandIn(PathBuf);

    impl StandIn {
        fn new(name: &str, script: &str) -> StandIn {
            use std::os::unix::fs::PermissionsExt;
            let path = std::env::temp_dir().join(format!("prettier-{name}-{}", std::process::id()));
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            StandIn(path)
        }

        fn format(&self, text: &str, limits: Limits) -> Outcome {
            let run = Run {
                program: self.0.clone(),
                dir: std::env::temp_dir(),
                file: PathBuf::from("/p/app.ts"),
                there: None,
            };
            let env = [("PATH".to_string(), "/usr/bin:/bin".to_string())];
            run_here(&Supervisor::new(), &run, text.as_bytes().to_vec(), &env, limits)
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn limits() -> Limits {
        Limits::new(Duration::from_secs(20))
    }

    fn failed(outcome: &Outcome) -> bool {
        matches!(outcome, Outcome::Failed(_))
    }

    #[test]
    fn what_prettier_answered_in_full_formats_and_a_failure_says_why() {
        let formatting = StandIn::new("whole", "[ \"$1\" = --stdin-filepath ] || exit 9; tr a-z A-Z");
        let big = "x".repeat(2 * 1024 * 1024);
        assert_eq!(
            formatting.format(&big, limits()),
            Outcome::Formatted(big.to_uppercase())
        );
        let refusing = StandIn::new(
            "refusing",
            "cat >/dev/null; echo '[error] app.ts: SyntaxError' >&2; exit 2",
        );
        assert_eq!(
            refusing.format("let", limits()),
            Outcome::Failed("[error] app.ts: SyntaxError".into())
        );
    }

    #[test]
    fn a_text_prettier_did_not_read_in_full_stays_as_it_is_despite_exit_code_zero() {
        let big = "x".repeat(4 * 1024 * 1024);
        let partial = StandIn::new("partial", "head -c 100 >/dev/null; printf formatted");
        assert!(failed(&partial.format(&big, limits())));
        let closed = StandIn::new("closed", "exec 0<&-; printf formatted");
        let outcome = closed.format(&big, limits());
        assert_eq!(
            outcome,
            Outcome::Failed(t("Prettier hat den Text nicht vollständig gelesen").to_string())
        );
    }

    #[test]
    fn an_answer_larger_than_the_limit_counts_for_nothing() {
        let growing = StandIn::new("growing", "cat >/dev/null; yes formatted");
        let limits = Limits {
            stdout: 1024 * 1024,
            ..limits()
        };
        assert_eq!(
            growing.format("let a", limits),
            Outcome::Failed(t("Prettier hat keine vollständige Antwort gegeben").to_string())
        );
    }

    #[test]
    fn a_grandchild_holding_the_output_open_ends_the_run_at_its_deadline_without_formatting() {
        let holding = StandIn::new("holding", "cat; /usr/bin/perl -e 'setpgrp(0, 0); sleep 4' &");
        let deadline = Duration::from_millis(1200);
        let started = std::time::Instant::now();
        let outcome = holding.format("let a", Limits::new(deadline));
        let elapsed = started.elapsed();
        assert_eq!(
            outcome,
            Outcome::Failed(t("Prettier hat nicht rechtzeitig geantwortet").to_string())
        );
        assert!(elapsed < deadline + Duration::from_secs(2), "{elapsed:?}");
    }
}
