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
use crate::view::selftest_probe as hooks;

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
        hooks::modifiers(self, code, flags);
    }

    fn hand(&self) -> bool {
        crate::mouse::hand(self)
    }

    fn visible_lines(&self) -> Vec<String> {
        hooks::visible_lines(self)
    }

    fn lock_times(&self) -> LockTimes {
        hooks::lock_times(self)
    }

    fn prompts(&self) -> usize {
        hooks::prompts(self)
    }

    fn paste_image_from(&self, pasteboard: &NSPasteboard) -> Option<PasteAction> {
        hooks::paste_image_from(self, pasteboard)
    }

    fn take_focus(&self) {
        crate::presence::take_focus(self);
    }

    fn has_rung(&self) -> bool {
        hooks::has_rung(self)
    }

    fn drawn_lines(&self) -> Vec<String> {
        hooks::drawn_lines(self)
    }

    fn selection(&self) -> Option<String> {
        hooks::selection(self)
    }

    fn drop_pasteboard(&self, pasteboard: &NSPasteboard) -> (bool, bool) {
        hooks::drop_pasteboard(self, pasteboard)
    }

    fn compose(&self, text: &str, selected: usize) {
        hooks::compose(self, text, selected);
    }

    fn composing(&self) -> Option<(usize, usize)> {
        hooks::composing(self)
    }

    fn candidate_rect(&self) -> NSRect {
        hooks::candidate_rect(self)
    }

    fn ink_after_cursor(&self, cells: usize) -> usize {
        hooks::ink_after_cursor(self, cells)
    }

    fn scrolled_back(&self) -> usize {
        hooks::scrolled_back(self)
    }

    fn mouse(&self, kind: NSEventType, location: NSPoint, flags: NSEventModifierFlags) {
        hooks::mouse(self, kind, location, flags);
    }

    fn cell_center(&self, point: Point) -> NSPoint {
        hooks::cell_center(self, point)
    }

    fn background(&self) -> Option<Rgb> {
        hooks::background(self)
    }

    fn click_folded_hint(&self) -> bool {
        crate::blocks::click_folded_hint(self)
    }

    fn offer_shown(&self) -> Option<String> {
        crate::blocks::offer_shown(self)
    }

    fn click_offer(&self) -> bool {
        crate::blocks::click_offer(self)
    }

    fn camera_3d(&self) -> Option<CameraKind> {
        crate::view3d::camera_3d(self)
    }

    fn flat_point(&self, location: NSPoint) -> Option<NSPoint> {
        crate::view3d::flat_point(self, location)
    }
}
