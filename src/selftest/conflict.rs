//! The `conflict` scenario (E24, E43): files of an open folder change on disk while their editors hold unsaved text.
//! An editor without unsaved text takes the change at once; the others get the bar, while typing goes on and a further
//! change updates it. Its buttons show the differences in a tab, merge as one undo step, load the file's version and
//! keep the editor's; a deleted file's bar saves it anew or closes its editor after asking, as the editor may hold the
//! file's last copy, and closing the window, quitting and ⌘W ask the same. A window close or quit the user cancels
//! after giving up some editors' text keeps every text and its copy. An agent's writes follow in `agent`.

use std::path::{Path, PathBuf};

use ide_document::recovery::{Recovery, RecoveryId};
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertThirdButtonReturn};
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::helpers::pending_recoveries as pending;
use super::helpers::{
    answer_alert_saying, answer_alert_when_shown, editor, picture_alert, tab, text_of, type_at, utf16_len, wait_until,
    window_of,
};
use super::{check, finish, give_up, helpers, snapshot};
use crate::window::WindowController;

mod agent;

const SCENARIO: &str = "conflict";

const CLEAN: &str = "clean.txt";
const MERGED: &str = "merged.txt";
const KEPT: &str = "kept.txt";
const LOADED: &str = "loaded.txt";
const SAVED: &str = "saved.txt";
const CLOSED: &str = "closed.txt";
const DROPPED: &str = "dropped.txt";
const GONE: &str = "gone.txt";

const PROJECT: &str = "conflict-project";

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn controller() -> Option<objc2::rc::Retained<WindowController>> {
    window_of(&root())
}

fn write(name: &str, text: &str) {
    let _ = std::fs::write(root().join(name), text);
}

fn bar_of(name: &str) -> Option<(String, Vec<String>)> {
    controller()
        .and_then(|c| editor(&c, name))
        .and_then(|view| ide_ui_editor::probe::conflict_bar(&view))
}

fn buttons_gap(name: &str) -> Option<f64> {
    controller()
        .and_then(|c| editor(&c, name))
        .and_then(|view| ide_ui_editor::probe::conflict_buttons_gap(&view))
}

/// The bar's content margin is 10 pt; a gap much wider means the buttons sit beside the message instead.
fn check_buttons_trail(what: &'static str, name: &str) {
    let gap = buttons_gap(name);
    check(
        what,
        gap.is_some_and(|gap| gap < 20.0),
        format!("{gap:?} pt after the last button"),
    );
}

fn text(name: &str) -> String {
    controller()
        .and_then(|c| editor(&c, name))
        .map(|view| text_of(&view))
        .unwrap_or_default()
}

fn dirty(name: &str) -> bool {
    controller()
        .and_then(|c| editor(&c, name))
        .is_some_and(|view| view.document().is_dirty())
}

fn press(name: &str, button: &str) -> bool {
    controller()
        .and_then(|c| editor(&c, name))
        .is_some_and(|view| ide_ui_editor::probe::press_conflict_button(&view, button))
}

pub(crate) fn run() {
    let mut texts: Vec<(&str, String)> = [CLEAN, KEPT, LOADED, SAVED, CLOSED, DROPPED, GONE]
        .iter()
        .map(|name| (*name, format!("{name}\nzweite Zeile\n")))
        .collect();
    texts.push((MERGED, "eins\nzwei\ndrei\nvier\nfünf\n".into()));
    let files: Vec<(&str, &str)> = texts.iter().map(|(name, text)| (*name, text.as_str())).collect();
    helpers::open_project(SCENARIO, PROJECT, &files, |controller| {
        for name in [CLEAN, MERGED, KEPT, LOADED, SAVED, CLOSED, DROPPED, GONE] {
            controller.tabs().open_file(&root().join(name));
        }
        for name in [MERGED, KEPT, LOADED, CLOSED] {
            if let Some(view) = editor(&controller, name) {
                type_at(&view, NSRange::new(0, 0), ">");
            }
        }
        // The watcher reports only what changes once it runs, so the clean file is written until its editor takes it.
        let started = || {
            write(CLEAN, "von außen\n");
            text(CLEAN) == "von außen\n"
        };
        wait_until(started, |_| {
            write(MERGED, "eins\nzwei\ndrei\nvier\nFÜNF\n");
            write(KEPT, "von außen\n");
            write(LOADED, "von außen\n");
            wait_until(
                || text(CLEAN) == "von außen\n" && [MERGED, KEPT, LOADED].iter().all(|n| bar_of(n).is_some()),
                changed_outside,
            );
        });
    });
}

fn changed_outside(arrived: bool) {
    check(
        "an editor without unsaved text takes a change on disk at once",
        text(CLEAN) == "von außen\n" && !dirty(CLEAN) && bar_of(CLEAN).is_none(),
        text(CLEAN),
    );
    let expected = (
        tf("„{}“ wurde außerhalb geändert.", &[MERGED]),
        [
            t("Unterschiede zeigen"),
            t("Zusammenführen"),
            t("Version von der Platte laden"),
            t("Meine behalten"),
        ]
        .iter()
        .map(|b| (*b).to_string())
        .collect::<Vec<_>>(),
    );
    check(
        "an editor with unsaved text gets the bar instead",
        arrived && bar_of(MERGED) == Some(expected) && text(MERGED) == ">eins\nzwei\ndrei\nvier\nfünf\n",
        format!("{:?}, {:?}", bar_of(MERGED), text(MERGED)),
    );
    if let Some(controller) = controller() {
        if let Some(id) = tab(&controller, MERGED) {
            controller.tabs().select(id);
        }
        if let Some(window) = controller.window() {
            snapshot(&window, "conflict-bar");
        }
        check_buttons_trail("the bar's buttons stand at its trailing edge", MERGED);
        if let Some(view) = editor(&controller, MERGED) {
            type_at(&view, NSRange::new(utf16_len(">eins"), 0), "!");
        }
    }
    check(
        "typing goes on while the bar shows",
        text(MERGED) == ">eins!\nzwei\ndrei\nvier\nfünf\n" && bar_of(MERGED).is_some(),
        text(MERGED),
    );
    write(MERGED, "eins\nzwei\ndrei\nvier\n5\n");
    // A second change leaves the bar as it is, so the differences are opened until they show the latest version.
    let reported = || {
        press(MERGED, t("Unterschiede zeigen"));
        ide_ui_editor::probe::compared(&root().join(MERGED)).is_some_and(|shown| shown.contains("    5       − 5\n"))
    };
    wait_until(reported, |_| show_differences());
}

fn show_differences() {
    let Some(controller) = controller() else {
        give_up(SCENARIO, "the folder's window is open");
        return;
    };
    let title = tf("{} (Platte ↔ Editor)", &[MERGED]);
    let shown = ide_ui_editor::probe::compared(&root().join(MERGED)).unwrap_or_default();
    check(
        "the differences open in a tab, against the latest version on disk",
        crate::probe::tab_titles(&controller).contains(&title)
            && shown.contains("    1       − eins\n")
            && shown.contains("          1 + >eins!\n")
            && shown.contains("    5       − 5\n"),
        shown.clone(),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "conflict-differences");
    }
    if let Some(id) = tab(&controller, MERGED) {
        controller.tabs().select(id);
    }
    press(MERGED, t("Zusammenführen"));
    wait_until(|| bar_of(MERGED).is_none(), move |_| merged(&controller));
}

fn merged(controller: &WindowController) {
    let merged = text(MERGED);
    let bar = bar_of(MERGED);
    let undo = controller.window().and_then(|w| w.undoManager());
    if let Some(undo) = &undo {
        undo.undo();
    }
    let undone = text(MERGED);
    if let Some(undo) = &undo {
        undo.redo();
    }
    check(
        "merging takes both changes as one undo step and stays unsaved",
        merged == ">eins!\nzwei\ndrei\nvier\n5\n"
            && dirty(MERGED)
            && bar.is_none()
            && undone == ">eins!\nzwei\ndrei\nvier\nfünf\n",
        format!("{merged:?}, {bar:?}, undone {undone:?}"),
    );
    press(LOADED, t("Version von der Platte laden"));
    check(
        "loading the version on disk drops the editor's text",
        text(LOADED) == "von außen\n" && !dirty(LOADED) && bar_of(LOADED).is_none(),
        text(LOADED),
    );
    press(KEPT, t("Meine behalten"));
    let kept = text(KEPT);
    let still_dirty = dirty(KEPT);
    if let Some(view) = editor(controller, KEPT) {
        // Should saving ask about the change on disk after all, the question is declined, so the check fails
        // instead of the run waiting for an answer.
        let question = tf("„{}“ wurde inzwischen außerhalb geändert.", &[KEPT]);
        answer_alert_saying(question, NSAlertSecondButtonReturn);
        ide_ui_editor::probe::save_view(&view);
    }
    let on_disk = std::fs::read_to_string(root().join(KEPT)).unwrap_or_default();
    check(
        "keeping the editor's text saves without asking about the change on disk",
        kept == format!(">{KEPT}\nzweite Zeile\n") && still_dirty && on_disk == kept && !dirty(KEPT),
        format!("{kept:?}, on disk {on_disk:?}"),
    );
    let _ = std::fs::remove_file(root().join(SAVED));
    let _ = std::fs::remove_file(root().join(CLOSED));
    let _ = std::fs::remove_file(root().join(DROPPED));
    let _ = std::fs::remove_file(root().join(GONE));
    wait_until(
        || [SAVED, CLOSED, DROPPED, GONE].iter().all(|name| bar_of(name).is_some()),
        deleted,
    );
}

fn deleted(arrived: bool) {
    let expected = (
        tf("„{}“ wurde auf der Platte gelöscht.", &[SAVED]),
        vec![t("Sichern").to_string(), t("Schließen").to_string()],
    );
    check(
        "a deleted file gets the bar to save it anew or close it",
        arrived && bar_of(SAVED) == Some(expected),
        format!("{:?}", bar_of(SAVED)),
    );
    if let Some(controller) = controller()
        && let Some(id) = tab(&controller, SAVED)
    {
        controller.tabs().select(id);
        if let Some(window) = controller.window() {
            snapshot(&window, "conflict-deleted");
        }
        check_buttons_trail("a deleted file's bar has its buttons at the trailing edge too", SAVED);
    }
    press(SAVED, t("Sichern"));
    let written = || bar_of(SAVED).is_none() && !dirty(SAVED);
    wait_until(written, |_| {
        let on_disk = std::fs::read_to_string(root().join(SAVED)).unwrap_or_default();
        check(
            "saving writes the file anew and the bar goes",
            on_disk == format!("{SAVED}\nzweite Zeile\n") && bar_of(SAVED).is_none() && !dirty(SAVED),
            on_disk,
        );
        close_unedited();
    });
}

fn titles() -> Vec<String> {
    controller().map(|c| crate::probe::tab_titles(&c)).unwrap_or_default()
}

/// What the question before the text of `name`'s editor goes says and offers.
fn question_of(name: &str) -> (String, String, Vec<(String, String)>) {
    controller()
        .and_then(|c| editor(&c, name))
        .map(|view| ide_ui_editor::probe::discard_question(&view))
        .unwrap_or_default()
}

/// The answers to that question, Return pressing the last.
fn close_answers() -> Vec<(String, String)> {
    vec![
        (t("Sichern").to_string(), String::new()),
        (t("Verwerfen").to_string(), String::new()),
        (t("Abbrechen").to_string(), "\r".to_string()),
    ]
}

/// Closes the editor of a deleted file without changes of its own and saves it from the question.
fn close_unedited() {
    let question = question_of(DROPPED);
    let expected = (
        tf("„{}“ wurde gelöscht. Inhalt verwerfen?", &[DROPPED]),
        t("Dieser Editor hält die letzte Kopie der Datei. „Sichern“ stellt sie wieder her.").to_string(),
        close_answers(),
    );
    check(
        "closing a deleted file's editor without changes of its own asks whether to let its last copy go, Return cancels",
        question == expected,
        format!("{question:?}"),
    );
    picture_alert("conflict-close-deleted");
    let saved = answer_alert_saying(expected.0, NSAlertFirstButtonReturn);
    press(DROPPED, t("Schließen"));
    let on_disk = || std::fs::read_to_string(root().join(DROPPED)).unwrap_or_default();
    let closed = move || on_disk() == format!("{DROPPED}\nzweite Zeile\n") && !titles().iter().any(|t| t == DROPPED);
    wait_until(closed, move |_| {
        check(
            "Sichern in that question writes the file anew and closes the editor",
            saved.get() && closed(),
            format!(
                "asked {}, on disk {:?}, {}",
                saved.get(),
                on_disk(),
                titles().join(", ")
            ),
        );
        close_edited();
    });
}

/// Closes the editor of a deleted file with changes of its own once its crash copy is written: cancels first, then
/// lets the text go.
fn close_edited() {
    let copy = controller()
        .and_then(|c| editor(&c, CLOSED))
        .map(|view| ide_ui_editor::probe::recovery_of(&view));
    let waited = copy.clone();
    // The copy is written once typing rested for a while, which a fast run may not have reached yet.
    wait_until(move || stored(waited.as_ref()), move |_| cancel_edited(copy));
}

fn stored(copy: Option<&RecoveryId>) -> bool {
    let pending = Recovery::in_data_dir().pending().unwrap_or_default();
    copy.is_some_and(|id| pending.iter().any(|p| &p.id == id))
}

fn cancel_edited(copy: Option<RecoveryId>) {
    let question = question_of(CLOSED);
    let expected = (
        tf("Ungesicherte Änderungen an „{}“ verwerfen?", &[CLOSED]),
        t("Ohne Sichern gehen deine Änderungen verloren.").to_string(),
        close_answers(),
    );
    check(
        "with changes of its own the question is about those, Return cancels",
        question == expected,
        format!("{question:?}"),
    );
    picture_alert("conflict-close-edited");
    let cancelled = answer_alert_saying(expected.0.clone(), NSAlertThirdButtonReturn);
    press(CLOSED, t("Schließen"));
    let after = titles();
    check(
        "Abbrechen keeps editor, text, bar and copy",
        cancelled.get()
            && after.iter().any(|title| title == CLOSED)
            && text(CLOSED) == format!(">{CLOSED}\nzweite Zeile\n")
            && dirty(CLOSED)
            && bar_of(CLOSED).is_some()
            && stored(copy.as_ref()),
        format!(
            "asked {}, copy kept {}, {}",
            cancelled.get(),
            stored(copy.as_ref()),
            after.join(", ")
        ),
    );
    let discarded = answer_alert_saying(expected.0, NSAlertSecondButtonReturn);
    press(CLOSED, t("Schließen"));
    let answered = discarded.get();
    wait_until(
        move || !stored(copy.as_ref()),
        move |gone| {
            let after = titles();
            check(
                "Verwerfen closes it, drops its copy and leaves the file deleted",
                answered && gone && !after.iter().any(|title| title == CLOSED) && !root().join(CLOSED).exists(),
                after.join(", "),
            );
            cancelled_close();
        },
    );
}

/// Closes the window with two editors holding unsaved text and one of a deleted file: the first two are given up, the
/// last cancels the close.
fn cancelled_close() {
    let Some(controller) = controller() else {
        give_up(SCENARIO, "the folder's window is open");
        return;
    };
    if let Some(view) = editor(&controller, KEPT) {
        type_at(&view, NSRange::new(0, 0), "+");
    }
    let question = |name: &str| tf("Änderungen an „{}“ sichern?", &[name]);
    answer_alert_saying(question(MERGED), NSAlertSecondButtonReturn);
    answer_alert_saying(question(KEPT), NSAlertSecondButtonReturn);
    let gone = answer_alert_saying(deleted_question(), NSAlertThirdButtonReturn);
    crate::probe::close_all_tabs(&controller);
    let asked = gone.get();
    let copies = copies_of(&[MERGED, KEPT, GONE]);
    wait_until(copies_kept(copies.clone()), move |ok| {
        let open = controller_is_open(&root());
        check(
            "a window close asks about a deleted file's editor too; cancelled there, it keeps every text and its copy",
            asked
                && ok
                && copies.len() == 3
                && open
                && dirty(MERGED)
                && dirty(KEPT)
                && titles().iter().any(|title| title == GONE),
            format!("asked {asked}, window open {open}, copies of {copies:?}"),
        );
        cancelled_quit();
    });
}

/// Quits with the editor of a deleted file and two more holding unsaved text: the first is given up, the question
/// about the other two cancels the quit.
fn cancelled_quit() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let gone = answer_alert_saying(deleted_question(), NSAlertSecondButtonReturn);
    let others = answer_alert_saying(
        tf("{} Dateien haben ungesicherte Änderungen.", &["2"]),
        NSAlertThirdButtonReturn,
    );
    let quits = crate::editor::confirm_quit(mtm, &(std::rc::Rc::new(|_| {}) as crate::editor::Again))
        == crate::editor::Answer::Yes;
    let asked = (gone.get(), others.get());
    let copies = copies_of(&[MERGED, KEPT, GONE]);
    wait_until(copies_kept(copies.clone()), move |ok| {
        check(
            "a quit asks about a deleted file's editor first, then about the others; cancelled, each keeps its copy",
            !quits && asked == (true, true) && ok && copies.len() == 3 && titles().iter().any(|title| title == GONE),
            format!("quits {quits}, asked {asked:?}, copies of {copies:?}"),
        );
        agent::run();
    });
}

/// ⌘W on the editor of a deleted file, given up.
fn close_with_key() {
    let Some(controller) = controller() else {
        give_up(SCENARIO, "the folder's window is open");
        return;
    };
    if let Some(id) = tab(&controller, GONE) {
        controller.tabs().select(id);
    }
    let copies = copies_of(&[GONE]);
    let discarded = answer_alert_saying(deleted_question(), NSAlertSecondButtonReturn);
    // SAFETY: The action takes its sender, which may be nil.
    let () = unsafe { msg_send![&*controller, ideCloseTab: None::<&AnyObject>] };
    let answered = discarded.get();
    let left = copies.clone();
    wait_until(
        move || {
            let pending = pending();
            left.iter().all(|id| !pending.contains(id))
        },
        move |gone| {
            let after = titles();
            check(
                "⌘W on a deleted file's editor asks the same; Verwerfen closes it and drops its copy",
                answered
                    && gone
                    && copies.len() == 1
                    && !after.iter().any(|title| title == GONE)
                    && !root().join(GONE).exists(),
                format!("asked {answered}, copies of {copies:?}, {}", after.join(", ")),
            );
            answer_alert_when_shown(None, NSAlertSecondButtonReturn);
            finish(SCENARIO);
        },
    );
}

fn deleted_question() -> String {
    tf("„{}“ wurde gelöscht. Inhalt verwerfen?", &[GONE])
}

fn copies_of(names: &[&str]) -> Vec<RecoveryId> {
    let Some(controller) = controller() else {
        return Vec::new();
    };
    names
        .iter()
        .filter_map(|name| editor(&controller, name).map(|view| ide_ui_editor::probe::recovery_of(&view)))
        .collect()
}

/// Whether each of `ids` has its copy.
fn copies_kept(ids: Vec<RecoveryId>) -> impl Fn() -> bool + Send + 'static {
    move || {
        let pending = pending();
        ids.iter().all(|id| pending.contains(id))
    }
}

fn controller_is_open(root: &Path) -> bool {
    window_of(root).is_some_and(|c| c.window().is_some_and(|w| w.isVisible()))
}
