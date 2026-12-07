//! What the file list shows while its folder is gone, as when it was renamed, moved or deleted on disk.

use std::path::Path;

use ide_ui_common::panel::{EmptyState, empty_state};
use ide_ui_common::util::{activate, ns};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSUserInterfaceItemIdentification, NSView};
use splat_i18n::t;

/// The identifier of the note, by which it is found again on the page.
const NOTE: &str = "ideFilesFolderGone";

/// Shows on `page` that the folder `root` is gone, or takes the note away again once `gone` is false.
pub(crate) fn show(mtm: MainThreadMarker, page: &NSView, root: &Path, gone: bool) {
    match (note_on(page), gone) {
        (Some(note), false) => note.removeFromSuperview(),
        (None, true) => page.addSubview(&note(mtm, page, root)),
        _ => {}
    }
}

/// The note `page` shows, if any.
fn note_on(page: &NSView) -> Option<objc2::rc::Retained<NSView>> {
    page.subviews()
        .iter()
        // Not `isEqualToString:`: AppKit's own subviews may carry Swift strings, whose answer objc2 refuses.
        .find(|view| view.identifier().is_some_and(|id| id.to_string() == NOTE))
}

/// The note over all of `page`, which follows its size: the page may be the list's scroll view, which places its
/// subviews by their frames.
fn note(mtm: MainThreadMarker, page: &NSView, root: &Path) -> objc2::rc::Retained<NSView> {
    let path = root.display().to_string();
    let state = empty_state(
        mtm,
        EmptyState {
            symbol: "questionmark.folder",
            title: t("Ordner nicht gefunden"),
            detail: &path,
            width: ide_ui_common::style::EXPLANATION_WIDTH,
            semibold: false,
            button: None,
        },
    );
    let cover = NSView::new(mtm);
    cover.setFrame(page.bounds());
    cover.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    cover.setIdentifier(Some(&ns(NOTE)));
    cover.addSubview(&state);
    state.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        state.centerXAnchor().constraintEqualToAnchor(&cover.centerXAnchor()),
        state
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&cover.centerYAnchor(), -40.0),
        state
            .leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&cover.leadingAnchor(), 16.0),
        state
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cover.trailingAnchor(), -16.0),
    ]);
    cover
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
