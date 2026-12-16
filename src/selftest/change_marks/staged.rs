//! The marks against the index of the `editor-extras` scenario (E365), in a second folder the user trusts: a staged
//! and an unstaged change in one file are marked in two tones, the staged mark's popover offers to unstage, the
//! unstaged one's to revert and to stage, and staging from the popover moves the mark to the staged tone.

use std::path::{Path, PathBuf};

use ide_git::CommitOptions;
use objc2::rc::Retained;
use splat_i18n::t;

use super::{LIB, LIB_TEXT, SCENARIO};
use crate::editor::{self, ChangeMark as Mark, EditorTextView};
use crate::selftest::helpers::{self, wait_until};
use crate::selftest::{check, finish, give_up, give_up_saying, snapshot};
use crate::util::main_soon;

const PROJECT: &str = "extras-index-project";
/// The first function's line, changed and staged.
const STAGED_LINE: usize = 1;
/// The third function's line, changed after the staging.
const UNSTAGED_LINE: usize = 9;

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn view() -> Option<Retained<EditorTextView>> {
    editor::editor_for(&*helpers::window_of(&root())?, &root().join(LIB))
}

fn marks() -> Option<editor::ChangesSeen> {
    view().map(|v| editor::changes_seen(&v))
}

fn describe() -> String {
    marks().map_or_else(
        || "no editor".into(),
        |s| {
            format!(
                "index {}, unstaged {:?}, staged {:?}, popover {:?}",
                s.index, s.hunks, s.staged, s.popover
            )
        },
    )
}

/// One commit of the library, then its first function changed and staged and its third changed after that.
fn make_repository(folder: &Path) -> Result<(), String> {
    let git = crate::selftest::git::fixture_git()?;
    std::fs::create_dir_all(folder.join("src")).map_err(|e| e.to_string())?;
    let repo = git.init(folder, ide_git::Policy::Trusted).map_err(|e| e.to_string())?;
    let config = repo.git_dir().join("config");
    let mut content = std::fs::read_to_string(&config).map_err(|e| e.to_string())?;
    content.push_str("[user]\n\tname = Selftest\n\temail = selftest@example.invalid\n");
    std::fs::write(&config, content).map_err(|e| e.to_string())?;
    let lib = folder.join(LIB);
    std::fs::write(&lib, LIB_TEXT).map_err(|e| e.to_string())?;
    repo.stage_all().map_err(|e| e.to_string())?;
    repo.commit("First state", CommitOptions::default())
        .map_err(|e| e.to_string())?;
    let staged = LIB_TEXT.replacen("    1\n", "    10\n", 1);
    std::fs::write(&lib, &staged).map_err(|e| e.to_string())?;
    repo.stage(&[LIB]).map_err(|e| e.to_string())?;
    std::fs::write(&lib, staged.replacen("    3\n", "    30\n", 1)).map_err(|e| e.to_string())
}

pub(super) fn start() {
    let folder = helpers::folder(PROJECT);
    std::thread::spawn(move || {
        let made = make_repository(&folder);
        main_soon(move || match made {
            Ok(()) => open(&folder),
            Err(error) => {
                give_up_saying(SCENARIO, "a repository with a staged change is made", error);
            }
        });
    });
}

fn open(folder: &Path) {
    let root = helpers::open_trusted(folder);
    helpers::wait_for_editor(&root.clone(), &root.join(LIB), |view| {
        if view.is_none() {
            return give_up(SCENARIO, "the library opens in the trusted folder");
        }
        wait_until(
            || {
                marks().is_some_and(|m| {
                    m.index
                        && m.staged == [(Mark::Modified, STAGED_LINE..STAGED_LINE + 1)]
                        && m.hunks == [(Mark::Modified, UNSTAGED_LINE..UNSTAGED_LINE + 1)]
                })
            },
            two_tones,
        );
    });
}

fn two_tones(ok: bool) {
    check(
        "in a trusted folder a staged and an unstaged change are marked apart, against the index",
        ok,
        describe(),
    );
    if let Some(window) = helpers::window_of(&root()).and_then(|c| c.window()) {
        helpers::wait_drawn(&window.clone(), move || {
            snapshot(&window, "editor-staged-marks");
            staged_popover();
        });
    }
}

/// The titles of the popover's buttons, once it shows.
fn buttons(view: &EditorTextView) -> Vec<String> {
    editor::change_buttons(view)
        .map(|(_, buttons)| buttons.iter().map(|b| b.title().to_string()).collect())
        .unwrap_or_default()
}

fn staged_popover() {
    let clicked = view().is_some_and(|v| editor::click_change(&v, STAGED_LINE));
    wait_until(
        || view().is_some_and(|v| !buttons(&v).is_empty()),
        move |ok| {
            let titles = view().map(|v| buttons(&v)).unwrap_or_default();
            check(
                "the popover of a staged mark offers to unstage it",
                ok && clicked && titles == [t("Abschnitt zurücknehmen")],
                format!("{titles:?} / {}", describe()),
            );
            unstaged_popover();
        },
    );
}

fn unstaged_popover() {
    let clicked = view().is_some_and(|v| editor::click_change(&v, UNSTAGED_LINE));
    wait_until(
        || marks().is_some_and(|m| m.popover.as_deref() == Some("    3\n")),
        move |ok| {
            let Some(view) = view() else {
                return give_up(SCENARIO, "the library's editor is open");
            };
            let titles = buttons(&view);
            check(
                "the popover of an unstaged mark offers to revert it to the index and to stage it",
                ok && clicked && titles == [t("Zurücksetzen"), t("Abschnitt vormerken")],
                format!("{titles:?} / {}", describe()),
            );
            let Some((window, buttons)) = editor::change_buttons(&view) else {
                return give_up(SCENARIO, "the popover shows");
            };
            helpers::wait_drawn(&window.clone(), move || {
                snapshot(&window, "editor-change-popover");
                stage(buttons);
            });
        },
    );
}

fn stage(buttons: Vec<Retained<objc2_app_kit::NSButton>>) {
    let Some(button) = buttons
        .into_iter()
        .find(|b| b.title().to_string() == t("Abschnitt vormerken"))
    else {
        return give_up(SCENARIO, "the popover offers to stage");
    };
    // SAFETY: A click without a sender, which sends the button's action to its target as the mouse would.
    unsafe { button.performClick(None) };
    wait_until(
        || marks().is_some_and(|m| m.hunks.is_empty() && m.staged.len() == 2),
        |ok| {
            check(
                "staging from the popover moves the hunk to the staged marks",
                ok,
                describe(),
            );
            finish(SCENARIO);
        },
    );
}
