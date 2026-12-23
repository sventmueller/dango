//! Images written into cells (E27), as iTerm2 images and sixel are: each cell names the part of the image it shows,
//! so text written over a cell or erasing it takes that part away, and the parts move with their rows wherever
//! scrolling, the history and reflow take them. An image lasts while a cell names it.

use std::collections::HashSet;
use std::sync::Arc;

use super::Terminal;
use super::images::InView;
use crate::cell::{CellFlags, ImagePart};
use crate::graphics::{CellImage, Drawn, Graphics, Image, Pixels};
use crate::grid::Grid;

impl Terminal {
    /// Writes `pixels` into `columns` × `rows` cells from the cursor, drawn at `size` pixels from the top left of
    /// the first, and leaves the cursor after the image on its last row, as kitty and iTerm2 do.
    pub(super) fn image_into_cells(&mut self, pixels: Pixels, (columns, rows): (u32, u32), size: [f64; 2]) {
        self.graphics.sweep_cells([&self.grid, &self.inactive.grid]);
        let key = self.graphics.next_key();
        self.graphics.add(Image {
            key,
            id: 0,
            number: 0,
            pixels: Some(Arc::new(pixels)),
            animation: None,
        });
        let first = self.cursor.column;
        let width = usize::try_from(columns).unwrap_or(0).min(self.size.columns - first);
        let most = self.size.lines + self.grid.max_history();
        let rows = usize::try_from(rows).unwrap_or(usize::MAX).clamp(1, most.max(1));
        self.graphics.cell_images.push(CellImage { key, size });
        for row in 0..rows {
            if row > 0 {
                self.linefeed();
            }
            for column in 0..width {
                self.cursor.column = first + column;
                self.write_at_cursor(' ', CellFlags::default());
                let line = self.cursor.line;
                self.grid.row_mut(line).extra_mut(first + column).image = Some(ImagePart {
                    key,
                    row: u16::try_from(row).unwrap_or(u16::MAX),
                    column: u16::try_from(column).unwrap_or(u16::MAX),
                });
            }
        }
        self.cursor.column = (first + width).min(self.size.columns - 1);
        self.cursor.wrap_pending = false;
    }
}

impl Graphics {
    /// Forgets the images no cell of `screens` or their histories shows any more.
    fn sweep_cells(&mut self, screens: [&Grid; 2]) {
        if self.cell_images.is_empty() {
            return;
        }
        let mut referenced = HashSet::new();
        for grid in screens {
            let rows = grid
                .rows()
                .iter()
                .flat_map(|row| row.extras.iter().map(|(_, extra)| extra));
            for extra in rows.chain(grid.history().extras()) {
                if let Some(part) = extra.image {
                    referenced.insert(part.key);
                }
            }
        }
        self.sweep(&referenced);
    }
}

impl InView<'_> {
    /// The parts of images written into the cells of the rows in view, the cells of each image next to each other
    /// joined into one rectangle.
    pub(super) fn cell_image_parts(&self, drawn: &mut Vec<Drawn>) {
        if self.graphics.cell_images.is_empty() {
            return;
        }
        let top = self.grid.view_top();
        let mut runs: Vec<Run> = Vec::new();
        for line in 0..self.grid.lines() {
            let Some(extras) = self.grid.extras_in_all(top + line) else {
                continue;
            };
            if !extras.iter().any(|(_, extra)| extra.image.is_some()) {
                continue;
            }
            let line = isize::try_from(line).unwrap_or(0);
            let mut parts: Vec<(usize, ImagePart)> = extras
                .iter()
                .filter_map(|(column, extra)| Some((usize::from(*column), extra.image?)))
                .collect();
            parts.sort_unstable_by_key(|(column, _)| *column);
            let start = runs.len();
            for (column, part) in parts {
                let column = isize::try_from(column).unwrap_or(0);
                match runs[start..].last_mut() {
                    Some(run)
                        if run.key == part.key
                            && run.part.0 == part.row
                            && run.at.1 + run.cells.1 == column
                            && run.part.1 + u16::try_from(run.cells.1).unwrap_or(0) == part.column =>
                    {
                        run.cells.1 += 1;
                    }
                    _ => runs.push(Run {
                        key: part.key,
                        at: (line, column),
                        part: (part.row, part.column),
                        cells: (1, 1),
                    }),
                }
            }
        }
        let mut joined: Vec<Run> = Vec::new();
        for run in runs {
            let below = joined.iter_mut().find(|above| {
                above.key == run.key
                    && above.at.1 == run.at.1
                    && above.cells.1 == run.cells.1
                    && above.part.1 == run.part.1
                    && above.at.0 + above.cells.0 == run.at.0
                    && above.part.0 + u16::try_from(above.cells.0).unwrap_or(0) == run.part.0
            });
            match below {
                Some(above) => above.cells.0 += 1,
                None => joined.push(run),
            }
        }
        for run in joined {
            self.push_cell_run(drawn, &run);
        }
    }

    /// Draws the part of an image `run` stands for.
    fn push_cell_run(&self, drawn: &mut Vec<Drawn>, run: &Run) {
        let Some(image) = self.graphics.cell_images.iter().find(|image| image.key == run.key) else {
            return;
        };
        let Some(pixels) = self.graphics.image(run.key).and_then(|image| image.pixels.clone()) else {
            return;
        };
        let (cell_width, cell_height) = (f64::from(self.graphics.cell.0), f64::from(self.graphics.cell.1));
        let cells = [
            f64::from(run.part.1) * cell_width,
            f64::from(run.part.0) * cell_height,
            run.cells.1 as f64 * cell_width,
            run.cells.0 as f64 * cell_height,
        ];
        let left = cells[0];
        let right = (cells[0] + cells[2]).min(image.size[0]);
        let upper = cells[1];
        let lower = (cells[1] + cells[3]).min(image.size[1]);
        if right <= left || lower <= upper || image.size[0] <= 0.0 || image.size[1] <= 0.0 {
            return;
        }
        let (scale_x, scale_y) = (
            f64::from(pixels.width) / image.size[0],
            f64::from(pixels.height) / image.size[1],
        );
        drawn.push(Drawn {
            key: run.key,
            dest: [
                run.at.1 as f64 * cell_width,
                run.at.0 as f64 * cell_height,
                right - left,
                lower - upper,
            ],
            source: [
                left * scale_x,
                upper * scale_y,
                (right - left) * scale_x,
                (lower - upper) * scale_y,
            ],
            pixels,
            z: 0,
        });
    }
}

/// Cells next to each other that show adjoining parts of one image.
struct Run {
    key: u64,
    /// The view line and column of its first cell.
    at: (isize, isize),
    /// The row and column within the image's cells of its first cell.
    part: (u16, u16),
    /// Its rows and columns.
    cells: (isize, isize),
}

#[cfg(test)]
mod tests {
    use crate::graphics::Pixels;
    use crate::history::{WORK, Work};
    use crate::term::{Size, Terminal};

    #[test]
    fn an_image_no_cell_shows_goes_when_the_next_one_comes() {
        let mut terminal = Terminal::new(Size { columns: 10, lines: 4 }, 10);
        terminal.set_cell_pixels(10, 20);
        let image = || Pixels::new(10, 20, vec![0; 800]).unwrap();
        terminal.image_into_cells(image(), (1, 1), [10.0, 20.0]);
        terminal.advance(b"\x1b[2J\x1b[3J");
        terminal.image_into_cells(image(), (1, 1), [10.0, 20.0]);
        assert_eq!(terminal.graphics.images.len(), 1);
        assert_eq!(terminal.graphics.cell_images.len(), 1);
        terminal.advance(b"\x1b[?1049h");
        terminal.image_into_cells(image(), (1, 1), [10.0, 20.0]);
        assert_eq!(
            terminal.graphics.images.len(),
            2,
            "the main screen still shows the first"
        );
    }

    #[test]
    fn finding_the_images_in_cells_of_the_view_copies_no_row_of_the_history() {
        let mut terminal = Terminal::new(Size { columns: 10, lines: 4 }, 100);
        terminal.set_cell_pixels(10, 20);
        terminal.image_into_cells(Pixels::new(10, 20, vec![0; 800]).unwrap(), (1, 1), [10.0, 20.0]);
        terminal.advance(&b"\r\n".repeat(20));
        terminal.grid_mut().scroll_view(10);
        WORK.set(Work::default());
        assert!(terminal.visible_images().is_empty());
        assert_eq!(WORK.get().copies, 0, "with no image in view");
        terminal.grid_mut().scroll_view(100);
        WORK.set(Work::default());
        assert_eq!(terminal.visible_images().len(), 1);
        assert_eq!(WORK.get().copies, 0, "with one in view");
    }
}
