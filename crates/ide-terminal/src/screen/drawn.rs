//! The rows of the last snapshot, which the next one shares where neither a row nor the colours changed, so a frame
//! costs the screen's lock only the rows that did.

use std::collections::HashMap;
use std::sync::Arc;

use ide_vt::cell::{CellFlags as VtFlags, Row};
use ide_vt::grid::RowVersion;
use ide_vt::style::Attrs;
use ide_vt::term::Modes;

use super::{Own, flags};
use crate::snapshot::{Cell, CellFlags, Palette, SharedRow};

/// Which row was drawn: the screens number their rows each on their own, so the alternate screen's are told apart;
/// none for a line of the view that has no row.
type Key = Option<(bool, RowVersion)>;

/// What a row's look depends on besides the row.
#[derive(Debug, PartialEq)]
struct Look {
    palette: Palette,
    /// The colours the program changed.
    changes: Vec<Option<(u8, u8, u8)>>,
    columns: usize,
}

/// The rows of the last snapshot as they were drawn in one look.
#[derive(Debug, Default)]
pub(crate) struct Drawn {
    look: Option<Look>,
    rows: HashMap<Key, SharedRow>,
}

impl Drawn {
    /// Lets go of rows drawn in another look than this.
    fn follow(&mut self, palette: &Palette, changes: &[Option<(u8, u8, u8)>], columns: usize) {
        let same = self
            .look
            .as_ref()
            .is_some_and(|look| look.columns == columns && look.palette == *palette && look.changes == changes);
        if !same {
            self.rows.clear();
            self.look = Some(Look {
                palette: palette.clone(),
                changes: changes.to_vec(),
                columns,
            });
        }
    }
}

impl Own {
    /// The rows the view shows, `shown` naming their global lines where some are left out.
    pub(super) fn draw_rows(&mut self, palette: &Palette, shown: Option<&[u64]>) -> Vec<SharedRow> {
        let mut drawn = std::mem::take(&mut self.drawn);
        let size = self.terminal.size();
        drawn.follow(palette, self.terminal.color_changes(), size.columns);
        let mut before = std::mem::take(&mut drawn.rows);
        let grid = self.terminal.grid();
        let alternate = self.terminal.modes().contains(Modes::ALT_SCREEN);
        let rows = (0..size.lines)
            .map(|line| {
                let global = match shown {
                    Some(shown) => shown.get(line).copied(),
                    None => Some(grid.global_of_view(line)),
                };
                let key = global
                    .and_then(|global| grid.version_global(global))
                    .map(|version| (alternate, version));
                let row = drawn.rows.entry(key).or_insert_with(|| {
                    before
                        .remove(&key)
                        .unwrap_or_else(|| match global.and_then(|global| grid.row_global(global)) {
                            Some(row) => self.draw_row(palette, &row),
                            None => vec![blank(palette); size.columns].into(),
                        })
                });
                row.clone()
            })
            .collect();
        self.drawn = drawn;
        rows
    }

    /// Lets go of the last snapshot's rows, as once nothing draws the screen any more.
    pub(crate) fn forget_drawn(&mut self) {
        self.drawn = Drawn::default();
    }

    fn draw_row(&self, palette: &Palette, row: &Row) -> SharedRow {
        let cells = row.cells.iter().enumerate().map(|(column, cell)| {
            let style = self.terminal.cell_style(row, cell.style);
            let mut fg = self.foreground(palette, style.fg, style.attrs);
            let mut bg = self.background(palette, style.bg);
            if style.attrs.contains(Attrs::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            // kitty's image placeholder shows its image, not a glyph, and its diacritics number its part (E27).
            let placeholder = cell.c == ide_vt::term::PLACEHOLDER;
            let extra = cell.flags.contains(VtFlags::EXTRA).then(|| row.extra(column)).flatten();
            Cell {
                ch: if placeholder { ' ' } else { cell.c },
                zero_width: extra
                    .filter(|_| !placeholder)
                    .map(|e| e.zero_width.chars().collect())
                    .unwrap_or_default(),
                fg,
                bg,
                underline_color: style.underline.map(|c| self.background(palette, c)),
                flags: flags(cell.flags, style.attrs),
                hyperlink: extra
                    .and_then(|e| e.link.as_ref())
                    .map(|link| Arc::from(link.uri.as_str())),
            }
        });
        cells.collect()
    }
}

/// A cell of a line of the view that has no row.
fn blank(palette: &Palette) -> Cell {
    Cell {
        ch: ' ',
        zero_width: Vec::new(),
        fg: palette.foreground,
        bg: palette.background,
        underline_color: None,
        flags: CellFlags::default(),
        hyperlink: None,
    }
}

#[cfg(test)]
mod tests;
