//! The line number column beside the find bar: while ⌘F's bar shows over the text and pushes it down, every number
//! and mark of the column stays beside its line, and once the bar closes again.

use objc2::rc::Retained;

use super::super::check;
use super::super::helpers::wait_until;
use crate::editor::EditorTextView;

/// How far, in points, the column may show a line's number off its line.
const SLACK: f64 = 0.5;

fn beside(offset: Option<f64>) -> bool {
    offset.is_some_and(|offset| offset.abs() < SLACK)
}

/// Opens the find bar over `main` and closes it again, checking the column each time, then runs `then`.
pub(super) fn run(main: &EditorTextView, then: impl FnOnce() + 'static) {
    let main: Retained<EditorTextView> = objc2::Message::retain(main);
    ide_ui_editor::probe::show_find_bar(&main, true);
    let view = main.clone();
    wait_until(
        move || ide_ui_editor::probe::find_bar(&view).1 > 0.0,
        move |_| {
            let (shown, pushed) = ide_ui_editor::probe::find_bar(&main);
            let offset = ide_ui_editor::probe::gutter_offset(&main);
            check(
                "the line number column shows each number beside its line while the find bar pushes the text down",
                shown && pushed > 0.0 && beside(offset),
                format!("bar shown {shown}, text {pushed} pt down, column {offset:?} pt off"),
            );
            ide_ui_editor::probe::show_find_bar(&main, false);
            let view = main.clone();
            wait_until(
                move || ide_ui_editor::probe::find_bar(&view).1.abs() < SLACK,
                move |_| {
                    let (shown, pushed) = ide_ui_editor::probe::find_bar(&main);
                    let offset = ide_ui_editor::probe::gutter_offset(&main);
                    check(
                        "the line number column stays beside the lines once the find bar closes",
                        !shown && pushed.abs() < SLACK && beside(offset),
                        format!("bar shown {shown}, text {pushed} pt down, column {offset:?} pt off"),
                    );
                    then();
                },
            );
        },
    );
}
