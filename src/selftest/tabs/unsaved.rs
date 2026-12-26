//! The `close-unsaved` scenario: a window with two changed files closes; the user gives up the first text and saves the
//! second, and types into the first again while that save runs. The close asks about the first text once more instead of
//! dropping it.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use objc2_app_kit::{NSAlertSecondButtonReturn, NSAlertThirdButtonReturn};
use objc2_foundation::NSRange;
use splat_i18n::tf;

use crate::selftest::helpers::{self, answer_alert_saying, editor, text_of, type_at, wait_until, window_of};
use crate::selftest::{check, finish, give_up, give_up_saying};

const SCENARIO: &str = "close-unsaved";
const PROJECT: &str = "close-unsaved-project";
const GIVEN_UP: &str = "given-up.txt";
const SAVED: &str = "saved.txt";

fn question(name: &str) -> String {
    tf("Änderungen an „{}“ sichern?", &[name])
}

fn text(root: &Path, name: &str) -> Option<String> {
    let controller = window_of(root)?;
    editor(&controller, name).map(|view| text_of(&view))
}

pub(crate) fn run() {
    let files = [(GIVEN_UP, "one\n"), (SAVED, "two\n")];
    helpers::open_project(SCENARIO, PROJECT, &files, |controller| {
        let root = helpers::root(PROJECT);
        for name in [GIVEN_UP, SAVED] {
            controller.tabs().open_file(&root.join(name));
        }
        let probe = root.clone();
        wait_until(
            move || [GIVEN_UP, SAVED].iter().all(|name| text(&probe, name).is_some()),
            move |_| close(root),
        );
    });
}

/// Closes the window while the lane that writes files is held up, so that the save of the second file waits.
fn close(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let (Some(first), Some(second)) = (editor(&controller, GIVEN_UP), editor(&controller, SAVED)) else {
        return give_up(SCENARIO, "both files are open");
    };
    type_at(&first, NSRange::new(0, 0), "mine ");
    type_at(&second, NSRange::new(0, 0), "mine ");
    let (release, held) = mpsc::channel::<()>();
    let holding = ide_core::lane::DISK.try_run(move || {
        let _ = held.recv();
    });
    if let Err(why) = holding {
        return give_up_saying(SCENARIO, "the save can be held up", format!("{why:?}"));
    }
    let gave_up = answer_alert_saying(question(GIVEN_UP), NSAlertSecondButtonReturn);
    let saves = answer_alert_saying(question(SAVED), objc2_app_kit::NSAlertFirstButtonReturn);
    let closing = root.clone();
    ide_core::main_thread::main_on_run_loop(move || {
        if let Some(controller) = window_of(&closing) {
            crate::probe::close_all_tabs(&controller);
        }
    });
    wait_until(
        move || gave_up.get() && saves.get() && helpers::no_alert(),
        move |asked| {
            if !asked {
                return give_up(SCENARIO, "closing asks about both files");
            }
            type_on(root, release);
        },
    );
}

/// Types into the text given up, lets the save go and refuses the close where it asks again.
fn type_on(root: PathBuf, release: mpsc::Sender<()>) {
    let Some(view) = window_of(&root).and_then(|controller| editor(&controller, GIVEN_UP)) else {
        return give_up(SCENARIO, "the window waits for the save");
    };
    type_at(&view, NSRange::new(0, 0), "more ");
    let again = answer_alert_saying(question(GIVEN_UP), NSAlertThirdButtonReturn);
    drop(release);
    let (asked, probe) = (again.clone(), root.clone());
    wait_until(
        move || (asked.get() && helpers::no_alert()) || window_of(&probe).is_none(),
        move |_| {
            let kept = text(&root, GIVEN_UP);
            let written = std::fs::read_to_string(root.join(SAVED)).unwrap_or_default();
            check(
                "text typed after \"Nicht sichern\" is asked about again before the window closes",
                again.get() && kept.as_deref() == Some("more mine one\n") && written == "mine two\n",
                format!("asked again {}, {kept:?}, saved {written:?}", again.get()),
            );
            if let Some(view) = window_of(&root).and_then(|controller| editor(&controller, GIVEN_UP)) {
                ide_ui_editor::probe::save_view(&view);
            }
            let probe = root.clone();
            let saved =
                move || std::fs::read_to_string(probe.join(GIVEN_UP)).is_ok_and(|text| text.starts_with("more"));
            wait_until(saved, |_| finish(SCENARIO));
        },
    );
}
