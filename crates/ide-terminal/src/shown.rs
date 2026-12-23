//! What the screen is asked for and what it answers: scrolling, selections, matches and command blocks.

pub use ide_vt::term::{Block, BlockState, TypedLine};

/// How to scroll through the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scroll {
    /// By lines; positive towards older output.
    Lines(i32),
    /// One screen towards older output.
    PageUp,
    /// One screen towards newer output.
    PageDown,
    /// To the oldest line.
    Top,
    /// Back to the live screen.
    Bottom,
}

/// How a selection grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SelectionKind {
    /// Cell by cell.
    Simple,
    /// A rectangle.
    Block,
    /// Whole words, as after a double click.
    Word,
    /// Whole lines, as after a triple click.
    Line,
}

/// Which half of a cell the pointer is in, which decides whether the cell belongs to a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellSide {
    Left,
    Right,
}

/// What a search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Found {
    /// How many matches there are, at most 10 000.
    pub count: usize,
    /// Which one shows, from 0.
    pub current: Option<usize>,
}

/// A block with some of its lines in the view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownBlock {
    pub block: Block,
    /// The first and last view line it covers.
    pub lines: (usize, usize),
    /// The view line of its prompt, where that shows.
    pub prompt_line: Option<usize>,
    pub folded: bool,
    /// How many lines of output it has; for a collapsed block, how many it hides.
    pub output_lines: u64,
    /// The text of the line the command was typed on, for a header that stands in for it.
    pub heading: String,
}

/// What the view shows of the blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlocksView {
    /// The blocks in the view, top first.
    pub blocks: Vec<ShownBlock>,
    /// The block whose prompt scrolled off the top while its output still shows (F84).
    pub sticky: Option<ShownBlock>,
    /// The view lines with a bookmark.
    pub bookmarks: Vec<usize>,
    /// The block the block actions act on.
    pub current: Option<u64>,
}

/// A command that finished, with the end of its output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedBlock {
    pub block: Block,
    /// The last lines of its output, joined by line breaks.
    pub output: String,
}

/// Which text of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockPart {
    /// The command's output.
    Output,
    /// The command line.
    Command,
    /// Prompt, command and output.
    Whole,
}
