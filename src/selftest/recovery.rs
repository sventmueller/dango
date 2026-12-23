//! The `recovery` scenario, in two launches (E24). The first types into three named files and an untitled tab, waits
//! for the copies against a crash and the record of the windows, leaves a damaged copy and a text without description
//! beside them, changes two of the files on disk and kills itself. The second launch checks that the window comes back
//! with its tabs, texts, marks of unsaved changes and the tab in front; that both changed files get the bar instead of
//! a merge without a word, and that merging them works, cleanly as one undo step and with conflict markers; that the
//! damaged copy is set aside and the text without description comes back untitled; and that saving and closing without
//! saving remove the copies.

use std::path::PathBuf;

use ide_document::recovery::Recovery;
use objc2_app_kit::NSAlertSecondButtonReturn;
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::helpers::pending_recoveries as pending_ids;
use super::helpers::{
    self, answer_alert_saying, answer_alert_when_shown, editor, tab, text_of, type_at, utf16_len, wait_until, window_of,
};
use super::{check, finish, give_up, give_up_saying, snapshot, write_report};

const SCENARIO: &str = "recovery";

const MAIN: &str = "src/main.rs";
const NOTES: &str = "notes.txt";
const MERGED: &str = "merge.txt";
const KEPT: &str = "kept.txt";
const MAIN_TYPED: &str = "fn main() {}\n// vor dem Absturz";
const NOTES_TYPED: &str = "eins\nZWEI\ndrei\n";
const NOTES_ON_DISK: &str = "eins\nzwo\ndrei\n";
const NOTES_MARKED: &str = "eins\n<<<<<<< {mine}\nZWEI\n=======\nzwo\n>>>>>>> {disk}\ndrei\n";
const MERGED_TYPED: &str = "A\nb\nc\nd\ne\n";
const MERGED_ON_DISK: &str = "a\nb\nc\nd\nE\n";
const MERGED_BOTH: &str = "A\nb\nc\nd\nE\n";
const UNTITLED_TYPED: &str = "Entwurf ohne Titel";
/// The name of a copy whose description is no JSON.
const DAMAGED: &str = "0bad-1-0";
/// The name of a copy whose description a crash kept from being written.
const ORPHAN: &str = "0abc-2-0";
const ORPHAN_TEXT: &str = "Text ohne Beschreibung";

pub(crate) fn run() {
    if std::env::var("IDE_SELFTEST_LAUNCH").as_deref() == Ok("crash") {
        before_crash();
    } else {
        wait_until(bars_shown, |shown| {
            wait_until(tabs_back, move |_| after_crash(shown));
        });
    }
}

fn folder() -> PathBuf {
    helpers::folder("recovery-project")
}

/// Whether every tab of the window came back, the untitled one with its text.
fn tabs_back() -> bool {
    window_of(&folder()).is_some_and(|controller| {
        crate::probe::tab_titles(&controller).len() >= 6
            && editor(&controller, t("Ohne Titel")).is_some_and(|view| text_of(&view) == UNTITLED_TYPED)
    })
}

fn before_crash() {
    let folder = folder();
    let _ = helpers::make_project(
        "recovery-project",
        &[
            (MAIN, "fn main() {}\n"),
            (NOTES, "eins\nzwei\ndrei\n"),
            (MERGED, "a\nb\nc\nd\ne\n"),
            (KEPT, "unverändert\n"),
        ],
    );
    super::helpers::open_trusted(&folder);
    let Some(controller) = window_of(&folder) else {
        check("the folder gets its window", false, "");
        crash();
        return;
    };
    let root = folder.canonicalize().unwrap_or(folder);
    for path in [MAIN, NOTES, MERGED, KEPT] {
        controller.tabs().open_file(&root.join(path));
    }
    crate::editor::new_untitled(&controller, 13.0);
    if let Some(view) = editor(&controller, "main.rs") {
        type_at(
            &view,
            NSRange::new(utf16_len("fn main() {}\n"), 0),
            "// vor dem Absturz",
        );
    }
    if let Some(view) = editor(&controller, NOTES) {
        type_at(&view, NSRange::new(utf16_len("eins\n"), utf16_len("zwei")), "ZWEI");
    }
    if let Some(view) = editor(&controller, MERGED) {
        type_at(&view, NSRange::new(0, 1), "A");
    }
    if let Some(view) = editor(&controller, t("Ohne Titel")) {
        type_at(&view, NSRange::new(0, 0), UNTITLED_TYPED);
    }
    controller.tabs().open_file(&root.join(MAIN));
    wait_until(copies_and_record_written, move |ok| {
        let pending = Recovery::in_data_dir().pending().map(|p| p.len()).unwrap_or(0);
        check(
            "the unsaved texts and the windows are written down before the crash",
            ok,
            format!("{pending} copies, {:?}", crate::probe::recorded_windows()),
        );
        let recovery = Recovery::in_data_dir();
        let _ = std::fs::write(recovery.dir().join(format!("{DAMAGED}.json")), "{ kaputt");
        let _ = std::fs::write(recovery.dir().join(format!("{ORPHAN}.text")), ORPHAN_TEXT);
        let _ = std::fs::write(root.join(NOTES), NOTES_ON_DISK);
        let _ = std::fs::write(root.join(MERGED), MERGED_ON_DISK);
        if let Some(window) = window_of(&root).and_then(|c| c.window()) {
            snapshot(&window, "recovery-before-crash");
        }
        crash();
    });
}

fn copies_and_record_written() -> bool {
    let copies = Recovery::in_data_dir().pending().map(|p| p.len()).unwrap_or(0);
    let recorded = crate::probe::recorded_windows();
    let tabs = recorded.first().map(|w| (w.tabs.len(), w.selected));
    copies == 4 && tabs == Some((6, Some(1)))
}

/// Reports what the first launch saw and ends it as a crash would: no quit, no clean-up.
fn crash() {
    write_report(SCENARIO);
    // SAFETY: Plain system calls on this process; SIGKILL ends it at once, before any more of its code runs.
    unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
}

fn bars_shown() -> bool {
    window_of(&folder()).is_some_and(|controller| {
        [NOTES, MERGED].iter().all(|name| {
            editor(&controller, name).is_some_and(|view| ide_ui_editor::probe::conflict_bar(&view).is_some())
        })
    })
}

fn changed_bar(name: &str) -> (String, Vec<String>) {
    let message = tf("„{}“ wurde außerhalb geändert.", &[name]);
    let buttons = [
        t("Unterschiede zeigen"),
        t("Zusammenführen"),
        t("Version von der Platte laden"),
        t("Meine behalten"),
    ];
    (message, buttons.iter().map(|b| (*b).to_string()).collect())
}

fn after_crash(shown: bool) {
    let Some(controller) = window_of(&folder()) else {
        return give_up_saying(
            SCENARIO,
            "the project window comes back",
            format!("{} windows", crate::probe::open_windows().len()),
        );
    };
    check("the project window comes back", true, "");
    let titles = crate::probe::tab_titles(&controller);
    let expected = [t("Willkommen"), "main.rs", NOTES, MERGED, KEPT, t("Ohne Titel")];
    check(
        "its tabs come back in their order",
        titles == expected,
        titles.join(", "),
    );
    let selected = controller
        .tabs()
        .selected()
        .and_then(|id| controller.tabs().ids().iter().position(|tab| *tab == id))
        .and_then(|index| titles.get(index).cloned())
        .unwrap_or_default();
    check("the tab in front comes back", selected == "main.rs", selected);
    let text = |title: &str| editor(&controller, title).map(|v| text_of(&v));
    check(
        "the unsaved texts come back",
        text("main.rs").as_deref() == Some(MAIN_TYPED)
            && text(NOTES).as_deref() == Some(NOTES_TYPED)
            && text(MERGED).as_deref() == Some(MERGED_TYPED)
            && text(t("Ohne Titel")).as_deref() == Some(UNTITLED_TYPED),
        format!(
            "{:?}",
            [text("main.rs"), text(NOTES), text(MERGED), text(t("Ohne Titel"))]
        ),
    );
    check(
        "a clean background file has a tab but has not loaded",
        tab(&controller, KEPT).is_some() && text(KEPT).is_none(),
        "",
    );
    let marks = crate::probe::tab_dirty_marks(&controller);
    check(
        "the restored documents are marked unsaved",
        marks == [false, true, true, true, false, true],
        format!("{marks:?}"),
    );
    let notice = crate::probe::notice(&controller).unwrap_or_default();
    check(
        "a note says how many documents came back",
        notice == tf("{} Dokumente wiederhergestellt", &["4"]),
        notice,
    );
    check_set_aside_and_orphan();
    let bars: Vec<_> = [NOTES, MERGED]
        .iter()
        .map(|name| editor(&controller, name).and_then(|view| ide_ui_editor::probe::conflict_bar(&view)))
        .collect();
    check(
        "files changed on disk since get the bar instead of a merge without a word",
        shown && bars[0] == Some(changed_bar(NOTES)) && bars[1] == Some(changed_bar(MERGED)),
        format!("{bars:?}"),
    );
    if let Some(id) = tab(&controller, KEPT) {
        controller.tabs().select(id);
    }
    let window = controller.id();
    wait_until(
        move || {
            crate::host::window(window)
                .and_then(|controller| editor(&controller, KEPT))
                .is_some_and(|view| text_of(&view) == "unverändert\n")
        },
        move |opened| {
            check("selecting a clean tab loads the file from disk", opened, "");
            if let Some(controller) = crate::host::window(window) {
                restored(&controller);
            } else {
                give_up(SCENARIO, "the restored window is open");
            }
        },
    );
}

fn restored(controller: &crate::window::WindowController) {
    if let Some(id) = tab(controller, NOTES) {
        controller.tabs().select(id);
    }
    if let Some(window) = controller.window() {
        snapshot(&window, "recovery-restored");
    }
    merge_both(controller);
}

fn check_set_aside_and_orphan() {
    let recovery = Recovery::in_data_dir();
    let set_aside = recovery.dir().join("damaged").join(format!("{DAMAGED}.json")).exists();
    let still_there = recovery.dir().join(format!("{DAMAGED}.json")).exists();
    check(
        "a damaged copy is set aside and kept",
        set_aside && !still_there,
        format!("set aside {set_aside}, still in place {still_there}"),
    );
    let orphan = crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().is_none());
    let back = orphan
        .as_ref()
        .and_then(|w| editor(w, t("Ohne Titel")).map(|v| text_of(&v)));
    let notice = orphan
        .as_ref()
        .and_then(|w| crate::probe::notice(w))
        .unwrap_or_default();
    check(
        "a text without description comes back untitled in a window of its own",
        back.as_deref() == Some(ORPHAN_TEXT) && notice == t("Ein Dokument wiederhergestellt"),
        format!("{back:?}, {notice}"),
    );
}

/// Merges the file changed in other lines, which goes through as one undo step, then the one changed in the same
/// line, which brings conflict markers, and settles that conflict by hand.
fn merge_both(controller: &crate::window::WindowController) {
    if let Some(view) = editor(controller, MERGED) {
        ide_ui_editor::probe::press_conflict_button(&view, t("Zusammenführen"));
    }
    wait_until(|| !changed(MERGED), |_| merged_clean());
}

/// Whether the bar of the editor of `name` still offers to merge.
fn changed(name: &str) -> bool {
    window_of(&folder())
        .and_then(|controller| editor(&controller, name))
        .and_then(|view| ide_ui_editor::probe::conflict_bar(&view))
        .is_some_and(|(_, buttons)| buttons.iter().any(|title| title == t("Zusammenführen")))
}

fn merged_clean() {
    let Some(controller) = window_of(&folder()) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    if let Some(view) = editor(&controller, MERGED) {
        let merged = text_of(&view);
        let dirty = view.document().is_dirty();
        let bar = ide_ui_editor::probe::conflict_bar(&view);
        let undo = view.undoManager();
        if let Some(undo) = &undo {
            undo.undo();
        }
        let undone = text_of(&view);
        if let Some(undo) = &undo {
            undo.redo();
        }
        check(
            "a clean merge takes both changes as one undo step and stays unsaved",
            merged == MERGED_BOTH && dirty && bar.is_none() && undone == MERGED_TYPED && text_of(&view) == MERGED_BOTH,
            format!("{merged:?}, dirty {dirty}, bar {bar:?}, undone {undone:?}"),
        );
    }
    let Some(view) = editor(&controller, NOTES) else {
        give_up(SCENARIO, "the editor is open");
        return;
    };
    ide_ui_editor::probe::press_conflict_button(&view, t("Zusammenführen"));
    wait_until(|| !changed(NOTES), move |_| merged_with_markers(&controller, &view));
}

fn merged_with_markers(controller: &crate::window::WindowController, view: &crate::editor::EditorTextView) {
    let marked = NOTES_MARKED
        .replace("{mine}", t("deine Fassung"))
        .replace("{disk}", t("Fassung auf der Platte"));
    let bar = ide_ui_editor::probe::conflict_bar(view);
    let expected_bar = (
        tf("„{}“: ein Konflikt beim Zusammenführen", &[NOTES]),
        vec![t("Vorheriger Konflikt").to_string(), t("Nächster Konflikt").to_string()],
    );
    let at_marker = view.selectedRange().location == utf16_len("eins\n");
    check(
        "overlapping changes come in between conflict markers, counted on the bar",
        text_of(view) == marked && bar == Some(expected_bar) && at_marker,
        format!("{:?}, {bar:?}, selection {:?}", text_of(view), view.selectedRange()),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "recovery-merge-conflict");
    }
    let block_end = marked.find("\ndrei").unwrap_or(marked.len());
    let start = utf16_len("eins\n");
    type_at(
        view,
        NSRange::new(start, utf16_len(&marked[..block_end]) - start),
        "ZWEI",
    );
    wait_until(
        || {
            window_of(&folder())
                .and_then(|c| editor(&c, NOTES))
                .is_some_and(|v| ide_ui_editor::probe::conflict_bar(&v).is_none())
        },
        |gone| {
            let text = window_of(&folder())
                .and_then(|c| editor(&c, NOTES))
                .map(|v| text_of(&v))
                .unwrap_or_default();
            check(
                "the bar goes once the last conflict is settled",
                gone && text == NOTES_TYPED,
                text,
            );
            save_and_close();
        },
    );
}

/// Saving one file and closing another without saving remove their copies; the untitled one keeps its copy.
fn save_and_close() {
    let Some(controller) = window_of(&folder()) else {
        give_up(SCENARIO, "the folder's window is open");
        return;
    };
    let id_of = |title: &str| editor(&controller, title).map(|view| ide_ui_editor::probe::recovery_of(&view));
    let (main, notes, untitled) = (id_of("main.rs"), id_of(NOTES), id_of(t("Ohne Titel")));
    if let Some(view) = editor(&controller, "main.rs") {
        ide_ui_editor::probe::save_view(&view);
    }
    if let Some(id) = tab(&controller, NOTES) {
        let question = tf("Änderungen an „{}“ sichern?", &[NOTES]);
        answer_alert_saying(question, NSAlertSecondButtonReturn);
        controller.tabs().close(id);
    }
    let gone = [main, notes];
    let kept = untitled.clone();
    wait_until(
        move || {
            let pending = pending_ids();
            gone.iter().flatten().all(|id| !pending.contains(id))
                && kept.as_ref().is_some_and(|id| pending.contains(id))
        },
        move |ok| {
            check(
                "saving and closing without saving remove their copies",
                ok,
                format!("{:?}, the untitled one is {untitled:?}", pending_ids()),
            );
            answer_alert_when_shown(None, NSAlertSecondButtonReturn);
            finish(SCENARIO);
        },
    );
}
