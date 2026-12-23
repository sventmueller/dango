//! The self-test's hooks of `api.rs`: keys as AppKit delivers them, pastes from a private pasteboard, and the screen as
//! text.

use ide_terminal::{Foreground, PasteAction, Point, Rgb};
use objc2::{DefinedClass, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSPasteboard, NSTextInputClient};
use objc2_foundation::{NSPoint, NSRange, NSRect};

use crate::view::TerminalView;
use ide_ui_common::util::ns;

/// The key code of `c` on a US keyboard, and whether it needs Shift.
fn us_key(c: char) -> (u16, bool) {
    const LETTERS: [u16; 26] = [
        0x00, 0x0b, 0x08, 0x02, 0x0e, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2e, 0x2d, 0x1f, 0x23, 0x0c, 0x0f,
        0x01, 0x11, 0x20, 0x09, 0x0d, 0x07, 0x10, 0x06,
    ];
    const DIGITS: [u16; 10] = [0x1d, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1a, 0x1c, 0x19];
    const OTHERS: [(char, char, u16); 11] = [
        ('-', '_', 0x1b),
        ('=', '+', 0x18),
        ('[', '{', 0x21),
        (']', '}', 0x1e),
        ('\\', '|', 0x2a),
        (';', ':', 0x29),
        ('\'', '"', 0x27),
        (',', '<', 0x2b),
        ('.', '>', 0x2f),
        ('/', '?', 0x2c),
        ('`', '~', 0x32),
    ];
    const SHIFTED_DIGITS: &str = ")!@#$%^&*(";
    let index = |base: char, from: char| usize::try_from(u32::from(base) - u32::from(from)).unwrap_or(0);
    match c {
        'a'..='z' => (LETTERS[index(c, 'a')], false),
        'A'..='Z' => (LETTERS[index(c, 'A')], true),
        '0'..='9' => (DIGITS[index(c, '0')], false),
        ' ' => (0x31, false),
        '\r' | '\n' => (0x24, false),
        _ => {
            if let Some(digit) = SHIFTED_DIGITS.chars().position(|d| d == c) {
                return (DIGITS[digit], true);
            }
            OTHERS
                .iter()
                .find_map(|&(plain, shifted, code)| {
                    (c == plain)
                        .then_some((code, false))
                        .or((c == shifted).then_some((code, true)))
                })
                .unwrap_or((0x00, false))
        }
    }
}

impl TerminalView {
    /// Presses the key `code` that types `characters` with `modifiers`, through `keyDown:` as AppKit would.
    pub fn press(&self, code: u16, characters: &str, ignoring: &str, modifiers: NSEventModifierFlags) {
        let window = self.window().map_or(0, |window| window.windowNumber());
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::ZERO,
            modifiers,
            0.0,
            window,
            None,
            &ns(characters),
            &ns(ignoring),
            false,
            code,
        );
        if let Some(event) = event {
            // SAFETY: `keyDown:` takes the event, which lives for the call.
            let () = unsafe { msg_send![self, keyDown: &*event] };
        }
    }

    /// Types `text` key by key, as on a US keyboard.
    pub fn type_text(&self, text: &str) {
        for c in text.chars() {
            let (code, shift) = us_key(c);
            let modifiers = if shift {
                NSEventModifierFlags::Shift
            } else {
                NSEventModifierFlags::empty()
            };
            let typed = c.to_string();
            self.press(code, &typed, &typed, modifiers);
        }
    }

    /// The shell's process number.
    pub fn shell(&self) -> Option<u32> {
        self.with_session(ide_terminal::Session::pid)
    }

    /// What runs in front in the terminal.
    pub fn foreground(&self) -> Foreground {
        self.with_session(ide_terminal::Session::foreground)
            .unwrap_or(Foreground::Unknown)
    }

    /// Commits `text` as an input method does at the end of a composition.
    pub fn commit(&self, text: &str) {
        let none = NSRange::new(crate::held::input::NOT_FOUND, 0);
        // SAFETY: An NSString is one of the two types the method takes.
        unsafe { self.insertText_replacementRange(&ns(text), none) };
    }
}

/// Presses or lets go of the modifier key `code` so that `flags` are held, through `flagsChanged:`.
pub(crate) fn modifiers(view: &TerminalView, code: u16, flags: NSEventModifierFlags) {
    let window = view.window().map_or(0, |window| window.windowNumber());
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::FlagsChanged,
        NSPoint::ZERO,
        flags,
        0.0,
        window,
        None,
        &ns(""),
        &ns(""),
        false,
        code,
    );
    if let Some(event) = event {
        // SAFETY: `flagsChanged:` takes the event, which lives for the call.
        let () = unsafe { msg_send![view, flagsChanged: &*event] };
    }
}

/// The lines of the screen as the view shows them.
pub(crate) fn visible_lines(view: &TerminalView) -> Vec<String> {
    view.with_session(ide_terminal::Session::visible_text)
        .unwrap_or_default()
}

/// The longest the view's snapshots waited for the screen's lock and held it since this was asked last.
pub(crate) fn lock_times(view: &TerminalView) -> ide_terminal::LockTimes {
    view.with_session(ide_terminal::Session::take_lock_times)
        .unwrap_or_default()
}

/// How many prompts the shell has shown.
pub(crate) fn prompts(view: &TerminalView) -> usize {
    view.ivars().process.prompts()
}

/// Pastes what `pasteboard` holds as ⌘V would, and what it did with an image.
pub(crate) fn paste_image_from(view: &TerminalView, pasteboard: &NSPasteboard) -> Option<PasteAction> {
    view.ivars().process.paste_from(view, pasteboard)
}

/// Whether a bell rang in the terminal.
pub(crate) fn has_rung(view: &TerminalView) -> bool {
    view.ivars().bell.has_rung()
}

/// The lines of the screen as the view last took it for drawing.
pub(crate) fn drawn_lines(view: &TerminalView) -> Vec<String> {
    view.ivars().screen.snapshot().map_or_else(Vec::new, |screen| {
        screen
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| cell.ch)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    })
}

pub(crate) fn selection(view: &TerminalView) -> Option<String> {
    view.ivars().process.selected_text()
}

/// Whether a drag of `pasteboard` may end on the view, then what dropping it there does: whether it took it.
pub(crate) fn drop_pasteboard(view: &TerminalView, pasteboard: &NSPasteboard) -> (bool, bool) {
    (
        crate::clip::accepts(pasteboard),
        view.ivars().process.drop_from(view, pasteboard),
    )
}

/// Composes `text` as an input method does, with the caret after `selected` characters of it.
pub(crate) fn compose(view: &TerminalView, text: &str, selected: usize) {
    let none = NSRange::new(crate::held::input::NOT_FOUND, 0);
    // SAFETY: An NSString is one of the two types the method takes.
    unsafe { view.setMarkedText_selectedRange_replacementRange(&ns(text), NSRange::new(selected, 0), none) };
}

/// The range of the text being composed, as input methods ask for it.
pub(crate) fn composing(view: &TerminalView) -> Option<(usize, usize)> {
    let range = view.markedRange();
    view.hasMarkedText().then_some((range.location, range.length))
}

/// Where an input method would put its candidate window, in screen coordinates.
pub(crate) fn candidate_rect(view: &TerminalView) -> NSRect {
    // SAFETY: A null pointer asks for no actual range.
    unsafe { view.firstRectForCharacterRange_actualRange(NSRange::new(0, 0), std::ptr::null_mut()) }
}

/// How many pixels of the `cells` cells after the cursor differ from the first of them, as the view draws them.
pub(crate) fn ink_after_cursor(view: &TerminalView, cells: usize) -> usize {
    let Some(cursor) = view.ivars().screen.snapshot().map(|screen| screen.cursor.point) else {
        return 0;
    };
    let after = Point {
        line: cursor.line,
        column: cursor.column + 1,
    };
    let area = view.metrics().cell_rect(after, cells);
    let Some(bitmap) = view.bitmapImageRepForCachingDisplayInRect(area) else {
        return 0;
    };
    view.cacheDisplayInRect_toBitmapImageRep(area, &bitmap);
    let first = bitmap.colorAtX_y(0, 0);
    let mut differing = 0;
    for y in 0..bitmap.pixelsHigh() {
        for x in 0..bitmap.pixelsWide() {
            if bitmap.colorAtX_y(x, y) != first {
                differing += 1;
            }
        }
    }
    differing
}

/// How many lines the view is scrolled back into the history.
pub(crate) fn scrolled_back(view: &TerminalView) -> usize {
    view.ivars().screen.snapshot().map_or(0, |screen| screen.display_offset)
}

/// Sends the left button's `kind` of event at `location` in the view's coordinates with `flags`, as AppKit would.
pub(crate) fn mouse(view: &TerminalView, kind: NSEventType, location: NSPoint, flags: NSEventModifierFlags) {
    let Some(window) = view.window() else { return };
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        view.convertPoint_toView(location, None),
        flags,
        0.0,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    );
    let Some(event) = event else { return };
    // SAFETY: Each of these takes the event, which lives for the call.
    let () = unsafe {
        match kind {
            NSEventType::LeftMouseDown => msg_send![view, mouseDown: &*event],
            NSEventType::LeftMouseDragged => msg_send![view, mouseDragged: &*event],
            NSEventType::MouseMoved => msg_send![view, mouseMoved: &*event],
            _ => msg_send![view, mouseUp: &*event],
        }
    };
}

/// The middle of `point`'s cell in the view's coordinates.
pub(crate) fn cell_center(view: &TerminalView, point: Point) -> NSPoint {
    let cell = view.metrics().cell_rect(point, 1);
    NSPoint::new(
        cell.origin.x + cell.size.width / 2.0,
        cell.origin.y + cell.size.height / 2.0,
    )
}

/// The background the screen is drawn on now.
pub(crate) fn background(view: &TerminalView) -> Option<Rgb> {
    view.ivars().screen.snapshot().map(|screen| screen.background)
}
