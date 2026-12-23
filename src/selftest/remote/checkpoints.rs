//! The checkpoints part of the `remote` scenario (phase 16, stage 7a): a checkpoint of the folder there with an unsaved
//! editor, a turn that changes and adds files there, and the rewind of the code, which sets the server back, has the
//! copy and the open editor follow, and gives the unsaved text back. No agent runs there, so the scenario takes the
//! steps an agent tab takes through its store. It needs the user's yes to running programs there, which the Git part
//! gave, and leaves the folder, its index and its refs there as it found them.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_git::{Checkpoint, Restore};
use ide_ui_remote::{Remote, Trigger};
use objc2::rc::Retained;
use objc2_foundation::NSRange;

use super::copy::editor_of;
use super::git::script;
use super::writes::{sum_of, there};
use super::{CONNECT, SCENARIO};
use crate::selftest::helpers::{type_at, wait_within};
use crate::selftest::{check, give_up};
use crate::window::WindowController;

/// What the scenario's files hold before the turn.
const A: &str = "a\n";
const B: &str = "b\n";
/// What the user typed before the prompt, and after it.
const UNSAVED: &str = "unsaved ";
const LATER: &str = "later ";

/// What the scenario makes there, unique to this run.
struct Names {
    /// The file with the unsaved text.
    a: PathBuf,
    /// The file the turn changes.
    b: PathBuf,
    /// The file the turn adds.
    c: PathBuf,
    thread: String,
    /// The copy's folder as the window holds it.
    base: PathBuf,
}

impl Names {
    fn of(base: &Path) -> Names {
        let stem = format!("ide-selftest-{}-checkpoint", std::process::id());
        Names {
            a: base.join(format!("{stem}-a.txt")),
            b: base.join(format!("{stem}-b.txt")),
            c: base.join(format!("{stem}-c.txt")),
            thread: format!("selftest-{}", std::process::id()),
            base: base.to_path_buf(),
        }
    }

    fn name(path: &Path) -> String {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// The state of the repository there that the scenario must leave as it was.
const STATUS: &str = r#"printf '%s' "$(git status --porcelain | cksum)""#;

/// A value that a worker thread answers and the scenario waits for on the main thread.
type Slot<T> = Arc<Mutex<Option<T>>>;

/// Waits until `slot` holds an answer, then hands it to `then`, `None` when none came in time.
fn when_filled<T: Send + 'static>(slot: Slot<T>, then: impl FnOnce(Option<T>) + 'static) {
    let probe = slot.clone();
    wait_within(
        CONNECT,
        move || probe.lock_ignoring_poison().is_some(),
        move |_| then(slot.lock_ignoring_poison().take()),
    );
}

/// The text of the editor of `path` in `controller`, if one shows it.
fn text_of(controller: &WindowController, path: &Path) -> Option<String> {
    editor_of(controller, path).map(|view| view.string().to_string())
}

/// The checkpoint steps in `remote`'s workspace, which `controller` shows, then `then`.
pub(super) fn run(controller: Retained<WindowController>, remote: Rc<Remote>, then: impl FnOnce() + 'static) {
    let runs = remote.mirror().runs_there();
    if runs != Some(true) {
        check(
            "checkpoints are taken on the server once the user let the workspace run programs there",
            false,
            format!("runs there {runs:?}"),
        );
        return then();
    }
    script(&remote.clone(), STATUS.to_string(), move |status| {
        let Some(status) = status else {
            check("the repository there tells its status", false, "");
            return then();
        };
        // The window holds its folder with links resolved, as `/private/var` of the self-test's home.
        let names = Rc::new(Names::of(
            &remote.base.canonicalize().unwrap_or_else(|_| remote.base.clone()),
        ));
        let mirror = remote.mirror();
        let (a, b) = (names.a.clone(), names.b.clone());
        let queued = remote.store().lane().ask(
            move || {
                mirror.create(&a, Some(A.as_bytes()))?;
                mirror.create(&b, Some(B.as_bytes()))
            },
            |_| {},
        );
        if queued.is_err() {
            return give_up(SCENARIO, "the workspace's queue takes new files for the server");
        }
        let probe = names.clone();
        wait_within(
            CONNECT,
            move || probe.a.is_file() && probe.b.is_file(),
            move |made| {
                check(
                    "two files are made there for the checkpoint",
                    made,
                    names.a.display().to_string(),
                );
                opened(controller, remote, names, Rc::new(status), Box::new(then));
            },
        );
    });
}

/// Both files open, the first with an unsaved change, and the checkpoint before the prompt is taken there.
fn opened(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    names: Rc<Names>,
    status: Rc<String>,
    then: Box<dyn FnOnce()>,
) {
    controller.tabs().open_file(&names.a);
    controller.tabs().open_file(&names.b);
    let (probe, wanted) = (controller.clone(), names.clone());
    wait_within(
        CONNECT,
        move || editor_of(&probe, &wanted.a).is_some() && editor_of(&probe, &wanted.b).is_some(),
        move |shown| {
            let Some(view) = editor_of(&controller, &names.a).filter(|_| shown) else {
                return give_up(SCENARIO, "the files of the checkpoint open in editors");
            };
            type_at(&view, NSRange::new(0, 0), UNSAVED);
            let slot: Slot<Option<Checkpoint>> = Arc::default();
            let put = slot.clone();
            ide_ui_agent::probe::checkpoint_folder(&names.base, &names.thread, move |taken| {
                *put.lock_ignoring_poison() = Some(taken);
            });
            when_filled(slot, move |taken| {
                let Some(checkpoint) = taken.flatten() else {
                    check("a checkpoint is taken on the server before the prompt", false, "");
                    return cleaned(controller, remote, names, status, then);
                };
                let refs = format!(
                    "git for-each-ref --format='%(refname)' refs/ide-checkpoints/{}",
                    names.thread
                );
                script(&remote.clone(), refs, move |found| {
                    check(
                        "a checkpoint is taken on the server before the prompt, its ref in the repository there",
                        found.as_deref() == Some(format!("refs/ide-checkpoints/{}/1", names.thread).as_str()),
                        format!("{found:?}"),
                    );
                    turn(controller, remote, names, status, checkpoint, then);
                });
            });
        },
    );
}

/// The turn changes the second file there and adds a third; its end is recorded.
fn turn(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    names: Rc<Names>,
    status: Rc<String>,
    checkpoint: Checkpoint,
    then: Box<dyn FnOnce()>,
) {
    let body = format!(
        "printf 'agent\\n' >'{}' && printf 'new\\n' >'{}'",
        Names::name(&names.b),
        Names::name(&names.c)
    );
    script(&remote.clone(), body, move |done| {
        remote.sync(Trigger::Git);
        let (probe, wanted) = (controller.clone(), names.clone());
        wait_within(
            CONNECT,
            move || wanted.c.is_file() && text_of(&probe, &wanted.b).as_deref() == Some("agent\n"),
            move |followed| {
                check(
                    "the turn's changes there reach the copy and the open editor",
                    done.is_some() && followed,
                    format!("{:?}", text_of(&controller, &names.b)),
                );
                let slot: Slot<Checkpoint> = Arc::default();
                let put = slot.clone();
                ide_ui_agent::probe::finish_folder_checkpoint(&names.base, checkpoint, move |finished| {
                    *put.lock_ignoring_poison() = Some(finished);
                });
                when_filled(slot, move |finished| match finished {
                    Some(finished) if finished.finished => rewound(controller, remote, names, status, finished, then),
                    other => {
                        check("the end of the turn is recorded there", false, format!("{other:?}"));
                        cleaned(controller, remote, names, status, then);
                    }
                });
            },
        );
    });
}

/// The user types on after the turn; the rewind of the code sets the server, the copy and the editors back.
fn rewound(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    names: Rc<Names>,
    status: Rc<String>,
    finished: Checkpoint,
    then: Box<dyn FnOnce()>,
) {
    if let Some(view) = editor_of(&controller, &names.a) {
        type_at(&view, NSRange::new(0, 0), LATER);
    }
    let slot: Slot<Result<Restore, String>> = Arc::default();
    let put = slot.clone();
    let workspace = controller.handle().id();
    ide_ui_agent::probe::rewind_folder(&names.base, workspace, finished, move |outcome| {
        *put.lock_ignoring_poison() = Some(outcome);
    });
    when_filled(slot, move |outcome| {
        let removed = match &outcome {
            Some(Ok(Restore::Restored(done))) => done.removed.clone(),
            _ => Vec::new(),
        };
        let here_b = std::fs::read_to_string(&names.b).unwrap_or_default();
        check(
            "the rewind runs there and the copy follows before it reports",
            removed == [PathBuf::from(Names::name(&names.c))] && here_b == B && !names.c.exists(),
            format!("{outcome:?}, here {here_b:?}"),
        );
        let (b, c) = (names.b.clone(), names.c.clone());
        there(remote.clone(), b, move |sum_b| {
            there(remote.clone(), c, move |sum_c| {
                check(
                    "the rewind sets the server back: the changed file as before, the added one gone",
                    sum_b.as_deref() == Some(sum_of(B.as_bytes()).as_str()) && sum_c.is_none(),
                    format!("{sum_b:?} {sum_c:?}"),
                );
                buffers(controller, remote, names, status, then);
            });
        });
    });
}

/// The open editors take what the rewind brought back: the clean one the file, the other its unsaved text.
fn buffers(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    names: Rc<Names>,
    status: Rc<String>,
    then: Box<dyn FnOnce()>,
) {
    let unsaved = format!("{UNSAVED}{A}");
    let (probe, wanted, expected) = (controller.clone(), names.clone(), unsaved.clone());
    wait_within(
        CONNECT,
        move || {
            text_of(&probe, &wanted.b).as_deref() == Some(B)
                && text_of(&probe, &wanted.a).as_deref() == Some(expected.as_str())
        },
        move |back| {
            let dirty = editor_of(&controller, &names.a).is_some_and(|view| view.document().is_dirty());
            check(
                "the rewind gives the open editors back the file and the unsaved text of the checkpoint",
                back && dirty,
                format!(
                    "{:?} {:?}, unsaved {dirty}",
                    text_of(&controller, &names.a),
                    text_of(&controller, &names.b)
                ),
            );
            cleaned(controller, remote, names, status, then);
        },
    );
}

/// Saves the unsaved editor, deletes the files there and the checkpoints, and checks the repository there is as before.
fn cleaned(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    names: Rc<Names>,
    status: Rc<String>,
    then: Box<dyn FnOnce()>,
) {
    let view = editor_of(&controller, &names.a).filter(|view| view.document().is_dirty());
    if let Some(view) = &view {
        ide_ui_editor::probe::save_view(view);
    }
    let probe = view.clone();
    wait_within(
        CONNECT,
        move || {
            probe
                .as_ref()
                .is_none_or(|view| !view.document().is_dirty() && !ide_ui_editor::probe::writing(view))
        },
        move |_| {
            let mirror = remote.mirror();
            // The editors of the files the scenario deletes let them go, as the user would answer at the quit.
            for path in [&names.a, &names.b, &names.c] {
                ide_ui_editor::probe::give_up_on(path);
            }
            let doomed = [&names.a, &names.b, &names.c].map(|path| remote.base.join(Names::name(path)));
            let queued = remote.store().lane().ask(
                move || {
                    for path in &doomed {
                        if mirror.holds(path) {
                            let _ = mirror.delete(path);
                        }
                    }
                },
                |_| {},
            );
            if queued.is_err() {
                return give_up(SCENARIO, "the workspace's queue takes the deletions");
            }
            let slot: Slot<Result<usize, String>> = Arc::default();
            let put = slot.clone();
            ide_ui_agent::probe::forget_folder_checkpoints(&names.base, &names.thread, move |deleted| {
                *put.lock_ignoring_poison() = Some(deleted);
            });
            when_filled(slot, move |deleted| {
                let probe = names.clone();
                wait_within(
                    CONNECT,
                    move || !probe.a.exists() && !probe.b.exists() && !probe.c.exists(),
                    move |_| left_as_found(remote, &names, &status, deleted, then),
                );
            });
        },
    );
}

/// The repository there has no checkpoint, no scratch index and the status it had.
fn left_as_found(
    remote: Rc<Remote>,
    names: &Names,
    status: &str,
    deleted: Option<Result<usize, String>>,
    then: Box<dyn FnOnce()>,
) {
    let body = format!(
        r#"printf '%s %s %s' "$(git for-each-ref refs/ide-checkpoints/{} | wc -l | tr -d ' ')" "$(ls -a "$(git rev-parse --git-dir)" | grep -c '^ide-checkpoint-index')" "$(git status --porcelain | cksum)""#,
        names.thread
    );
    let expected = format!("0 0 {status}");
    script(&remote.clone(), body, move |found| {
        check(
            "the checkpoints, their scratch indexes and the files are gone there, the status as before",
            found.as_deref() == Some(expected.as_str()) && matches!(deleted, Some(Ok(2))),
            format!("{found:?}, wanted {expected:?}, deleted {deleted:?}"),
        );
        then();
    });
}
