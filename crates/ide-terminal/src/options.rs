//! What a session starts with: its program, its size and its settings.

use std::path::PathBuf;
use std::time::Duration;

use crate::integration;
use crate::snapshot::Palette;

/// What runs in the terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// The user's shell as a login shell, with shell integration for zsh, bash and fish.
    LoginShell(PathBuf),
    /// A program with its arguments, run as it is.
    Command { program: PathBuf, args: Vec<String> },
    /// `ssh` with its arguments, taking the shell integration to the other host where both integrations are on (F89).
    Ssh(Vec<String>),
}

/// The size of the terminal in cells and of one cell in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    pub columns: u16,
    pub lines: u16,
    /// Width of a cell in pixels.
    pub cell_width: u16,
    /// Height of a cell in pixels.
    pub cell_height: u16,
}

impl Default for Size {
    fn default() -> Size {
        Size {
            columns: 80,
            lines: 24,
            cell_width: 8,
            cell_height: 16,
        }
    }
}

impl Size {
    pub(crate) fn grid(self) -> ide_vt::Size {
        ide_vt::Size {
            columns: usize::from(self.columns),
            lines: usize::from(self.lines),
        }
    }

    /// The size the PTY is told, whose pixel sizes must stay within 16 bits.
    pub(crate) fn winsize(self) -> libc::winsize {
        let columns = self.columns.max(2);
        let lines = self.lines.max(1);
        libc::winsize {
            ws_row: lines,
            ws_col: columns,
            ws_xpixel: columns.saturating_mul(self.cell_width.min(u16::MAX / columns)),
            ws_ypixel: lines.saturating_mul(self.cell_height.min(u16::MAX / lines)),
        }
    }

    pub(crate) fn pixels(self) -> (u32, u32) {
        (
            u32::from(self.columns) * u32::from(self.cell_width),
            u32::from(self.lines) * u32::from(self.cell_height),
        )
    }
}

/// How a session starts.
#[derive(Debug, Clone)]
pub struct Options {
    pub program: Program,
    pub cwd: PathBuf,
    pub size: Size,
    /// How many lines of history it keeps, at most `MAX_SCROLLBACK`.
    pub scrollback: usize,
    /// Where the shell integration scripts are written; `None` turns shell integration off.
    pub shell_integration: Option<PathBuf>,
    /// The shell integration's `ssh` takes it to the shell on the other host (F89).
    pub ssh_integration: bool,
    pub palette: Palette,
    /// Programs may read the pasteboard (OSC 52); off by default because any program, also one on a remote host, could
    /// read whatever was copied.
    pub allow_clipboard_read: bool,
    /// Programs may switch on the kitty keyboard protocol.
    pub kitty_keyboard: bool,
    /// How long closing waits at each step before it escalates: hang-up, SIGTERM, SIGKILL.
    pub close_grace: Duration,
    /// The text of an earlier session in this place, shown above the program's first output (F71).
    pub restored: Vec<String>,
    /// Hears the program's raw output.
    pub tap: Option<crate::tap::Tap>,
    /// Where the program runs in the server, what is known of it there.
    pub relayed: Option<crate::tap::Relayed>,
}

impl Options {
    /// The user's login shell in `cwd`, with shell integration and the defaults.
    pub fn new(cwd: impl Into<PathBuf>) -> Options {
        Options {
            program: Program::LoginShell(ide_core::shell_env::user_shell()),
            cwd: cwd.into(),
            size: Size::default(),
            scrollback: 10_000,
            shell_integration: Some(integration::default_dir()),
            ssh_integration: true,
            palette: Palette::default(),
            allow_clipboard_read: false,
            kitty_keyboard: true,
            close_grace: Duration::from_secs(2),
            restored: Vec::new(),
            tap: None,
            relayed: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_sizes_stay_within_what_the_pty_can_hold() {
        let huge = Size {
            columns: 1000,
            lines: 500,
            cell_width: 200,
            cell_height: 300,
        };
        let window = huge.winsize();
        assert_eq!((window.ws_col, window.ws_row), (1000, 500));
        assert_eq!((window.ws_xpixel, window.ws_ypixel), (1000 * 65, 500 * 131));
        let tiny = Size {
            columns: 0,
            lines: 0,
            cell_width: 8,
            cell_height: 16,
        };
        assert_eq!((tiny.winsize().ws_col, tiny.winsize().ws_row), (2, 1));
    }
}
