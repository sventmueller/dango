//! The `user-flow` scenario (E237): a user's way through a small cargo project under the real rust-analyzer. The
//! repository opens with a type error in its work, Go ▸ Next Problem jumps to it, typing fixes it and saving clears
//! it, Debug ▸ Run All Tests runs the tests in the Tests panel, which pass, and the Git panel stages and commits the
//! file; git then finds the fix in HEAD and nothing left to commit. Without rust-analyzer it reports itself skipped.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_git::{CommitOptions, Policy, StatusOptions};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::NSApplication;
use objc2_foundation::NSRange;

use super::git::{append, fixture_git, write};
use super::{check, finish, give_up, give_up_saying, helpers, skip, snapshot};
use crate::editor::{self, EditorTextView};
use crate::util::main_soon;
use crate::window::{self, Panel, WindowController};
use ide_ui_git::selftest as git_panel;

const SCENARIO: &str = "user-flow";
const PROJECT: &str = "user-flow-project";
/// The longest rust-analyzer may take to start, to index the project or to answer after an edit.
const WAIT: Duration = Duration::from_secs(180);
/// The longest `cargo test` may take to build and run, beside rust-analyzer's own build.
const RUN: Duration = Duration::from_secs(180);
/// The longest a step of the Git panel may take.
const GIT: Duration = Duration::from_secs(60);
/// Below the runner's limit in `scenarios.rs`, so that the report is written when every wait runs to its bound.
const BUDGET: Duration = Duration::from_secs(540);

static END: helpers::Deadline = helpers::Deadline::new();

const LIB: &str = "src/lib.rs";
const MANIFEST: &str = "[package]\nname = \"flow\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
const IGNORED: &str = "/target\nCargo.lock\n";
const COMMITTED: &str = "pub fn double(n: u32) -> u32 {\n    n + n\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn doubles() {\n        assert_eq!(super::double(21), 42);\n    }\n}\n";
const BROKEN: &str = "pub fn double(n: u32) -> u32 {\n    let doubled: u32 = \"n * 2\";\n    doubled\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn doubles() {\n        assert_eq!(super::double(21), 42);\n    }\n}\n";
const WRONG: &str = "\"n * 2\"";
const RIGHT: &str = "n * 2";
const TEST: &str = "doubles";
const MESSAGE: &str = "Double by multiplying";
const USER: &str = "[user]\n\tname = Selftest\n\temail = selftest@example.invalid\n";

fn fixed() -> String {
    BROKEN.replacen(WRONG, RIGHT, 1)
}

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn controller() -> Option<Retained<WindowController>> {
    window::for_project(&root())
}

fn view() -> Option<Retained<EditorTextView>> {
    editor::editor_for(&*controller()?, &root().join(LIB))
}

fn marks() -> Vec<(std::ops::Range<usize>, String)> {
    view().map(|v| ide_ui_lsp::marks_of(&*v)).unwrap_or_default()
}

fn has_error() -> bool {
    marks().iter().any(|(_, m)| m.contains("E0308"))
}

fn picture(name: &str) {
    if let Some(window) = controller().and_then(|c| c.window()) {
        snapshot(&window, name);
    }
}

/// Sends `action` to `target` as its menu item without a target does.
fn send(mtm: MainThreadMarker, target: &AnyObject, action: Sel) {
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: The target answers the action, which takes a sender or none.
    unsafe { app.sendAction_to_from(action, Some(target), None) };
}

/// Calls `then` with whether `ready` held and how long it waited, as soon as it does or once `within` or the
/// scenario's budget passed.
fn poll(within: Duration, ready: impl Fn() -> bool + 'static, then: impl FnOnce(bool, String) + 'static) {
    END.poll(within, ready, move |ok, took| {
        then(ok, format!("waited {:.1} s", took.as_secs_f64()));
    });
}

pub(crate) fn run() {
    END.start(BUDGET);
    let folder = helpers::folder(PROJECT);
    std::thread::spawn(move || {
        let made = make_repository(&folder);
        main_soon(move || match made {
            Ok(()) => open(&folder),
            Err(error) => {
                give_up_saying(SCENARIO, "the project's repository is made", error);
            }
        });
    });
}

/// A cargo library whose function and test are committed, then changed in the working tree into a type error.
fn make_repository(folder: &Path) -> Result<(), String> {
    let git = fixture_git()?;
    std::fs::create_dir_all(folder.join("src")).map_err(|e| e.to_string())?;
    let repo = git.init(folder, Policy::Trusted).map_err(|e| e.to_string())?;
    append(&repo.git_dir().join("config"), USER)?;
    write(folder, "Cargo.toml", MANIFEST)?;
    write(folder, ".gitignore", IGNORED)?;
    write(folder, LIB, COMMITTED)?;
    repo.stage_all().map_err(|e| e.to_string())?;
    repo.commit("Start", CommitOptions::default())
        .map_err(|e| e.to_string())?;
    write(folder, LIB, BROKEN)
}

fn open(folder: &Path) {
    let root = helpers::open_trusted(folder);
    helpers::wait_for_window(&root.clone(), move |controller| {
        let Some(controller) = controller else {
            return give_up_saying(SCENARIO, "the repository opens in a window", root.display().to_string());
        };
        controller.open_file(&root.join(LIB));
        poll(
            WAIT,
            // An editor gets its server's slot a moment after it opens, later under coverage.
            || {
                view().is_some_and(|v| match ide_ui_lsp::server_running(&*v) {
                    Ok(running) => running,
                    Err(why) => why != "no server for the document",
                })
            },
            started,
        );
    });
}

fn started(_: bool, waited: String) {
    let Some(view) = view() else {
        return give_up(SCENARIO, "lib.rs opens in an editor");
    };
    match ide_ui_lsp::server_running(&*view) {
        Err(why) if why == "missing" => skip(
            SCENARIO,
            "rust-analyzer is there",
            "no rust-analyzer through rustup, on PATH or in the tools",
        ),
        Ok(true) => {
            check("rust-analyzer starts for the trusted repository", true, waited);
            poll(WAIT, has_error, diagnosed);
        }
        other => give_up_saying(
            SCENARIO,
            "rust-analyzer starts for the trusted repository",
            format!("{waited}: {other:?}"),
        ),
    }
}

/// Go ▸ Next Problem from the file's start puts the cursor on the type error.
fn diagnosed(ok: bool, waited: String) {
    check(
        "rust-analyzer reports the type error",
        ok,
        format!("{waited}: {:?}", marks()),
    );
    let Some(view) = view().filter(|_| ok) else {
        return give_up(SCENARIO, "rust-analyzer reports the type error");
    };
    view.setSelectedRange(NSRange::new(0, 0));
    send(view.mtm(), &view, sel!(ideNextProblem:));
    let cursor = view.selectedRange().location;
    let text = helpers::text_of(&view);
    let wrong = text.find(WRONG).map(|at| helpers::utf16_len(&text[..at]));
    let marks = marks();
    let landed = Some(cursor) == wrong
        && marks
            .iter()
            .any(|(range, m)| range.start == cursor && m.contains("E0308"));
    check(
        "Next Problem puts the cursor on the type error",
        landed,
        format!("cursor {cursor}, error at {wrong:?}: {marks:?}"),
    );
    picture("user-flow-problem");
    if !landed {
        return give_up(SCENARIO, "Next Problem puts the cursor on the type error");
    }
    ide_ui_lsp::dismiss_hover(&*view);
    helpers::type_at(&view, NSRange::new(cursor, helpers::utf16_len(WRONG)), RIGHT);
    send(view.mtm(), &view, sel!(ideSave:));
    poll(
        WAIT,
        || std::fs::read_to_string(root().join(LIB)).is_ok_and(|disk| disk == fixed()) && !has_error(),
        fixed_and_saved,
    );
}

fn fixed_and_saved(ok: bool, waited: String) {
    let shown = view().map(|v| helpers::text_of(&v)).unwrap_or_default();
    check(
        "typing the fix and saving writes the file and clears the error",
        ok && shown == fixed(),
        format!("{waited}: {:?}", marks()),
    );
    let Some(controller) = controller().filter(|_| ok) else {
        return give_up(SCENARIO, "typing the fix and saving clears the error");
    };
    send(controller.mtm(), controller.as_ref(), sel!(ideTestRunAll:));
    poll(RUN, || test_state() == Some(ide_test::State::Passed), tested);
}

fn test_rows() -> Vec<(usize, String, ide_test::State)> {
    controller()
        .and_then(|c| crate::tests_panel::panel_of(&c))
        .map(|p| p.shown())
        .unwrap_or_default()
}

fn test_state() -> Option<ide_test::State> {
    test_rows()
        .into_iter()
        .find(|(_, label, _)| label == TEST)
        .map(|(_, _, state)| state)
}

fn tested(ok: bool, waited: String) {
    check(
        "Run All Tests runs the test in the Tests panel and it passes",
        ok,
        format!("{waited}: {:?}", test_rows()),
    );
    picture("user-flow-tests");
    let Some(controller) = controller() else {
        return give_up(SCENARIO, "the repository's window is open");
    };
    controller.sidebar().activate_panel(Panel::Git);
    poll(
        GIT,
        || seen().is_some_and(|s| s.changes.iter().any(|p| p == Path::new(LIB))),
        listed,
    );
}

fn seen() -> Option<git_panel::Seen> {
    git_panel::seen(&*controller()?)
}

fn listed(ok: bool, waited: String) {
    check(
        "the Git panel lists the fixed file among the changes",
        ok,
        format!("{waited}: {:?}", seen().map(|s| s.changes)),
    );
    let Some(controller) = controller().filter(|_| ok) else {
        return give_up(SCENARIO, "the Git panel lists the fixed file");
    };
    git_panel::stage(&*controller, Path::new(LIB));
    poll(
        GIT,
        || seen().is_some_and(|s| s.staged.iter().any(|p| p == Path::new(LIB)) && s.changes.is_empty()),
        staged,
    );
}

fn staged(ok: bool, waited: String) {
    check(
        "staging moves the file to the staged section",
        ok,
        format!("{waited}: {:?}", seen().map(|s| (s.staged, s.changes))),
    );
    let Some(controller) = controller().filter(|_| ok) else {
        return give_up(SCENARIO, "staging moves the file to the staged section");
    };
    git_panel::commit(&*controller, MESSAGE);
    poll(
        GIT,
        || {
            seen().is_some_and(|s| {
                !s.busy && s.staged.is_empty() && s.top.as_ref().is_some_and(|(subject, _)| subject == MESSAGE)
            })
        },
        committed,
    );
}

fn committed(ok: bool, waited: String) {
    check(
        "committing in the Git panel puts the commit at the top of the history",
        ok,
        format!("{waited}: {:?}", seen().map(|s| (s.top, s.staged, s.problem))),
    );
    picture("user-flow-committed");
    let folder = root();
    std::thread::spawn(move || {
        let found = in_git(&folder);
        main_soon(move || verified(found));
    });
}

/// What lib.rs holds in HEAD, HEAD's subject and the paths git status lists.
fn in_git(root: &Path) -> Result<(String, String, Vec<String>), String> {
    let git = fixture_git()?;
    let head = git
        .head_file(&root.join(LIB), Policy::Trusted)
        .map_err(|e| e.to_string())?
        .map(|(_, blob)| String::from_utf8_lossy(&blob).into_owned())
        .unwrap_or_default();
    let repo = git.discover(root, Policy::Trusted).map_err(|e| e.to_string())?;
    let subject = repo
        .log(1)
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
        .map(|c| c.subject)
        .unwrap_or_default();
    let status = repo.status(StatusOptions::default()).map_err(|e| e.to_string())?;
    let open = status.entries.iter().map(|e| format!("{e:?}")).collect();
    Ok((head, subject, open))
}

fn verified(found: Result<(String, String, Vec<String>), String>) {
    match found {
        Ok((head, subject, open)) => check(
            "git finds the fix in HEAD and nothing left to commit",
            head == fixed() && subject == MESSAGE && open.is_empty(),
            format!("{subject:?}, open {open:?}, HEAD's lib.rs {head:?}"),
        ),
        Err(error) => check("git finds the fix in HEAD and nothing left to commit", false, error),
    }
    finish(SCENARIO);
}
