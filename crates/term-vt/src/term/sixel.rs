//! Sixel images (E27, F24) written into cells at the cursor, or at the top left with DECSDM, and xterm's
//! XTSMGRAPHICS, which tells programs how many colour registers and how many pixels a sixel image may have.

use super::Terminal;
use super::modes::Modes;
use crate::graphics::sixel;
use crate::parser::Params;

/// The most pixels a side of a sixel image may have, as XTSMGRAPHICS reports it.
const MOST_SIDE: u32 = 4096;

impl Terminal {
    /// Shows the sixel `data` of `DCS params q`.
    pub(super) fn sixel(&mut self, params: &Params, data: &[u8]) {
        let slot = super::colors::BACKGROUND;
        let (r, g, b) = self.colors[slot].unwrap_or(self.base_colors[slot]);
        let Some(pixels) = sixel::decode(data, params.or(1, 0) == 1, [r, g, b]) else {
            return;
        };
        let size = [f64::from(pixels.width), f64::from(pixels.height)];
        let cell = (self.graphics.cell.0.max(1), self.graphics.cell.1.max(1));
        let columns = pixels.width.div_ceil(cell.0);
        let rows = pixels.height.div_ceil(cell.1);
        if self.modes.contains(Modes::SIXEL_DISPLAY) {
            let (line, column, pending) = (self.cursor.line, self.cursor.column, self.cursor.wrap_pending);
            (self.cursor.line, self.cursor.column) = (0, 0);
            let lines = u32::try_from(self.size.lines).unwrap_or(u32::MAX);
            self.image_into_cells(pixels, (columns, rows.min(lines)), size);
            (self.cursor.line, self.cursor.column, self.cursor.wrap_pending) = (line, column, pending);
        } else {
            let first = self.cursor.column;
            self.image_into_cells(pixels, (columns, rows), size);
            if !self.modes.contains(Modes::SIXEL_RIGHT) {
                self.cursor.column = first;
                self.linefeed();
            }
        }
    }

    /// XTSMGRAPHICS `CSI ? item ; action S`: the colour registers (1) and the sixel image size (2) can be read,
    /// reset and asked for their most, but not changed; ReGIS (3) is not there.
    pub(super) fn graphics_attributes(&mut self, item: u16, action: u16) {
        let answer = match (item, action) {
            (1, 1..=4) => format!("\x1b[?1;0;{}S", sixel::REGISTERS),
            (2, 1..=4) => format!("\x1b[?2;0;{MOST_SIDE};{MOST_SIDE}S"),
            (1 | 2, _) => format!("\x1b[?{item};2S"),
            _ => format!("\x1b[?{item};1S"),
        };
        self.reply(answer);
    }
}
