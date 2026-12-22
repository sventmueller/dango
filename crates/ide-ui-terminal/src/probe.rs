//! The crate's one surface for the app's self-test: the terminal views it drives, what [`TerminalProbe`] reads of one
//! as plain data and does with it as AppKit would, and the palette. The hooks behind it live in each file's
//! `selftest_probe` module.

use std::path::PathBuf;

use ide_terminal::ratty::CameraKind;
use ide_terminal::{LockTimes, PasteAction, Point, Rgb};
use objc2::rc::Retained;
use objc2_app_kit::{NSEventModifierFlags, NSEventType, NSPasteboard};
use objc2_foundation::{NSPoint, NSRect};

use crate::TerminalView;

/// The view of the terminal opened last, by its number, and the number.
pub fn latest() -> Option<(u64, Retained<TerminalView>)> {
    let id = crate::host::latest_id()?;
    crate::find(id).map(|view| (id, view))
}

/// The terminal view with the number `id`, if it is open.
pub fn view(id: u64) -> Option<Retained<TerminalView>> {
    crate::find(id)
}

/// The file a ⌘-click at screen cell `point` of `view` looks for, resolved as the click resolves it.
pub fn link_target(view: &TerminalView, point: Point) -> Option<PathBuf> {
    crate::mouse::link_target(view, point)
}

/// The open command palette.
pub mod palette {
    pub use crate::palette::{drive, in_front, whereabouts};
}

/// What the self-test reads of a terminal view and does with it.
pub trait TerminalProbe {
    /// Presses or lets go of the modifier key `code` so that `flags` are held, through `flagsChanged:`.
    fn modifiers(&self, code: u16, flags: NSEventModifierFlags);
    /// Whether the view shows the pointing hand over a link.
    fn hand(&self) -> bool;
    /// The lines of the screen as the view shows them.
    fn visible_lines(&self) -> Vec<String>;
    /// The longest the view's snapshots waited for the screen's lock and held it since this was asked last.
    fn lock_times(&self) -> LockTimes;
    /// How many prompts the shell has shown.
    fn prompts(&self) -> usize;
    /// Pastes what `pasteboard` holds as ⌘V would, and what it did with an image.
    fn paste_image_from(&self, pasteboard: &NSPasteboard) -> Option<PasteAction>;
    /// Has the view take the focus as in a key window, which a self-test app that never activates does not get.
    fn take_focus(&self);
    /// Whether a bell rang in the terminal.
    fn has_rung(&self) -> bool;
    /// The lines of the screen as the view last took it for drawing.
    fn drawn_lines(&self) -> Vec<String>;
    /// The selected text.
    fn selection(&self) -> Option<String>;
    /// Whether a drag of `pasteboard` may end on the view, then what dropping it there does: whether it took it.
    fn drop_pasteboard(&self, pasteboard: &NSPasteboard) -> (bool, bool);
    /// Composes `text` as an input method does, with the caret after `selected` characters of it.
    fn compose(&self, text: &str, selected: usize);
    /// The range of the text being composed, as input methods ask for it.
    fn composing(&self) -> Option<(usize, usize)>;
    /// Where an input method would put its candidate window, in screen coordinates.
    fn candidate_rect(&self) -> NSRect;
    /// How many pixels of the `cells` cells after the cursor differ from the first of them, as the view draws them.
    fn ink_after_cursor(&self, cells: usize) -> usize;
    /// How many lines the view is scrolled back into the history.
    fn scrolled_back(&self) -> usize;
    /// Sends the left button's `kind` of event at `location` in the view's coordinates with `flags`, as AppKit would.
    fn mouse(&self, kind: NSEventType, location: NSPoint, flags: NSEventModifierFlags);
    /// The middle of `point`'s cell in the view's coordinates.
    fn cell_center(&self, point: Point) -> NSPoint;
    /// The background the screen is drawn on now.
    fn background(&self) -> Option<Rgb>;
    /// Clicks the line of hidden lines of the first folded block; whether it was there to click.
    fn click_folded_hint(&self) -> bool;
    /// What the offer at a failed block says while it shows.
    fn offer_shown(&self) -> Option<String>;
    /// Clicks the offer at a failed block; whether it showed.
    fn click_offer(&self) -> bool;
    /// The kind of camera the window puts over the program's; none while the program's own shows.
    fn camera_3d(&self) -> Option<CameraKind>;
    /// Where `location` in the view lies in the terminal as it shows flat, as the mouse finds it.
    fn flat_point(&self, location: NSPoint) -> Option<NSPoint>;
}

impl TerminalProbe for TerminalView {
    fn modifiers(&self, code: u16, flags: NSEventModifierFlags) {
        TerminalView::modifiers(self, code, flags);
    }

    fn hand(&self) -> bool {
        TerminalView::hand(self)
    }

    fn visible_lines(&self) -> Vec<String> {
        TerminalView::visible_lines(self)
    }

    fn lock_times(&self) -> LockTimes {
        TerminalView::lock_times(self)
    }

    fn prompts(&self) -> usize {
        TerminalView::prompts(self)
    }

    fn paste_image_from(&self, pasteboard: &NSPasteboard) -> Option<PasteAction> {
        TerminalView::paste_image_from(self, pasteboard)
    }

    fn take_focus(&self) {
        TerminalView::take_focus(self);
    }

    fn has_rung(&self) -> bool {
        TerminalView::has_rung(self)
    }

    fn drawn_lines(&self) -> Vec<String> {
        TerminalView::drawn_lines(self)
    }

    fn selection(&self) -> Option<String> {
        TerminalView::selection(self)
    }

    fn drop_pasteboard(&self, pasteboard: &NSPasteboard) -> (bool, bool) {
        TerminalView::drop_pasteboard(self, pasteboard)
    }

    fn compose(&self, text: &str, selected: usize) {
        TerminalView::compose(self, text, selected);
    }

    fn composing(&self) -> Option<(usize, usize)> {
        TerminalView::composing(self)
    }

    fn candidate_rect(&self) -> NSRect {
        TerminalView::candidate_rect(self)
    }

    fn ink_after_cursor(&self, cells: usize) -> usize {
        TerminalView::ink_after_cursor(self, cells)
    }

    fn scrolled_back(&self) -> usize {
        TerminalView::scrolled_back(self)
    }

    fn mouse(&self, kind: NSEventType, location: NSPoint, flags: NSEventModifierFlags) {
        TerminalView::mouse(self, kind, location, flags);
    }

    fn cell_center(&self, point: Point) -> NSPoint {
        TerminalView::cell_center(self, point)
    }

    fn background(&self) -> Option<Rgb> {
        TerminalView::background(self)
    }

    fn click_folded_hint(&self) -> bool {
        TerminalView::click_folded_hint(self)
    }

    fn offer_shown(&self) -> Option<String> {
        TerminalView::offer_shown(self)
    }

    fn click_offer(&self) -> bool {
        TerminalView::click_offer(self)
    }

    fn camera_3d(&self) -> Option<CameraKind> {
        TerminalView::camera_3d(self)
    }

    fn flat_point(&self, location: NSPoint) -> Option<NSPoint> {
        TerminalView::flat_point(self, location)
    }
}
