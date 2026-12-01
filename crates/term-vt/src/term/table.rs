//! The style table of a terminal's two screens: every style a cell of either uses, by number, compacted when it
//! fills up.

use crate::cell::Row;
use crate::grid::Grid;
use crate::style::{Style, StyleId, Styles};

/// A style table this full after compacting freed too little to compact again at once.
const STYLES_CROWDED: usize = 7 * (1 << 16) / 8;

/// The styles of the cells of both screens.
#[derive(Debug, Default)]
pub(super) struct Table {
    styles: Styles,
    /// The number of the cursor's style, while it is known; SGR and anything that swaps the cursor forget it.
    cursor: Option<StyleId>,
    /// How many rows have to be written anew before a full style table is compacted again.
    compact_after: u64,
}

impl Table {
    pub(super) fn styles(&self) -> &Styles {
        &self.styles
    }

    /// The number of `style`, compacting the table when it is full; the default style while a table that is still
    /// full after compacting waits for a screen of rows to be written anew, as only that frees styles. `screens` are
    /// the screen in use and the other one.
    pub(super) fn id(&mut self, style: Style, screens: [&mut Grid; 2]) -> StyleId {
        if let Some(id) = self.styles.intern(style) {
            return id;
        }
        let written = screens[0].rows_written() + screens[1].rows_written();
        if written >= self.compact_after {
            let lines = screens[0].lines() as u64;
            self.compact(screens);
            self.compact_after = if self.styles.len() > STYLES_CROWDED {
                written + lines
            } else {
                0
            };
        }
        self.styles.intern(style).unwrap_or_default()
    }

    /// The number of the cursor's `style`, looked up once until `forget_cursor`.
    pub(super) fn cursor(&mut self, style: Style, screens: [&mut Grid; 2]) -> StyleId {
        if let Some(id) = self.cursor {
            return id;
        }
        let id = self.id(style, screens);
        self.cursor = Some(id);
        id
    }

    pub(super) fn forget_cursor(&mut self) {
        self.cursor = None;
    }

    /// Starts a new table, the old one handed back to read the rows numbered in it until `attach` renumbers them.
    pub(super) fn restart(&mut self) -> Styles {
        std::mem::take(self).styles
    }

    /// Numbers the cells of `row`, which carries a palette of its own, in this table.
    pub(super) fn attach(&mut self, row: &mut Row) {
        row.attach(&mut self.styles);
    }

    /// Keeps only the styles a cell of the screens still uses, and renumbers those cells; the history's pages get
    /// tables of their own first, so this costs a pass over the screens and the pages written since the last time,
    /// however long the history is.
    fn compact(&mut self, [grid, inactive]: [&mut Grid; 2]) {
        self.cursor = None;
        grid.freeze_history(&self.styles);
        inactive.freeze_history(&self.styles);
        let mut used = vec![false; self.styles.len()];
        for row in grid.rows().iter().chain(inactive.rows().iter()) {
            if row.has_palette() {
                continue;
            }
            for cell in &row.cells {
                used[usize::from(cell.style.0)] = true;
            }
            let (_, tail) = row.stored();
            used[usize::from(tail.0)] = true;
        }
        let (styles, map) = self.styles.compact(&used);
        let renumber = |row: &mut Row| {
            if !row.has_palette() {
                row.renumber_styles(&map);
            }
        };
        grid.rows_mut().for_each(renumber);
        inactive.rows_mut().for_each(renumber);
        self.styles = styles;
    }
}
