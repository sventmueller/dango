//! The colours of the command typed at the shell's prompt without the input field (F92), as the input field draws
//! them.

use std::ops::Range;

use ide_terminal::{Point, Rgb};

use crate::palette::Theme;

/// What a part of the command is, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The program.
    Command,
    /// A subcommand its spec knows.
    Subcommand,
    Option,
    Variable,
    /// An operator between commands, such as `|` or `&&`.
    Operator,
}

/// The colour of `kind` in `theme`, kept readable on its background.
pub fn colour(theme: &Theme, kind: Kind) -> Rgb {
    let index = match kind {
        Kind::Command => 2,
        Kind::Subcommand => 6,
        Kind::Option => 4,
        Kind::Variable => 5,
        Kind::Operator => 3,
    };
    ansi(theme, index)
}

/// The colour of the underline under a command the shell cannot run.
pub fn error(theme: &Theme) -> Rgb {
    ansi(theme, 1)
}

fn ansi(theme: &Theme, index: usize) -> Rgb {
    theme.readable(theme.palette.ansi[index], theme.palette.background)
}

/// One part of the typed text: the characters it covers, its colour's kind, and whether the shell cannot run it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// The characters of the typed text, counted from its start.
    pub chars: Range<usize>,
    /// What colours it, where anything does.
    pub kind: Option<Kind>,
    /// The shell cannot run it, which a dashed red line under it says.
    pub unknown: bool,
}

/// The parts of the text typed between `start` and the cursor at `cursor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tint {
    /// Where the typed text starts.
    pub start: Point,
    /// Where the cursor was when the parts were found; they show only while it is still there.
    pub cursor: Point,
    pub spans: Vec<Span>,
}
