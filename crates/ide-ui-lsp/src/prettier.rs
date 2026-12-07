//! Prettier as the formatter of a document (E133): run with `--stdin-filepath` through the supervisor with the login
//! shell's environment, only in trusted folders since Prettier loads plugins from the project, and applied only to
//! the revision it was asked for, as one undo step. In a remote workspace's copy it runs on the server, once the user
//! let the workspace run programs there (E216).

use crate::EditorSerial;
use ide_document::Revision;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use ide_core::settings::Settings;
use ide_process::{Ending, Kind, Supervisor};
use ide_project::prettier::{self, Formatter, Outcome};
use splat_i18n::{t, tf};

use super::LspState;
use super::rename::Then;
use crate::editor::Editor;
use crate::host as editor;
use ide_ui_common::util::main_soon;

/// How long Prettier may take before the document is saved without it.
const WAIT: Duration = Duration::from_secs(5);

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
    let text = view.document().text().to_string();
    let id = super::next_id(state);
    state.formatting.wait(serial, id, then);
    let spawned = ide_ui_common::util::spawn("prettier", move || {
        let env = ide_ui_common::workspace_host::environment(Duration::from_secs(10));
        let outcome = format_text(&run, &text, &env);
        main_soon(move || finished(&editor::state(), serial, id, revision, outcome));
    });
    if let Err(error) = spawned {
        finished(state, serial, id, revision, Outcome::Failed(error.to_string()));
    }
    Ok(())
}

/// Runs Prettier on `text` and waits up to `WAIT` for it.
fn format_text(run: &Run, text: &str, env: &[(String, String)]) -> Outcome {
    if let Some(there) = &run.there {
        return there.format(&run.file, text, WAIT);
    }
    let mut command = Command::new(&run.program);
    command
        .arg("--stdin-filepath")
        .arg(&run.file)
        .current_dir(&run.dir)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let supervisor = Supervisor::global();
    let mut spawned = match supervisor.spawn(command, Kind::Tool, "prettier") {
        Ok(spawned) => spawned,
        Err(error) => return Outcome::Failed(error.to_string()),
    };
    let input = text.as_bytes().to_vec();
    let stdin = spawned.stdin.take();
    let writer = ide_ui_common::util::spawn_joined("prettier-input", move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(&input);
        }
    });
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        ide_ui_common::util::spawn_joined("prettier-output", move || {
            let mut out = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut out);
            }
            out
        })
    };
    let stdout = read(spawned.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = read(spawned.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let Some(ending) = supervisor.wait(spawned.id, WAIT) else {
        supervisor.stop(spawned.id, Duration::from_millis(200));
        return Outcome::Failed(t("Prettier hat nicht rechtzeitig geantwortet").to_string());
    };
    if let Ok(writer) = writer {
        writer.join();
    }
    let output =
        |read: Result<ide_ui_common::util::Joined<Vec<u8>>, _>| read.ok().and_then(|r| r.join()).unwrap_or_default();
    let (out, err) = (output(stdout), output(stderr));
    let code = match ending {
        Ending::Code(code) => Some(code),
        _ => None,
    };
    prettier::outcome(code, out, &err)
}

/// Applies what Prettier answered to the editor `serial`, if its text is still the one of `revision`, then runs what
/// waited for the formatting.
fn finished(state: &LspState, serial: EditorSerial, id: u64, revision: Revision, outcome: Outcome) {
    let Some(view) = editor::find_editor(serial) else {
        return;
    };
    let then = state.formatting.take(serial, id);
    let Some(then) = then else { return };
    match outcome {
        Outcome::Formatted(text) if view.document().revision() == revision => {
            if text != view.document().text().to_string() {
                let changes = view.document_mut().reformat(&text);
                match changes {
                    Ok(changes) => view.apply_model_changes(&changes),
                    Err(error) => ide_ui_common::diag::report("applying Prettier's formatting", error),
                }
            }
        }
        Outcome::Formatted(_) => {
            super::status::note(&*view, t("Ohne Formatieren: der Text hat sich inzwischen geändert"))
        }
        Outcome::Failed(why) => super::status::note(&*view, &tf("Prettier: {}", &[&why])),
    }
    if let Some(then) = then {
        then(&*view);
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
}
