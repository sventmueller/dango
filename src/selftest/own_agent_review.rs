//! The turn review of the `own-agent` scenario (E356): after the turn that edited `src/lib.rs` the AI tab shows how
//! many files it changed; the review opens as a sheet, takes back the unticked part of the file and brings it back.

use std::path::{Path, PathBuf};

use super::agent::{controller_of, picture, tab_of};
use super::{check, give_up, give_up_saying, helpers};
use ide_ui_agent::AgentKey;

const NAME: &str = "own-agent";
const LIB: &str = "src/lib.rs";

fn soon(what: &'static str, ready: impl Fn() -> bool + 'static, then: impl FnOnce() + 'static) {
    helpers::wait_until(ready, move |ok| {
        if ok {
            then();
        } else {
            give_up_saying(NAME, what, "waited in vain");
        }
    });
}

fn lib_says(root: &Path, number: &str) -> bool {
    std::fs::read_to_string(root.join(LIB)).is_ok_and(|text| text.contains(number))
}

/// Runs the review step, then `next` with the turn's edit in place again.
pub(super) fn run(root: PathBuf, key: AgentKey, next: impl FnOnce() + 'static) {
    soon(
        "the bar after the turn shows the changed files",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::turn_bar_text(&t).is_some()),
        move || {
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            let text = ide_ui_agent::probe::turn_bar_text(&tab).unwrap_or_default();
            check(
                "after a turn that edited files the AI tab says how many it changed",
                text == "Eine Datei geändert" || text.ends_with("Dateien geändert"),
                &text,
            );
            if let Some(controller) = controller_of(&root) {
                picture(&controller, "agent-turn-bar");
            }
            ide_ui_agent::probe::open_turn_review(&tab);
            soon(
                "the turn's review opens",
                move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::turn_review_open(&t)),
                move || shown(root, key, next),
            );
        },
    );
}

fn shown(root: PathBuf, key: AgentKey, next: impl FnOnce() + 'static) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let parts = ide_ui_agent::probe::turn_review_parts(&tab);
    let lib = parts.iter().find(|(path, _, _)| path == Path::new(LIB)).cloned();
    let Some((_, id, kept)) = lib else {
        return give_up_saying(NAME, "the review lists the edited file", format!("{parts:?}"));
    };
    check("every part of the turn starts out kept", kept, format!("{parts:?}"));
    let Some(window) = ide_ui_agent::probe::turn_review_parent(&tab) else {
        return give_up(NAME, "the review opens as a sheet");
    };
    helpers::when_sheet_settled(window.clone(), move |_| {
        let attached = window.attachedSheet();
        check(
            "the review shows as a sheet on the tab's window",
            window.isVisible()
                && tab_of(key).is_some_and(|tab| ide_ui_agent::probe::turn_review_attached(&tab, &window)),
            format!(
                "attached {:?}, window {:?}",
                attached.as_ref().map(|sheet| sheet.title().to_string()),
                window.title().to_string()
            ),
        );
        helpers::sheet_picture(&window, "agent-turn-review");
        reject(root, key, id, next);
    });
}

fn reject(root: PathBuf, key: AgentKey, id: String, next: impl FnOnce() + 'static) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    ide_ui_agent::probe::toggle_turn_part(&tab, &id, false);
    ide_ui_agent::probe::reject_turn_parts(&tab);
    let folder = root.clone();
    soon(
        "the unticked part is taken back",
        move || {
            lib_says(&folder, "41") && tab_of(key).is_some_and(|t| ide_ui_agent::probe::turn_rejection_undoable(&t))
        },
        move || {
            check(
                "rejecting the turn's part puts the file back as before the turn",
                lib_says(&root, "41") && !lib_says(&root, "42"),
                std::fs::read_to_string(root.join(LIB)).unwrap_or_default(),
            );
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            let taken = ide_ui_agent::probe::turn_review_parts(&tab);
            check(
                "the taken back part stays unticked in the review",
                taken.iter().any(|(_, part, kept)| *part == id && !kept),
                format!("{taken:?}"),
            );
            ide_ui_agent::probe::undo_turn_rejection(&tab);
            undone(root, key, next);
        },
    );
}

fn undone(root: PathBuf, key: AgentKey, next: impl FnOnce() + 'static) {
    let folder = root.clone();
    soon(
        "the rejection is undone",
        move || {
            lib_says(&folder, "42") && tab_of(key).is_some_and(|t| !ide_ui_agent::probe::turn_rejection_undoable(&t))
        },
        move || {
            check(
                "undoing the rejection brings the turn's edit back",
                lib_says(&root, "42") && !lib_says(&root, "41"),
                std::fs::read_to_string(root.join(LIB)).unwrap_or_default(),
            );
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            ide_ui_agent::probe::close_turn_review(&tab);
            soon(
                "the review closes",
                move || tab_of(key).is_some_and(|t| !ide_ui_agent::probe::turn_review_open(&t)),
                next,
            );
        },
    );
}
