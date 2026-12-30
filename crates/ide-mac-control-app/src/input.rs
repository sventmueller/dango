//! Events of the keyboard and the pointer. Keys go to one process and no other; the pointer's events go where it is,
//! so whoever sends them has looked what lies there.

use std::time::Duration;

use ide_mac_control::keys::{Key, Keys};
use ide_mac_control::wire::{Button, Direction, Refused};
use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType,
    CGMouseButton, CGScrollEventUnit, CGWarpMouseCursorPosition,
};

use crate::layout;

const RETURN: u16 = 36;
const TAB: u16 = 48;
/// How long an app gets between two events, as fast as a quick typist.
const BETWEEN: Duration = Duration::from_millis(8);
const HELD: Duration = Duration::from_millis(40);
/// How many lines one step scrolls.
const LINES: i32 = 10;

fn source() -> Result<CFRetained<CGEventSource>, Refused> {
    CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok_or_else(none)
}

fn none() -> Refused {
    Refused::Failed {
        why: "macOS made no event".to_owned(),
    }
}

/// Whether the next event may go out.
pub(crate) type Still<'a> = &'a dyn Fn() -> Result<(), Refused>;

/// Types `text` in the process `pid` for as long as `still` says so, which hears whether a key before may have moved the
/// keyboard to another field.
pub(crate) fn text(pid: libc::pid_t, text: &str, still: &dyn Fn(bool) -> Result<(), Refused>) -> Result<(), Refused> {
    let source = source()?;
    let mut has_moved = false;
    for letter in text.replace("\r\n", "\n").chars() {
        still(has_moved)?;
        let (code, typed) = match letter {
            '\n' | '\r' => (RETURN, None),
            '\t' => (TAB, None),
            letter => (0, Some(letter)),
        };
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(Some(&source), code, down).ok_or_else(none)?;
            CGEvent::set_flags(Some(&event), CGEventFlags::empty());
            if let Some(letter) = typed {
                let mut units = [0u16; 2];
                let units = letter.encode_utf16(&mut units);
                let length = libc::c_ulong::try_from(units.len()).unwrap_or(0);
                // SAFETY: `units` holds that many UTF-16 units for the length of the call.
                unsafe { CGEvent::keyboard_set_unicode_string(Some(&event), length, units.as_ptr()) };
            }
            CGEvent::post_to_pid(pid, Some(&event));
        }
        // The next look at the field has to find the one the key led to.
        std::thread::sleep(if typed.is_none() { HELD } else { BETWEEN });
        has_moved |= typed.is_none();
    }
    Ok(())
}

/// Presses `keys` in the process `pid`.
pub(crate) fn press(pid: libc::pid_t, keys: Keys) -> Result<(), Refused> {
    let (code, shift) = match keys.key {
        Key::Named { code, .. } => (code, false),
        Key::Types(letter) => {
            let stroke = layout::stroke(letter).ok_or(Refused::Keys)?;
            (stroke.code, stroke.shift)
        }
    };
    let mut flags = CGEventFlags::empty();
    for (held, flag) in [
        (keys.cmd, CGEventFlags::MaskCommand),
        (keys.ctrl, CGEventFlags::MaskControl),
        (keys.alt, CGEventFlags::MaskAlternate),
        (keys.shift || shift, CGEventFlags::MaskShift),
    ] {
        if held {
            flags |= flag;
        }
    }
    let source = source()?;
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(Some(&source), code, down).ok_or_else(none)?;
        CGEvent::set_flags(Some(&event), flags);
        CGEvent::post_to_pid(pid, Some(&event));
        std::thread::sleep(BETWEEN);
    }
    Ok(())
}

/// The pointer, which goes back to where the user had it once this is dropped.
pub(crate) struct Pointer {
    source: CFRetained<CGEventSource>,
    before: Option<CGPoint>,
}

impl Pointer {
    pub(crate) fn take() -> Result<Pointer, Refused> {
        let before = CGEvent::new(None).map(|event| CGEvent::location(Some(&event)));
        Ok(Pointer {
            source: source()?,
            before,
        })
    }

    fn send(&self, kind: CGEventType, at: CGPoint, button: CGMouseButton, clicks: i64) -> Result<(), Refused> {
        let event = CGEvent::new_mouse_event(Some(&self.source), kind, at, button).ok_or_else(none)?;
        // Else it carries the modifiers the user holds this moment.
        CGEvent::set_flags(Some(&event), CGEventFlags::empty());
        if clicks > 0 {
            CGEvent::set_integer_value_field(Some(&event), CGEventField::MouseEventClickState, clicks);
        }
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
        Ok(())
    }

    fn go(&self, at: CGPoint) -> Result<(), Refused> {
        self.send(CGEventType::MouseMoved, at, CGMouseButton::Left, 0)?;
        std::thread::sleep(HELD);
        Ok(())
    }

    pub(crate) fn click(&self, at: CGPoint, button: Button, double: bool, still: Still<'_>) -> Result<(), Refused> {
        let (down, up, button) = match button {
            Button::Left => (
                CGEventType::LeftMouseDown,
                CGEventType::LeftMouseUp,
                CGMouseButton::Left,
            ),
            Button::Right => (
                CGEventType::RightMouseDown,
                CGEventType::RightMouseUp,
                CGMouseButton::Right,
            ),
        };
        self.go(at)?;
        for clicks in 1..=if double { 2 } else { 1 } {
            still()?;
            self.send(down, at, button, clicks)?;
            std::thread::sleep(HELD);
            self.send(up, at, button, clicks)?;
            std::thread::sleep(HELD);
        }
        Ok(())
    }

    /// Drags once `still` says so; where `goes_on` ends it on the way, what is dragged goes back to where it was.
    pub(crate) fn drag(
        &self,
        (from, to): (CGPoint, CGPoint),
        still: Still<'_>,
        goes_on: Still<'_>,
    ) -> Result<(), Refused> {
        const STEPS: u32 = 20;
        self.go(from)?;
        still()?;
        self.send(CGEventType::LeftMouseDown, from, CGMouseButton::Left, 1)?;
        std::thread::sleep(HELD);
        for step in 1..=STEPS {
            if let Err(why) = goes_on() {
                self.send(CGEventType::LeftMouseDragged, from, CGMouseButton::Left, 1)?;
                std::thread::sleep(HELD);
                self.send(CGEventType::LeftMouseUp, from, CGMouseButton::Left, 1)?;
                return Err(why);
            }
            let part = f64::from(step) / f64::from(STEPS);
            let at = CGPoint::new(from.x + (to.x - from.x) * part, from.y + (to.y - from.y) * part);
            self.send(CGEventType::LeftMouseDragged, at, CGMouseButton::Left, 1)?;
            std::thread::sleep(BETWEEN);
        }
        std::thread::sleep(HELD);
        self.send(CGEventType::LeftMouseUp, to, CGMouseButton::Left, 1)
    }

    pub(crate) fn scroll(
        &self,
        at: CGPoint,
        direction: Direction,
        steps: u32,
        still: Still<'_>,
    ) -> Result<(), Refused> {
        let (down, right) = match direction {
            Direction::Up => (LINES, 0),
            Direction::Down => (-LINES, 0),
            Direction::Left => (0, LINES),
            Direction::Right => (0, -LINES),
        };
        self.go(at)?;
        for _ in 0..steps {
            still()?;
            let event =
                CGEvent::new_scroll_wheel_event2(Some(&self.source), CGScrollEventUnit::Line, 2, down, right, 0);
            let event = event.ok_or_else(none)?;
            CGEvent::set_location(Some(&event), at);
            CGEvent::set_flags(Some(&event), CGEventFlags::empty());
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
            std::thread::sleep(HELD);
        }
        Ok(())
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        if let Some(before) = self.before {
            // A pointer that stays where it is does no harm.
            let _ = CGWarpMouseCursorPosition(before);
        }
    }
}
