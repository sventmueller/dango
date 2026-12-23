//! A terminal view's grid: its size and the label that shows it.

pub(crate) mod model;

use std::cell::OnceCell;

use ide_terminal::Size;
use objc2::rc::Retained;
use objc2_app_kit::NSTextField;

use self::model::GridSize;
use crate::pace::Latest;

/// The grid's size and the label that shows it.
#[derive(Default)]
pub(crate) struct Grid {
    pub(crate) size: GridSize,
    pub(crate) label: OnceCell<Retained<NSTextField>>,
    /// Counts the times the label showed, so that only the last one hides it.
    pub(crate) shown: Latest,
}

impl Grid {
    /// The size the program was told last.
    pub(crate) fn size(&self) -> Option<Size> {
        self.size.get()
    }
}
