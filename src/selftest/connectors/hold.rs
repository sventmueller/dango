//! The steps of the `connectors` scenario for a connection the block list holds back: one that pauses, which the user can
//! let go on, and one that is blocked, which nobody can.

use ide_connectors::wire::{Held, Hold};
use ide_ui_connectors::probe::show_hold;
use objc2::runtime::Sel;
use objc2::sel;

use super::super::{check, snapshot};
use super::{SERVICE, find, page, settings_window, texts};

/// Pictures of both kinds, on the list or in the connection's own view, whose control `of` belongs to the connection.
pub(super) fn pictures(of: Sel, view: &str) {
    let kinds = [
        (
            "paused",
            Held::Writing,
            "",
            "a connection that pauses says so and can go on",
        ),
        (
            "blocked",
            Held::Blocked,
            "Known data leak",
            "a connection that is blocked says so and stays off",
        ),
    ];
    for (name, kind, why, what) in kinds {
        let hold = Hold {
            kind,
            why: why.into(),
            since: None,
        };
        let words = hold.words();
        let shown = show(of, Some(hold));
        let lifts = find(page(), sel!(ideConnectorsLift:), SERVICE).is_some();
        let says = texts().iter().any(|text| text.contains(&words));
        check(
            what,
            shown && says && lifts == (kind == Held::Writing),
            format!("{:?}", texts()),
        );
        if let Some(window) = settings_window() {
            snapshot(&window, &format!("connectors-{name}{view}"));
        }
    }
    show(of, None);
}

fn show(of: Sel, hold: Option<Hold>) -> bool {
    let Some(control) = find(page(), of, SERVICE) else {
        return false;
    };
    let shown = show_hold(&control, hold);
    // The view of one connection has its line at the top, beside the way back.
    let beside = find(page(), sel!(ideConnectorsBack:), "").or_else(|| find(page(), of, SERVICE));
    if let Some(control) = beside {
        control.scrollRectToVisible(control.bounds());
    }
    shown
}
