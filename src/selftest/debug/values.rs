//! Changing values of the paused program and completing in the console (E377): a field of a variable and a watch
//! expression change through the sheet a double click in the inspector opens, a value the adapter refuses is named in
//! a notice, and Tab completes the name typed into the console.

use std::path::{Path, PathBuf};

use objc2_app_kit::NSAlertFirstButtonReturn;

use super::super::debug_menus::{answer_sheet, has_sheet, read_sheet};
use super::super::helpers::wait_until;
use super::super::{check, give_up};
use super::{SCENARIO, front};
use crate::debug::probe as debug;

/// Double-clicks row `row` of the inspector and, once the sheet asks for the new value, answers `value`; `then` hears
/// whether the sheet asked.
fn edit(root: PathBuf, row: Option<isize>, value: &'static str, then: impl FnOnce(PathBuf, bool) + 'static) {
    let asked = front(&root)
        .zip(row)
        .is_some_and(|(controller, row)| debug::edit_value(&controller, row));
    let probe = root.clone();
    wait_until(
        move || asked && has_sheet(&probe),
        move |shown| {
            if shown {
                read_sheet(&root, Some(value));
                answer_sheet(&root, NSAlertFirstButtonReturn);
            }
            then(root, shown);
        },
    );
}

fn point_x(root: &Path) -> Vec<String> {
    front(root)
        .map(|controller| debug::children_of(&controller, "point"))
        .unwrap_or_default()
}

fn watched(root: &Path) -> Option<String> {
    front(root)
        .and_then(|controller| debug::seen(&controller))
        .and_then(|seen| seen.watches.first().and_then(|(_, value)| value.clone()))
}

/// A field of `point` changes through the sheet of a double click on its row.
pub(super) fn changed(root: PathBuf) {
    let row = front(&root).and_then(|controller| debug::variable_row(&controller, &["point", "x"]));
    edit(root, row, "41", |root, asked| {
        let probe = root.clone();
        wait_until(
            move || point_x(&probe).iter().any(|child| child == "x = 41"),
            move |set| {
                check(
                    "a double click on a variable's field asks for its new value, which the adapter takes",
                    asked && set,
                    format!("{:?}", point_x(&root)),
                );
                watch_changed(root);
            },
        );
    });
}

/// The watch expression `point.x` changes through its sheet too, and a value the adapter refuses is named in a notice.
fn watch_changed(root: PathBuf) {
    let row = front(&root).and_then(|controller| debug::watch_row(&controller, 0));
    edit(root, row, "42", |root, asked| {
        let probe = root.clone();
        wait_until(
            move || watched(&probe).as_deref() == Some("42"),
            move |set| {
                check(
                    "a double click on a watch expression asks for its new value, which the adapter sets",
                    asked && set,
                    format!("{:?}", watched(&root)),
                );
                refused(root);
            },
        );
    });
}

/// A value the adapter refuses is named in a notice, and the old one stays.
fn refused(root: PathBuf) {
    let row = front(&root).and_then(|controller| debug::watch_row(&controller, 0));
    edit(root, row, "many", |root, asked| {
        let words = splat_i18n::tf("Der Wert ließ sich nicht ändern: {}", &[""]);
        let probe = root.clone();
        let noticed = move || {
            front(&probe)
                .and_then(|controller| crate::window::notice(&controller))
                .is_some_and(|notice| notice.starts_with(&words))
        };
        wait_until(noticed, move |noticed| {
            check(
                "a value the adapter refuses is named in a notice and the old one stays",
                asked && noticed && watched(&root).as_deref() == Some("42"),
                format!(
                    "{:?}, {:?}",
                    front(&root).and_then(|controller| crate::window::notice(&controller)),
                    watched(&root)
                ),
            );
            completed(root);
        });
    });
}

/// Tab in the console's field completes the one name that starts with what was typed.
fn completed(root: PathBuf) {
    let Some(controller) = front(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let took = debug::complete_in_console(&controller, "poi");
    let probe = root.clone();
    wait_until(
        move || {
            front(&probe)
                .and_then(|controller| debug::console_field(&controller))
                .as_deref()
                == Some("point")
        },
        move |ok| {
            let field = front(&root).and_then(|controller| debug::console_field(&controller));
            check(
                "Tab in the console completes the one name the adapter offers for what was typed",
                took.is_ok() && ok,
                format!("{field:?}, {took:?}"),
            );
            super::step_over(root);
        },
    );
}
