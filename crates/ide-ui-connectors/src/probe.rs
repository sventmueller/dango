//! The self-test's one way into the page of connectors.

use ide_connectors::wire::{Connected, Hold, Step};
use objc2_app_kit::NSControl;

use crate::page::{ConnectSheet, ConnectorsPage};

/// Shows the connection `control` is for as one that `hold` holds back, until the page reads the server again; whether
/// `control` belongs to a connection.
pub fn show_hold(control: &NSControl, hold: Option<Hold>) -> bool {
    let page = control
        .target()
        .and_then(|target| target.downcast::<ConnectorsPage>().ok());
    page.is_some_and(|page| page.show_hold(control, hold))
}

/// Shows `connected` in its own view, until the page reads the server again; whether `control` belongs to the page.
pub fn show_connected(control: &NSControl, connected: Connected) -> bool {
    let page = control
        .target()
        .and_then(|target| target.downcast::<ConnectorsPage>().ok());
    page.map(|page| page.show_connected(connected)).is_some()
}

/// Takes `step` as the server's answer in the sheet `control` is on; whether `control` belongs to one.
pub fn answer(control: &NSControl, step: Step) -> bool {
    let sheet = control
        .target()
        .and_then(|target| target.downcast::<ConnectSheet>().ok());
    sheet.map(|sheet| sheet.answered(step)).is_some()
}
