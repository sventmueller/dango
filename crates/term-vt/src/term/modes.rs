//! The modes a program switches on and off.

use crate::graphics::Screen;

/// A set of modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Modes(pub u32);

#[expect(missing_docs, reason = "the names are the modes'")]
impl Modes {
    pub const SHOW_CURSOR: Modes = Modes(1);
    pub const APP_CURSOR: Modes = Modes(1 << 1);
    pub const APP_KEYPAD: Modes = Modes(1 << 2);
    pub const MOUSE_CLICK: Modes = Modes(1 << 3);
    pub const MOUSE_DRAG: Modes = Modes(1 << 4);
    pub const MOUSE_MOTION: Modes = Modes(1 << 5);
    pub const FOCUS: Modes = Modes(1 << 6);
    pub const BRACKETED_PASTE: Modes = Modes(1 << 7);
    pub const SGR_MOUSE: Modes = Modes(1 << 8);
    pub const UTF8_MOUSE: Modes = Modes(1 << 9);
    pub const ALTERNATE_SCROLL: Modes = Modes(1 << 10);
    pub const LINE_WRAP: Modes = Modes(1 << 11);
    pub const ORIGIN: Modes = Modes(1 << 12);
    pub const INSERT: Modes = Modes(1 << 13);
    pub const LINE_FEED_NEW_LINE: Modes = Modes(1 << 14);
    pub const ALT_SCREEN: Modes = Modes(1 << 15);
    pub const URGENCY: Modes = Modes(1 << 16);
    pub const SYNC: Modes = Modes(1 << 17);
    /// DECSDM: sixel images go to the top left without scrolling.
    pub const SIXEL_DISPLAY: Modes = Modes(1 << 18);
    /// xterm's 8452: the cursor stays right of a sixel image rather than going below it.
    pub const SIXEL_RIGHT: Modes = Modes(1 << 19);
    /// Every mouse reporting mode, of which one is on at most.
    pub const MOUSE: Modes = Modes((1 << 3) | (1 << 4) | (1 << 5));
}

impl Default for Modes {
    fn default() -> Modes {
        Modes(Modes::SHOW_CURSOR.0 | Modes::LINE_WRAP.0 | Modes::ALTERNATE_SCROLL.0)
    }
}

impl Modes {
    /// Whether all of `other` are on.
    pub fn contains(self, other: Modes) -> bool {
        self.0 & other.0 == other.0
    }

    /// Switches `other` on.
    pub fn insert(&mut self, other: Modes) {
        self.0 |= other.0;
    }

    /// Switches `other` off.
    pub fn remove(&mut self, other: Modes) {
        self.0 &= !other.0;
    }

    pub(crate) fn set(&mut self, other: Modes, on: bool) {
        if on {
            self.insert(other);
        } else {
            self.remove(other);
        }
    }

    /// The mode ANSI mode `number` (SM, RM, DECRQM) switches.
    pub(crate) fn ansi(number: u16) -> Option<Modes> {
        match number {
            4 => Some(Modes::INSERT),
            20 => Some(Modes::LINE_FEED_NEW_LINE),
            _ => None,
        }
    }

    /// The mode DEC private mode `number` (DECSET, DECRST, DECRQM) switches, where it is one of these.
    pub(crate) fn private(number: u16) -> Option<Modes> {
        match number {
            1 => Some(Modes::APP_CURSOR),
            6 => Some(Modes::ORIGIN),
            7 => Some(Modes::LINE_WRAP),
            25 => Some(Modes::SHOW_CURSOR),
            1000 => Some(Modes::MOUSE_CLICK),
            1002 => Some(Modes::MOUSE_DRAG),
            1003 => Some(Modes::MOUSE_MOTION),
            1004 => Some(Modes::FOCUS),
            1005 => Some(Modes::UTF8_MOUSE),
            1006 => Some(Modes::SGR_MOUSE),
            1007 => Some(Modes::ALTERNATE_SCROLL),
            1042 => Some(Modes::URGENCY),
            1049 => Some(Modes::ALT_SCREEN),
            80 => Some(Modes::SIXEL_DISPLAY),
            2004 => Some(Modes::BRACKETED_PASTE),
            2026 => Some(Modes::SYNC),
            8452 => Some(Modes::SIXEL_RIGHT),
            _ => None,
        }
    }

    /// The screen in use.
    pub(crate) fn screen(self) -> Screen {
        if self.contains(Modes::ALT_SCREEN) {
            Screen::Alternate
        } else {
            Screen::Main
        }
    }
}
