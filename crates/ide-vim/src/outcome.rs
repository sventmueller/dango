//! What Vim tells the editor: its mode, the changes of the text and what else the editor does.

use crate::Note;

/// The mode the keys are in, as the status bar shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Keys move and run operators.
    Normal,
    /// Keys type text.
    Insert,
    /// Keys replace the characters under the cursor.
    Replace,
    /// A stretch of characters is selected.
    Visual,
    /// Whole lines are selected.
    VisualLine,
    /// A block of columns is selected.
    VisualBlock,
    /// A search pattern or an Ex command is being typed after `/`, `?` or `:`.
    Prompt,
}

/// A change of the text: the characters from `start` to `end`, each a line and a column in characters counted from 0,
/// make way for `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    /// Where the replaced characters begin.
    pub start: (usize, usize),
    /// Where they end, not included.
    pub end: (usize, usize),
    /// What takes their place.
    pub text: String,
}

/// What the editor does for Vim beyond replacing text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Undo this many steps of the editor's history.
    Undo(usize),
    /// Redo this many steps.
    Redo(usize),
    /// Save the file, as `:w` asks.
    Save,
    /// Close the editor's document and ask about unsaved changes as ⌘W does, as `:q` asks.
    Close,
    /// Close the editor's document and give its unsaved changes up, as `:q!` asks.
    Discard,
    /// Save the file and close the document once it is written, as `:wq` asks; with `false` only when it has unsaved
    /// changes, and else close it as it is, as `:x` asks.
    SaveAndClose(bool),
    /// Say this in the status bar, such as a command Vim does not support here.
    Note(Note),
    /// Mark the match from the first place to the second, not included, each a line and a column in characters, or
    /// none after `:noh`.
    Highlight(Option<((usize, usize), (usize, usize))>),
    /// Put this text on the system clipboard, which a command wrote into `"+` or `"*`, or into the unnamed register
    /// while it is the clipboard.
    Copy(String),
    /// Indent these lines, counted from 0, by this many levels, or take as many away when negative, with the
    /// editor's own rule for a level; `modalkit` leaves indenting to its user.
    Indent(std::ops::Range<usize>, isize),
    /// Indent these lines anew by the editor's rule, as `=` asks.
    Reindent(std::ops::Range<usize>),
}

/// What a key or a run of keys did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The changes of the text, in the order they apply.
    pub replacements: Vec<Replacement>,
    /// What else the editor does.
    pub effects: Vec<Effect>,
}
