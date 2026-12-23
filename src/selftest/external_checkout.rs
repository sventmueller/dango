//! The `external-checkout` scenario (E231, E24): another program checks out a branch that changes 500 files of the
//! open folder while 20 of them are open, 3 with unsaved text, all in a folder the file list never showed open. No
//! main thread step of the switch reaches 50 ms; the 17 editors without unsaved text show the new content, the 3
//! others keep the user's text with the bar about the change on disk, and none of their text reaches the disk.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_ui_common::util::stall;
use objc2::rc::Retained;
use objc2_foundation::NSRange;
use splat_i18n::tf;

use super::helpers::{self, text_of, type_at, wait_within, window_of};
use super::snappy::{measure, measured_within};
use super::{check, finish, give_up, give_up_saying, snapshot};
use crate::editor::{self, EditorTextView};

const SCENARIO: &str = "external-checkout";
const PROJECT: &str = "external-checkout-project";
const FILES: usize = 500;
const OPEN: usize = 20;
const UNSAVED: usize = 3;
const TYPED: &str = "mine ";
const BRANCH: &str = "other";
/// How long the checkout and the editors following it may take on a busy Mac.
const SWITCHED: Duration = Duration::from_secs(60);
/// How long what follows a checkout besides the editors, such as the Git panel and the file list, may go on after
/// the last editor took its change; the measured part ends after it.
const SETTLE: Duration = Duration::from_secs(2);

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn relative(n: usize) -> String {
    format!("src/notes/note{n:03}.txt")
}

fn on_main(n: usize) -> String {
    format!("note {n}\nas on main\n")
}

fn on_branch(n: usize) -> String {
    format!("note {n}\nas on the other branch\nwith one line more\n")
}

/// Runs git in `dir` without the user's configuration.
fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("/usr/bin/git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Selftest")
        .env("GIT_AUTHOR_EMAIL", "selftest@example.invalid")
        .env("GIT_COMMITTER_NAME", "Selftest")
        .env("GIT_COMMITTER_EMAIL", "selftest@example.invalid")
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn write_all(dir: &Path, text: fn(usize) -> String) -> Result<(), String> {
    (0..FILES).try_for_each(|n| std::fs::write(dir.join(relative(n)), text(n)).map_err(|e| e.to_string()))
}

/// A repository whose `main` and `other` differ in all 500 files, with `main` checked out.
fn make(dir: &Path) -> Result<(), String> {
    git(dir, &["init", "--quiet", "--initial-branch=main"])?;
    git(dir, &["add", "--all"])?;
    git(dir, &["commit", "--quiet", "-m", "Notes as on main"])?;
    git(dir, &["checkout", "--quiet", "-b", BRANCH])?;
    write_all(dir, on_branch)?;
    git(dir, &["commit", "--quiet", "-am", "Notes as on the other branch"])?;
    git(dir, &["checkout", "--quiet", "main"])?;
    Ok(())
}

fn path(n: usize) -> PathBuf {
    root().join(relative(n))
}

fn open(n: usize) -> Option<Retained<EditorTextView>> {
    editor::editor_for(&*window_of(&root())?, &path(n))
}

pub(crate) fn run() {
    let texts: Vec<(String, String)> = (0..FILES).map(|n| (relative(n), on_main(n))).collect();
    let files: Vec<(&str, &str)> = texts.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let made = helpers::make_project(PROJECT, &files)
        .map_err(|e| e.to_string())
        .and_then(|dir| make(&dir));
    if let Err(error) = made {
        return give_up_saying(SCENARIO, "the repository with two branches is made", error);
    }
    let root = helpers::open_trusted(&root());
    helpers::wait_for_window(&root, |controller| {
        let Some(controller) = controller else {
            return give_up(SCENARIO, "the scenario's folder opens in a window");
        };
        for n in 0..OPEN {
            controller.tabs().open_file(&path(n));
        }
        helpers::wait_until(|| (0..OPEN).all(|n| open(n).is_some()), opened);
    });
}

fn opened(all: bool) {
    if !all {
        return give_up(SCENARIO, "the 20 files open in editors");
    }
    for n in 0..UNSAVED {
        if let Some(view) = open(n) {
            type_at(&view, NSRange::new(0, 0), TYPED);
        }
    }
    // The watcher reports only what changes once it runs, so a clean file is changed until its editor follows.
    let probe = path(UNSAVED);
    let changed = format!("{}probe\n", on_main(UNSAVED));
    let shows = |text: &str| open(UNSAVED).is_some_and(|view| text_of(&view) == text);
    helpers::wait_until(
        move || {
            let _ = std::fs::write(&probe, &changed);
            shows(changed.as_str())
        },
        move |_| {
            let _ = std::fs::write(path(UNSAVED), on_main(UNSAVED));
            helpers::wait_until(move || shows(on_main(UNSAVED).as_str()), |_| check_out());
        },
    );
}

/// Checks out the other branch on a thread of its own, as a program outside the app does.
fn check_out() {
    let result: Arc<Mutex<Option<Result<String, String>>>> = Arc::default();
    let theirs = Arc::clone(&result);
    measure();
    let started = ide_core::thread::detach("self-test checkout", move || {
        let done = git(&root(), &["checkout", "--quiet", BRANCH]);
        *theirs.lock_ignoring_poison() = Some(done);
    });
    if started.is_err() {
        return give_up(SCENARIO, "a thread for git starts");
    }
    let polled = Arc::clone(&result);
    wait_within(
        SWITCHED,
        move || polled.lock_ignoring_poison().is_some() && followed(),
        // The stall measurement covers a set span of the work after the checkout, which ends in no state of its own.
        move |_| helpers::after(SETTLE, move || switched(&result)),
    );
}

/// Whether every clean editor shows the other branch and every editor with unsaved text has the bar.
fn followed() -> bool {
    (UNSAVED..OPEN).all(|n| open(n).is_some_and(|view| text_of(&view) == on_branch(n)))
        && (0..UNSAVED).all(|n| open(n).is_some_and(|view| ide_ui_editor::probe::conflict_bar(&view).is_some()))
}

fn switched(result: &Mutex<Option<Result<String, String>>>) {
    let outcome = result.lock_ignoring_poison().clone();
    check(
        "git checks out the other branch beside the app",
        matches!(outcome, Some(Ok(_))),
        format!("{outcome:?}"),
    );
    measured_within(
        "a checkout that changes 500 files under 20 open editors holds up no main thread step of 50 ms",
        "from the checkout until its changes settled",
        stall::STALL,
    );
    let stale: Vec<usize> = (UNSAVED..OPEN)
        .filter(|n| open(*n).is_none_or(|view| text_of(&view) != on_branch(*n) || view.document().is_dirty()))
        .collect();
    check(
        "the 17 editors without unsaved text show the files as the other branch has them",
        stale.is_empty(),
        format!("stale: {stale:?}"),
    );
    unsaved_kept();
}

fn unsaved_kept() {
    let mut wrong = vec![];
    for n in 0..UNSAVED {
        let Some(view) = open(n) else {
            wrong.push(format!("{n}: no editor"));
            continue;
        };
        let name = format!("note{n:03}.txt");
        let bar = ide_ui_editor::probe::conflict_bar(&view).map(|(message, _)| message);
        let expected = tf("„{}“ wurde außerhalb geändert.", &[&name]).to_string();
        let kept = text_of(&view) == format!("{TYPED}{}", on_main(n)) && view.document().is_dirty();
        if !kept || bar.as_deref() != Some(expected.as_str()) {
            wrong.push(format!("{n}: {:?}, bar {bar:?}", text_of(&view)));
        }
    }
    check(
        "the 3 editors with unsaved text keep the user's text and show that the file changed on disk",
        wrong.is_empty(),
        wrong.join("; "),
    );
    if let Some(window) = open(0).and_then(|view| view.window()) {
        snapshot(&window, "external-checkout-bar");
    }
    let on_disk: Vec<usize> = (0..UNSAVED)
        .filter(|n| std::fs::read_to_string(path(*n)).ok() != Some(on_branch(*n)))
        .collect();
    let status = git(&root(), &["status", "--porcelain", "--untracked-files=no"]);
    check(
        "no unsaved text reaches the disk: the files are the branch's and git sees no change",
        on_disk.is_empty() && status.as_deref() == Ok(""),
        format!("changed on disk: {on_disk:?}, git status {status:?}"),
    );
    // Quitting asks about the unsaved text, which goes: the run ends with the branch's files as they are.
    helpers::answer_alert_when_shown(None, objc2_app_kit::NSAlertSecondButtonReturn);
    finish(SCENARIO);
}
