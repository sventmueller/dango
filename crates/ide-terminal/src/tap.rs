//! A copy of the program's output as it came from the PTY, for a server that relays it to attached clients (E290).

use std::sync::Arc;

/// Hears every batch of the program's raw output on the reader thread, before the emulator parses it; it must not
/// block.
#[derive(Clone)]
pub struct Tap(Arc<Hear>);

type Hear = dyn Fn(&[u8]) + Send + Sync;

impl Tap {
    pub fn new(hear: impl Fn(&[u8]) + Send + Sync + 'static) -> Tap {
        Tap(Arc::new(hear))
    }

    pub(crate) fn hear(&self, bytes: &[u8]) {
        (self.0)(bytes);
    }
}

impl std::fmt::Debug for Tap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tap")
    }
}

/// What a terminal whose program runs elsewhere, in the server, knows of that program: the view's own PTY only holds
/// the program that joins it to the server, so the session asks this instead of its PTY.
pub trait Front: Send + Sync {
    fn foreground(&self) -> crate::Foreground;
    fn reads_password(&self) -> bool;
    /// The process number of the program where it runs, when that is this machine and known.
    fn pid(&self) -> Option<u32> {
        None
    }

    /// The name of the program where it runs, which the activity shows in place of the program that relays it.
    fn label(&self) -> Option<String> {
        None
    }

    /// Ends the program where it runs, as stopping the session's process does.
    fn stop(&self) {}
}

/// The [`Front`] of a session whose program runs in the server.
#[derive(Clone)]
pub struct Relayed(pub Arc<dyn Front>);

impl std::fmt::Debug for Relayed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Relayed")
    }
}

impl crate::InputModes {
    /// The sequences that put a fresh terminal into these modes, sent ahead of replayed output so a client that attaches
    /// mid-way reads keys, mouse and paste as the program expects.
    pub fn restoring(&self) -> Vec<u8> {
        use crate::input::{MouseEncoding, MouseTracking};
        let mut out = String::new();
        let mut set = |on: bool, sequence: &str| {
            if on {
                out.push_str(sequence);
            }
        };
        set(self.alternate_screen, "\x1b[?1049h");
        set(self.app_cursor, "\x1b[?1h");
        set(self.app_keypad, "\x1b=");
        set(self.newline, "\x1b[20h");
        set(self.bracketed_paste, "\x1b[?2004h");
        set(self.focus_reporting, "\x1b[?1004h");
        set(self.alternate_scroll, "\x1b[?1007h");
        set(self.mouse == MouseTracking::Clicks, "\x1b[?1000h");
        set(self.mouse == MouseTracking::ButtonMotion, "\x1b[?1002h");
        set(self.mouse == MouseTracking::AnyMotion, "\x1b[?1003h");
        set(self.mouse_encoding == MouseEncoding::Utf8, "\x1b[?1005h");
        set(self.mouse_encoding == MouseEncoding::Sgr, "\x1b[?1006h");
        if self.kitty.0 != 0 {
            out.push_str(&format!("\x1b[>{}u", self.kitty.0));
        }
        out.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use crate::InputModes;
    use crate::input::{KittyFlags, MouseEncoding, MouseTracking};

    #[test]
    fn a_fresh_terminal_needs_nothing_and_a_full_screen_program_its_modes() {
        assert!(InputModes::default().restoring().is_empty());
        let modes = InputModes {
            alternate_screen: true,
            bracketed_paste: true,
            mouse: MouseTracking::ButtonMotion,
            mouse_encoding: MouseEncoding::Sgr,
            kitty: KittyFlags(1),
            ..InputModes::default()
        };
        assert_eq!(
            String::from_utf8(modes.restoring()).unwrap_or_default(),
            "\x1b[?1049h\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[>1u"
        );
    }
}
