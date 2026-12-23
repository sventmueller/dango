//! The four faces of the terminal font, and which one a cell is drawn in.

use ide_terminal::CellFlags;

/// One of the four faces of the terminal font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// Upright and regular.
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Face {
    pub(crate) fn of(flags: CellFlags) -> Face {
        match (flags.contains(CellFlags::BOLD), flags.contains(CellFlags::ITALIC)) {
            (false, false) => Face::Regular,
            (true, false) => Face::Bold,
            (false, true) => Face::Italic,
            (true, true) => Face::BoldItalic,
        }
    }

    /// The position of the face in `Fonts`.
    pub fn index(self) -> usize {
        self as usize
    }
}
