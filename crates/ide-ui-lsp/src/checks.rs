//! The checkers without a server of their own, run after a file was saved (E547): started off the main thread, never
//! waited for, and what they found is shown as the servers' diagnostics are. What runs and which results still count is
//! decided in [`ide_lsp::checks`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_lsp::Language;
use ide_lsp::checks::{self, Findings, Job, Linter, Place, Ran};
use ide_process::Supervisor;
use ide_project::FileChange;
use ide_ui_common::util::main_soon;

use crate::chosen::choices;
use crate::editor::Editor;
use crate::languages::registry;
use crate::servers::next_id;
use crate::{LspState, decorate, host, status};

/// How long a check waits for the login shell's environment.
const ENVIRONMENT: Duration = Duration::from_secs(10);

/// Whether `linter` may run in the window of `folder`: once the user trusts it, never for a remote workspace's copy
/// (E553), and unless it is switched off.
fn may_run(linter: Linter, folder: &Path) -> bool {
    host::is_trusted(folder) && host::copy_of(folder).is_none() && !choices(folder).unchecked(&linter.language())
}

/// `view` was saved: the checker of its language runs, if the project configures one.
pub(crate) fn saved(state: &LspState, view: &dyn Editor) {
    let (Some(file), Some(root)) = (view.document().path().map(Path::to_path_buf), view.project_root()) else {
        return;
    };
    let Some(linter) = Language::detect(&file, &[]).and_then(|(language, _)| Linter::of(&language)) else {
        return;
    };
    if !file.starts_with(&root) {
        return;
    }
    if !may_run(linter, &root) {
        let gone = state.checks.borrow_mut().forget_file(&file);
        return publish(state, &root, gone);
    }
    let asked = {
        let (file, root) = (file.clone(), root.clone());
        ide_core::lane::DISK.ask(
            move || {
                let found = checks::place(linter, &file, &root);
                (file, root, found)
            },
            move |looked| {
                main_soon(move || {
                    if let Some((file, root, found)) = looked {
                        placed(&host::state(), &file, &root, found);
                    }
                });
            },
        )
    };
    if let Err(refused) = asked {
        ide_ui_common::diag::report("looking for a checker's configuration", format!("{refused:?}"));
    }
}

/// The checker for `file`, saved in the window of `root`, runs at the place and with the configuration `found`, or not
/// at all.
fn placed(state: &LspState, file: &Path, root: &Path, found: Option<(Place, PathBuf)>) {
    let Some((place, config)) = found.filter(|(place, _)| may_run(place.linter, root)) else {
        let gone = state.checks.borrow_mut().forget_file(file);
        return publish(state, root, gone);
    };
    let job = state
        .checks
        .borrow_mut()
        .saved(&place, config, root, file, || next_id(state));
    if let Some(job) = job {
        start(state, job);
    }
    refresh(root);
}

/// Runs `job` on a thread of its own.
fn start(state: &LspState, job: Job) {
    let theirs = job.clone();
    let started = ide_ui_common::util::spawn("lsp-check", move || {
        let mut env = ide_ui_common::workspace_host::environment_in(&theirs.root, ENVIRONMENT, Some(&theirs.cancel));
        if env.is_empty() {
            env = ide_ui_common::workspace_host::environment(ENVIRONMENT);
        }
        if theirs.place.linter.runs_on_node() {
            env = registry().with_node(&env);
        }
        let ran = checks::run(Supervisor::global(), &env, &theirs);
        main_soon(move || ended(&host::state(), &theirs, ran));
    });
    if let Err(why) = started {
        ended(state, &job, Ran::Failed(why.0));
    }
}

fn ended(state: &LspState, job: &Job, ran: Ran) {
    if let Ran::Failed(why) = &ran {
        ide_ui_common::diag::report("running a checker", format!("{}: {why}", job.place.linter.name()));
    }
    let (changed, next) = state.checks.borrow_mut().ended(job, ran);
    publish(state, &job.root, changed);
    if let Some(next) = next {
        start(state, next);
    }
    refresh(&job.root);
}

/// Shows `changed` of the project at `root` in the Problems panel, to the own agent and in the open editors. An editor
/// with unsaved edits keeps what it shows, which moves along with them, until its next save is checked.
fn publish(state: &LspState, root: &Path, changed: Vec<Findings>) {
    if changed.is_empty() {
        return;
    }
    let editors = host::all_editors();
    for found in changed {
        if !found.diagnostics.is_empty() {
            state.lsp_diagnostics.started(found.source, root);
        }
        state
            .lsp_diagnostics
            .publish_soon(&found.file, found.source, found.diagnostics.clone());
        for view in &editors {
            let shows = view.document().path() == Some(&found.file)
                && (found.diagnostics.is_empty() || !view.document().is_dirty());
            if shows {
                decorate::arriving::arrived(&**view, found.source, found.diagnostics.clone());
            }
        }
    }
}

/// The status bars of the editors in the window of `root` show how the checks stand.
fn refresh(root: &Path) {
    for view in host::all_editors() {
        if view.project_root().as_deref() == Some(root) {
            status::refresh(&*view);
        }
    }
}

/// `view` opened `path` in the window of `root`: it shows what was found there before.
pub(crate) fn opened(state: &LspState, view: &dyn Editor, root: &Path, path: &Path) {
    if !path.starts_with(root) || view.document().is_dirty() {
        return;
    }
    let found = state.checks.borrow().of_file(path);
    for found in found {
        decorate::arriving::arrived(view, found.source, found.diagnostics);
    }
}

/// The watcher of the window of `folder` saw `files` change: what was found in deleted ones goes.
pub(crate) fn files_changed(state: &LspState, folder: &Path, files: &BTreeMap<PathBuf, FileChange>) {
    for (file, _) in files.iter().filter(|(_, change)| **change == FileChange::Deleted) {
        if state.checks.borrow().knows(file) {
            let gone = state.checks.borrow_mut().forget_file(file);
            publish(state, folder, gone);
        }
    }
}

/// The checks `gone` picks by their checker and window folder end, and their findings go.
pub(crate) fn give_up(state: &LspState, gone: impl Fn(Linter, &Path) -> bool) {
    let (changed, sources) = state.checks.borrow_mut().give_up(gone);
    let editors = host::all_editors();
    for found in changed {
        for view in &editors {
            if view.document().path() == Some(&found.file) {
                decorate::set_diagnostics_from(&**view, found.source, &[]);
            }
        }
    }
    for source in sources {
        state.lsp_diagnostics.stopped(source);
    }
}

/// The checks of the languages the user switched off end.
pub(crate) fn follow_choices(state: &LspState) {
    give_up(state, |linter, folder| choices(folder).unchecked(&linter.language()));
}
