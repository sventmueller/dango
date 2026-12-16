//! The `editor-extras` scenario, in a folder the user does not trust: change marks against the last commit read
//! without git, their popover and its revert as one undo step, the marks following a new commit; whitespace,
//! indentation and what a save tidies in `whitespace`; marks against the index in a trusted folder in `staged`.

mod staged;
mod whitespace;

use std::path::{Path, PathBuf};

use ide_git::CommitOptions;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSAlertSecondButtonReturn;
use splat_i18n::t;

use super::helpers::{self, wait_until};
use super::{check, give_up, give_up_saying, snapshot};
use crate::editor::{self, ChangeMark as Mark, EditorTextView};
use crate::util::main_soon;
use crate::window::{self, WindowController};

const SCENARIO: &str = "editor-extras";
const PROJECT: &str = "extras-project";

const LIB: &str = "src/lib.rs";
const LIB_TEXT: &str = "pub fn one() -> u32 {\n    1\n}\n\npub fn two() -> u32 {\n    2\n}\n\n\
                        pub(crate) fn three() -> u32 {\n    3\n}\n";
const EDITED: &str = "pub fn one() -> u32 {\n    10\n}\n\npub fn two() -> u32 {\n    2\n    // note\t  \n}\n\n\
                      pub(crate) fn three() -> u32 {\n}\n";
const CONFIG: &str = "root = true\n\n[*.py]\nindent_style = space\nindent_size = 3\n\n[notes.txt]\n\
                      trim_trailing_whitespace = true\ninsert_final_newline = true\ncharset = utf-8-bom\n\n\
                      [fresh.txt]\nend_of_line = crlf\n";

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn project_window() -> Option<Retained<WindowController>> {
    window::for_project(&root())
}

fn view(file: &str) -> Option<Retained<EditorTextView>> {
    editor::editor_for(&*project_window()?, &root().join(file))
}

fn text_of(file: &str) -> String {
    view(file).map(|v| v.document().text().to_string()).unwrap_or_default()
}

fn picture(name: &str) {
    if let Some(window) = project_window().and_then(|c| c.window()) {
        snapshot(&window, name);
    }
}

fn marks(file: &str) -> Option<editor::ChangesSeen> {
    view(file).map(|v| editor::changes_seen(&v))
}

fn describe(seen: Option<&editor::ChangesSeen>) -> String {
    seen.map_or_else(
        || "no editor".into(),
        |s| format!("head {}, {:?}, popover {:?}", s.head, s.hunks, s.popover),
    )
}

/// A repository with one commit of every file, made with git as a fixture; the app itself reads it without git.
fn make_repository(folder: &Path) -> Result<(), String> {
    let git = super::git::fixture_git()?;
    std::fs::create_dir_all(folder.join("src")).map_err(|e| e.to_string())?;
    let repo = git.init(folder, ide_git::Policy::Trusted).map_err(|e| e.to_string())?;
    let config = repo.git_dir().join("config");
    let mut content = std::fs::read_to_string(&config).map_err(|e| e.to_string())?;
    content.push_str("[user]\n\tname = Selftest\n\temail = selftest@example.invalid\n");
    std::fs::write(&config, content).map_err(|e| e.to_string())?;
    for (path, text) in [
        (LIB, LIB_TEXT),
        (".editorconfig", CONFIG),
        (
            "tabs.go",
            "package main\n\nfunc main() {\n\tif true {\n\t\tprintln()\n\t}\n}\n",
        ),
        ("two.yaml", "a:\n  b:\n    c: 1\n  d: 2\n"),
        ("script.py", "def main():\n\tif True:\n\t\tpass\n"),
        ("notes.txt", "line one\n"),
        ("fresh.txt", ""),
    ] {
        std::fs::write(folder.join(path), text).map_err(|e| e.to_string())?;
    }
    repo.stage_all().map_err(|e| e.to_string())?;
    repo.commit("First state", CommitOptions::default())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn commit_again(folder: &Path) -> Result<(), String> {
    let git = super::git::fixture_git()?;
    let repo = git
        .discover(folder, ide_git::Policy::Trusted)
        .map_err(|e| e.to_string())?;
    repo.stage_all().map_err(|e| e.to_string())?;
    repo.commit("Second state", CommitOptions::default())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub(crate) fn run() {
    let folder = helpers::folder(PROJECT);
    std::thread::spawn(move || {
        let made = make_repository(&folder);
        main_soon(move || match made {
            Ok(()) => open(folder),
            Err(error) => {
                give_up_saying(SCENARIO, "a test repository is made", error);
            }
        });
    });
}

fn open(folder: PathBuf) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    crate::app::open_project(&crate::context::app(), mtm, folder);
    helpers::wait_for_window(&root(), |_| opened());
}

/// Goes on once the folder's window opened, which it does after the server listed it.
fn opened() {
    let Some(controller) = project_window() else {
        return give_up_saying(
            SCENARIO,
            "the folder opens in a window",
            format!("{:?}", window::open_projects(&crate::context::app())),
        );
    };
    let untrusted = !crate::project::is_trusted(&root());
    if let Some(window) = controller.window()
        && let Some(sheet) = window.attachedSheet()
    {
        window.endSheet_returnCode(&sheet, NSAlertSecondButtonReturn);
    }
    controller.open_file(&root().join(LIB));
    wait_until(
        || marks(LIB).is_some_and(|m| m.head),
        move |ok| unchanged(ok, untrusted),
    );
}

fn unchanged(ok: bool, untrusted: bool) {
    let seen = marks(LIB);
    check(
        "in a folder opened without trust the last commit is read and an unchanged file has no marks",
        ok && untrusted && seen.as_ref().is_some_and(|s| s.hunks.is_empty()),
        format!("untrusted {untrusted}, {}", describe(seen.as_ref())),
    );
    let Some(view) = view(LIB) else {
        return give_up(SCENARIO, "the editor is open");
    };
    let at = |needle: &str| LIB_TEXT.find(needle).unwrap_or(0);
    let one = at("    1\n");
    let two = at("    2\n") + "    2\n".len();
    let three = at("    3\n");
    ide_ui_lsp::apply_text_edits(
        &*view,
        vec![
            (one..one + 5, "    10".into()),
            (two..two, "    // note\t  \n".into()),
            (three..three + 6, String::new()),
        ],
    );
    wait_until(
        || {
            marks(LIB).is_some_and(|m| {
                m.hunks
                    == [
                        (Mark::Modified, 1..2),
                        (Mark::Added, 6..7),
                        (Mark::RemovedAbove, 10..10),
                    ]
            })
        },
        marked,
    );
}

fn marked(ok: bool) {
    check(
        "a changed, an added and a removed line are marked after typing pauses",
        ok && text_of(LIB) == EDITED,
        describe(marks(LIB).as_ref()),
    );
    picture("extras-marks");
    let clicked = view(LIB).is_some_and(|v| editor::click_change(&v, 1));
    wait_until(
        || marks(LIB).is_some_and(|m| m.popover.is_some()),
        move |_| popover(clicked),
    );
}

fn popover(clicked: bool) {
    let seen = marks(LIB);
    check(
        "a click on a mark shows the committed lines",
        clicked && seen.as_ref().is_some_and(|s| s.popover.as_deref() == Some("    1\n")),
        describe(seen.as_ref()),
    );
    let Some(view) = view(LIB) else {
        return give_up(SCENARIO, "the editor is open");
    };
    let parts = editor::change_popover(&view);
    if let Some((window, _)) = &parts {
        snapshot(window, "extras-popover");
    }
    let button = parts.map(|(_, button)| button);
    check(
        "the popover offers to revert",
        button
            .as_ref()
            .is_some_and(|b| b.title().to_string() == t("Zurücksetzen")),
        format!("{:?}", button.as_ref().map(|b| b.title().to_string())),
    );
    if let Some(button) = button {
        // SAFETY: A click without a sender, which sends the button's action to its target as the mouse would.
        unsafe { button.performClick(None) };
    }
    let reverted = EDITED.replacen("    10\n", "    1\n", 1);
    wait_until(
        move || text_of(LIB) == reverted && marks(LIB).is_some_and(|m| m.hunks.len() == 2 && m.popover.is_none()),
        reverted_hunk,
    );
}

fn reverted_hunk(ok: bool) {
    check(
        "revert puts the committed lines back and their mark goes",
        ok,
        format!("{:?} / {}", text_of(LIB), describe(marks(LIB).as_ref())),
    );
    let Some(view) = view(LIB) else {
        return give_up(SCENARIO, "the editor is open");
    };
    let undone = view.undoManager().map(|undo| {
        undo.undo();
        let undone = view.document().text().to_string();
        undo.redo();
        undone
    });
    check(
        "one undo takes the revert back",
        undone.as_deref() == Some(EDITED),
        format!("{undone:?}"),
    );
    whitespace::whitespace(&view);
}

fn save_and_commit() {
    let Some(view) = view(LIB) else {
        return give_up(SCENARIO, "the editor is open");
    };
    editor::save_view(&view);
    let folder = root();
    std::thread::spawn(move || {
        let committed = commit_again(&folder);
        main_soon(move || match committed {
            Ok(()) => wait_until(
                || marks(LIB).is_some_and(|m| m.head && m.hunks.is_empty()),
                committed_marks,
            ),
            Err(error) => {
                give_up_saying(SCENARIO, "the change is committed", error);
            }
        });
    });
}

fn committed_marks(ok: bool) {
    check(
        "a new commit seen by the watcher becomes the marks' base",
        ok,
        describe(marks(LIB).as_ref()),
    );
    let Some(controller) = project_window() else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    for file in ["tabs.go", "two.yaml", "script.py"] {
        controller.open_file(&root().join(file));
    }
    wait_until(
        || {
            ["tabs.go", "two.yaml", "script.py"]
                .iter()
                .all(|file| view(file).is_some())
        },
        |_| whitespace::indentation(),
    );
}
