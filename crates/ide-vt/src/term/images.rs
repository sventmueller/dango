//! What of the images shows in the view (E27): placements anchored to rows in view or above it, those placed relative
//! to them, and kitty's Unicode placeholders (U+10EEEE) written as text, each cell showing its part of a virtual
//! placement. Placements whose rows left the history go here too.

use std::collections::HashMap;
use std::ops::Range;

use super::Terminal;
use super::ratty::Ratty;
use crate::cell::Row;
use crate::color::Color;
use crate::graphics::{Anchor, Drawn, Graphics, Placement, Screen, diacritics};
use crate::grid::Grid;
use crate::style::Styles;

/// The character kitty's Unicode placeholders are written with.
pub const PLACEHOLDER: char = '\u{10EEEE}';
/// The most rows above the view whose placements may still reach into it.
const MOST_ABOVE: usize = 1000;

/// The row a placement's first shown row moves to when a region scrolls, and its cut there.
pub(super) type Shift = (usize, (u32, u32));

fn signed(value: usize) -> isize {
    isize::try_from(value).unwrap_or(isize::MAX)
}

/// A screen row from a line that is one, at or below the region's top.
fn row(line: isize) -> usize {
    usize::try_from(line).unwrap_or(0)
}

/// A placeholder cell as read from its colours and diacritics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placeholder {
    image: u32,
    placement: u32,
    row: u32,
    column: u32,
}

/// The screen in use as its view shows the images: what its cells and placements stand for.
pub(super) struct InView<'a> {
    pub(super) grid: &'a Grid,
    styles: &'a Styles,
    pub(super) graphics: &'a Graphics,
    screen: Screen,
}

impl Terminal {
    /// The images that show in the view, bottom first in their stacking order.
    pub fn visible_images(&self) -> Vec<Drawn> {
        let images = self.in_view().images();
        if let Some(share) = self.graphics.share.as_ref().filter(|_| !images.is_empty()) {
            share.shown();
        }
        images
    }

    pub(super) fn in_view(&self) -> InView<'_> {
        InView {
            grid: &self.grid,
            styles: self.table.styles(),
            graphics: &self.graphics,
            screen: self.modes.screen(),
        }
    }
}

impl InView<'_> {
    /// The images that show, bottom first in their stacking order.
    fn images(&self) -> Vec<Drawn> {
        if self.graphics.placements.is_empty() && self.graphics.cell_images.is_empty() {
            return Vec::new();
        }
        let lines_of = self.view_lines();
        let mut drawn = Vec::new();
        let mut positions: HashMap<(u64, u32), (isize, isize)> = HashMap::new();
        let screen = self.screen;
        for placement in &self.graphics.placements {
            if let Anchor::Cell {
                screen: on,
                serial,
                column,
            } = placement.anchor
                && on == screen
                && let Some(&line) = lines_of.get(&serial)
            {
                let column = isize::try_from(column).unwrap_or(0);
                let line = line - isize::try_from(placement.cut.0).unwrap_or(0);
                positions.insert((placement.image, placement.id), (line, column));
                self.push_drawn(&mut drawn, placement, line, column);
            }
        }
        self.placeholders(&mut drawn, &mut positions);
        self.cell_image_parts(&mut drawn);
        for _ in 0..8 {
            for placement in &self.graphics.placements {
                if let Anchor::Relative {
                    image,
                    placement: parent,
                    h,
                    v,
                } = placement.anchor
                    && !positions.contains_key(&(placement.image, placement.id))
                    && let Some(&(line, column)) = positions
                        .iter()
                        .find(|((key, id), _)| *key == image && (parent == 0 || *id == parent))
                        .map(|(_, at)| at)
                {
                    let at = (line + v as isize, column + h as isize);
                    positions.insert((placement.image, placement.id), at);
                    self.push_drawn(&mut drawn, placement, at.0, at.1);
                }
            }
        }
        drawn.sort_by_key(|image| (image.z, image.key));
        drawn
    }

    /// The view line of each row in view, and of the rows up to `MOST_ABOVE` above it that placements of the screen in
    /// use are anchored to, by serial; negative above.
    fn view_lines(&self) -> HashMap<u64, isize> {
        let grid = self.grid;
        let top = grid.view_top();
        let mut lines = HashMap::new();
        for line in 0..grid.lines() {
            if let Some(serial) = grid.serial_in_all(top + line) {
                lines.insert(serial, isize::try_from(line).unwrap_or(0));
            }
        }
        let screen = self.screen;
        let (mut above, mut reach) = (Vec::new(), 0);
        for placement in &self.graphics.placements {
            if let Anchor::Cell { screen: on, serial, .. } = placement.anchor
                && on == screen
                && !lines.contains_key(&serial)
            {
                above.push(serial);
                reach = reach.max(placement.rows);
            }
        }
        above.sort_unstable();
        above.dedup();
        let mut missing = above.len();
        let reach = usize::try_from(reach).unwrap_or(0).min(MOST_ABOVE).min(top);
        for back in 1..=reach {
            if missing == 0 {
                break;
            }
            #[cfg(test)]
            count(&ABOVE);
            if let Some(serial) = grid.serial_in_all(top - back)
                && above.binary_search(&serial).is_ok()
            {
                lines.insert(serial, -isize::try_from(back).unwrap_or(0));
                missing -= 1;
            }
        }
        lines
    }

    /// Adds `placement` with its top left at view `line` and `column` where its image has pixels and what is left
    /// of it after its cut rows reaches into the view.
    fn push_drawn(&self, drawn: &mut Vec<Drawn>, placement: &Placement, line: isize, column: isize) {
        let Some(pixels) = self
            .graphics
            .image(placement.image)
            .and_then(|image| image.pixels.clone())
        else {
            return;
        };
        let (cell_width, cell_height) = (f64::from(self.graphics.cell.0), f64::from(self.graphics.cell.1));
        let [x, y, width, height] = self.graphics.fitted(placement);
        let mut dest = [
            column as f64 * cell_width + x,
            line as f64 * cell_height + y,
            width,
            height,
        ];
        let [sx, sy, sw, sh] = placement.source.map(f64::from);
        let mut source = [sx, sy, sw, sh];
        if placement.cut != (0, 0) {
            let shown = (
                (line as f64 + f64::from(placement.cut.0)) * cell_height,
                (line as f64 + f64::from(placement.rows) - f64::from(placement.cut.1)) * cell_height,
            );
            let (upper, lower) = (dest[1].max(shown.0), (dest[1] + dest[3]).min(shown.1));
            if lower <= upper || dest[3] <= 0.0 {
                return;
            }
            let scale = source[3] / dest[3];
            source[1] += (upper - dest[1]) * scale;
            source[3] = (lower - upper) * scale;
            dest[1] = upper;
            dest[3] = lower - upper;
        }
        let bottom = self.grid.lines() as f64 * cell_height;
        if dest[1] >= bottom || dest[1] + dest[3] <= 0.0 || sw == 0.0 || sh == 0.0 {
            return;
        }
        drawn.push(Drawn {
            key: placement.image,
            pixels,
            dest,
            source,
            z: placement.z,
        });
    }

    /// The parts of virtual placements kitty's placeholder characters in view stand for; the top left of each
    /// virtual placement's placeholders goes into `positions` for placements relative to it.
    fn placeholders(&self, drawn: &mut Vec<Drawn>, positions: &mut HashMap<(u64, u32), (isize, isize)>) {
        let virtuals: Vec<&Placement> = self
            .graphics
            .placements
            .iter()
            .filter(|placement| placement.anchor == Anchor::Virtual)
            .collect();
        if virtuals.is_empty() {
            return;
        }
        let top = self.grid.view_top();
        for line in 0..self.grid.lines() {
            let Some(row) = self.grid.row_in_all(top + line) else {
                continue;
            };
            if !row.cells.iter().any(|cell| cell.c == PLACEHOLDER) {
                continue;
            }
            let mut previous: Option<Placeholder> = None;
            for (column, cell) in row.cells.iter().enumerate() {
                if cell.c != PLACEHOLDER {
                    previous = None;
                    continue;
                }
                let Some(here) = self.placeholder(&row, column, previous) else {
                    previous = None;
                    continue;
                };
                previous = Some(here);
                let Some(image) = self.graphics.by_id(here.image) else {
                    continue;
                };
                let Some(placement) = virtuals
                    .iter()
                    .find(|p| p.image == image.key && (here.placement == 0 || p.id == here.placement))
                else {
                    continue;
                };
                let (line, column) = (isize::try_from(line).unwrap_or(0), isize::try_from(column).unwrap_or(0));
                let back = |cells: u32| isize::try_from(cells).unwrap_or(0);
                let origin = (line - back(here.row), column - back(here.column));
                let known = positions.entry((placement.image, placement.id)).or_insert(origin);
                *known = (known.0.min(origin.0), known.1.min(origin.1));
                self.push_placeholder_cell(drawn, placement, here, (line, column));
            }
        }
    }

    /// What the placeholder at `column` of `row` stands for: the image id from the text colour and a third
    /// diacritic, the placement from the underline colour, row and column from the first two diacritics, where
    /// missing taken from `previous` as kitty's rules say.
    fn placeholder(&self, row: &Row, column: usize, previous: Option<Placeholder>) -> Option<Placeholder> {
        let style = row.style(row.cells[column].style, self.styles);
        let low = colour_number(style.fg)?;
        let placement = style.underline.and_then(colour_number).unwrap_or(0);
        let marks: Vec<u32> = row
            .extra(column)
            .map(|extra| extra.zero_width.chars().filter_map(diacritics::number).collect())
            .unwrap_or_default();
        let same = |p: &Placeholder| (p.image & 0x00ff_ffff) == low && p.placement == placement;
        let (row_number, column_number, high) = match (marks.first(), marks.get(1), marks.get(2)) {
            (None, ..) => {
                let p = previous.filter(same)?;
                (p.row, p.column + 1, p.image >> 24)
            }
            (Some(&r), None, _) => match previous.filter(|p| same(p) && p.row == r) {
                Some(p) => (r, p.column + 1, p.image >> 24),
                None => (r, 0, 0),
            },
            (Some(&r), Some(&c), None) => match previous.filter(|p| same(p) && p.row == r && p.column + 1 == c) {
                Some(p) => (r, c, p.image >> 24),
                None => (r, c, 0),
            },
            (Some(&r), Some(&c), Some(&h)) => (r, c, h),
        };
        Some(Placeholder {
            image: low | (high << 24),
            placement,
            row: row_number,
            column: column_number,
        })
    }

    /// Draws the part of `placement`'s fitted image that falls into the placeholder cell at view `at`.
    fn push_placeholder_cell(
        &self,
        drawn: &mut Vec<Drawn>,
        placement: &Placement,
        here: Placeholder,
        at: (isize, isize),
    ) {
        let Some(pixels) = self
            .graphics
            .image(placement.image)
            .and_then(|image| image.pixels.clone())
        else {
            return;
        };
        if here.row >= placement.rows || here.column >= placement.columns {
            return;
        }
        let (cell_width, cell_height) = (f64::from(self.graphics.cell.0), f64::from(self.graphics.cell.1));
        let fitted = self.graphics.fitted(&Placement {
            scaled: true,
            offset: (0, 0),
            ..placement.clone()
        });
        let cell = [
            f64::from(here.column) * cell_width,
            f64::from(here.row) * cell_height,
            cell_width,
            cell_height,
        ];
        let left = cell[0].max(fitted[0]);
        let right = (cell[0] + cell[2]).min(fitted[0] + fitted[2]);
        let upper = cell[1].max(fitted[1]);
        let lower = (cell[1] + cell[3]).min(fitted[1] + fitted[3]);
        if right <= left || lower <= upper {
            return;
        }
        let [sx, sy, sw, sh] = placement.source.map(f64::from);
        let (scale_x, scale_y) = (sw / fitted[2], sh / fitted[3]);
        drawn.push(Drawn {
            key: placement.image,
            pixels,
            dest: [
                at.1 as f64 * cell_width + (left - cell[0]),
                at.0 as f64 * cell_height + (upper - cell[1]),
                right - left,
                lower - upper,
            ],
            source: [
                sx + (left - fitted[0]) * scale_x,
                sy + (upper - fitted[1]) * scale_y,
                (right - left) * scale_x,
                (lower - upper) * scale_y,
            ],
            z: placement.z,
        });
    }

    /// The keys of the images that show.
    pub(super) fn shown(&self) -> Vec<u64> {
        let mut keys: Vec<u64> = self.images().iter().map(|image| image.key).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }
}

/// When to look for placements and 3D objects whose rows the history dropped.
#[derive(Debug, Default)]
pub(super) struct Anchors {
    /// How many rows the history had dropped when placements were last checked for rows that went.
    pruned_at: u64,
    /// The global line before which no row of the screen in use carries a placement or a 3D object, so that nothing
    /// anchored has gone until the history drops past it; 0 where not known.
    anchored_from: u64,
}

impl Anchors {
    /// Forgets the placements and 3D objects on `screen`, the one `grid` holds, whose rows the history dropped.
    pub(super) fn prune(&mut self, grid: &Grid, screen: Screen, graphics: &mut Graphics, ratty: &mut Ratty) {
        if grid.dropped() != self.pruned_at {
            self.pruned_at = grid.dropped();
            if grid.dropped() > self.anchored_from {
                self.anchored_from = prune_anchored(grid, screen, graphics, ratty);
            }
        }
    }

    /// Forgets where the oldest anchor is, as switching screens and resizing do.
    pub(super) fn forget(&mut self) {
        self.anchored_from = 0;
    }
}

/// Forgets the placements and 3D objects on `screen` whose rows `grid` no longer has; the global line of the oldest
/// row the others are anchored to, or of the screen's top where none is, before which no row carries one.
fn prune_anchored(grid: &Grid, screen: Screen, graphics: &mut Graphics, ratty: &mut Ratty) -> u64 {
    let top = grid.dropped() + grid.history().len() as u64;
    let mut anchors: Vec<u64> = graphics
        .placements
        .iter()
        .filter_map(|placement| match placement.anchor {
            Anchor::Cell { screen: on, serial, .. } if on == screen => Some(serial),
            _ => None,
        })
        .chain(ratty.anchors(screen))
        .collect();
    if anchors.is_empty() {
        return top;
    }
    #[cfg(test)]
    count(&SCANS);
    anchors.sort_unstable();
    anchors.dedup();
    let mut alive = vec![false; anchors.len()];
    for row in grid.rows().iter() {
        if let Ok(at) = anchors.binary_search(&row.serial) {
            alive[at] = true;
        }
    }
    let mut oldest = top;
    for (index, serial) in grid.history().serials().enumerate() {
        if let Ok(at) = anchors.binary_search(&serial) {
            alive[at] = true;
            oldest = oldest.min(grid.global(index));
        }
    }
    let lives = |serial: u64| anchors.binary_search(&serial).is_ok_and(|at| alive[at]);
    graphics.remove_placements(
        |placement| match placement.anchor {
            Anchor::Cell { screen: on, serial, .. } => on == screen && !lives(serial),
            _ => false,
        },
        false,
    );
    ratty.prune(screen, &lives);
    oldest
}

impl Graphics {
    /// Where scrolling `region` of `grid`, the screen in use, by `lines`, up where positive, takes the placements on
    /// `screen`, by index: the first row each shows and its cut, or none where it goes. As kitty does with margins, a
    /// placement wholly within the region moves with the text and is cut where it passes the region's edge, any other
    /// stays where it is; one whose rows go into the history goes with them.
    pub(super) fn scrolling(
        &self,
        grid: &Grid,
        region: Range<usize>,
        lines: isize,
        screen: Screen,
    ) -> Vec<(usize, Option<Shift>)> {
        if self.placements.is_empty() || lines == 0 {
            return Vec::new();
        }
        let full = region.start == 0 && region.end == grid.lines();
        let into_history = region.start == 0 && grid.max_history() > 0 && lines > 0;
        if full && into_history {
            return Vec::new();
        }
        let (top, bottom) = (signed(region.start), signed(region.end));
        let mut moves = Vec::new();
        for (index, placement) in self.placements.iter().enumerate() {
            let Anchor::Cell { screen: on, serial, .. } = placement.anchor else {
                continue;
            };
            let Some(first) = grid
                .rows()
                .iter()
                .position(|row| row.serial == serial)
                .filter(|_| on == screen)
            else {
                continue;
            };
            let first = signed(first);
            let last = first + isize::try_from(placement.rows).unwrap_or(0)
                - isize::try_from(placement.cut.0 + placement.cut.1).unwrap_or(0);
            if !full && (first < top || last > bottom) {
                if (top..bottom).contains(&first) {
                    moves.push((index, Some((row(first), placement.cut))));
                }
                continue;
            }
            let (first, last) = (first - lines, last - lines);
            let gone = if lines > 0 { last <= top } else { first >= bottom };
            if gone && !(into_history && first < top) {
                moves.push((index, None));
            } else if lines > 0 && first < top && !into_history {
                let cut = placement.cut.0 + u32::try_from(top - first).unwrap_or(0);
                moves.push((index, Some((row(top), (cut, placement.cut.1)))));
            } else if lines < 0 && last > bottom && !full {
                let cut = placement.cut.1 + u32::try_from(last - bottom).unwrap_or(0);
                moves.push((index, Some((row(first), (placement.cut.0, cut)))));
            } else if first >= top {
                moves.push((index, Some((row(first), placement.cut))));
            }
        }
        moves
    }

    /// Applies what `scrolling` found once the rows of `grid` moved.
    pub(super) fn scrolled(&mut self, moves: &[(usize, Option<Shift>)], grid: &Grid) {
        let mut gone = Vec::new();
        for &(index, shift) in moves {
            match shift {
                Some((row, cut)) => {
                    let serial = grid.rows().get(row).map(|row| row.serial);
                    if let (Some(placement), Some(new)) = (self.placements.get_mut(index), serial)
                        && let Anchor::Cell { serial, .. } = &mut placement.anchor
                    {
                        *serial = new;
                        placement.cut = cut;
                    }
                }
                None => gone.push(index),
            }
        }
        if !gone.is_empty() {
            self.remove_at(&gone);
        }
    }

    /// Forgets the placements on the alternate screen, as switching screens does.
    pub(super) fn clear_alternate(&mut self) {
        self.remove_placements(
            |placement| {
                matches!(
                    placement.anchor,
                    Anchor::Cell {
                        screen: Screen::Alternate,
                        ..
                    }
                )
            },
            false,
        );
    }
}

/// The number a colour encodes a placeholder's image id or placement with: a palette index, or 24 bits of RGB.
fn colour_number(colour: Color) -> Option<u32> {
    match colour {
        Color::Indexed(index) => Some(u32::from(index)),
        Color::Rgb(r, g, b) => Some(u32::from_be_bytes([0, r, g, b])),
        Color::Named(index) if index < 16 => Some(u32::from(index)),
        Color::Named(_) => None,
    }
}

#[cfg(test)]
thread_local! {
    /// How often the rows of the whole grid were looked through for anchors whose rows went.
    static SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many rows above the view snapshots looked at.
    static ABOVE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn count(counter: &'static std::thread::LocalKey<std::cell::Cell<usize>>) {
    counter.set(counter.get() + 1);
}

#[cfg(test)]
mod tests {
    use super::{ABOVE, SCANS};
    use crate::{Size, Terminal};

    /// One opaque black pixel.
    const PIXEL: &str = "AAAA/w==";

    fn terminal(history: usize) -> Terminal {
        let mut terminal = Terminal::new(Size { columns: 20, lines: 4 }, history);
        terminal.set_cell_pixels(10, 20);
        terminal
    }

    #[test]
    fn leaving_the_alternate_screen_forgets_its_placements() {
        let mut terminal = terminal(100);
        terminal.advance(format!("\x1b[?1049h\x1b_Ga=T,f=32,s=1,v=1,q=2;{PIXEL}\x1b\\").as_bytes());
        assert_eq!(terminal.graphics.placements.len(), 1);
        terminal.advance(b"\x1b[?1049l");
        assert!(
            terminal.graphics.placements.is_empty(),
            "entering the screen again blanks it, so nothing could show them"
        );
    }

    #[test]
    fn output_into_a_full_history_looks_for_gone_anchors_only_once_the_oldest_may_have_gone() {
        let mut terminal = terminal(50);
        terminal.advance(&b"\n".repeat(60));
        terminal.advance(format!("\x1b_Ga=T,f=32,s=1,v=1,q=2;{PIXEL}\x1b\\").as_bytes());
        SCANS.set(0);
        for _ in 0..40 {
            terminal.advance(b"text\r\n");
        }
        assert_eq!(
            SCANS.get(),
            0,
            "the placement's row is still far from the top of the history"
        );
        assert_eq!(terminal.graphics.placements.len(), 1);
        for _ in 0..20 {
            terminal.advance(b"text\r\n");
        }
        assert!(terminal.graphics.placements.is_empty(), "the history dropped its row");
        assert!(SCANS.get() <= 2, "{}", SCANS.get());
    }

    #[test]
    fn a_snapshot_looks_above_the_view_only_as_far_as_a_placement_there_may_reach() {
        let mut terminal = terminal(1000);
        terminal.advance(&b"\n".repeat(600));
        // A virtual placement 500 rows tall, which only placeholders show, and at the cursor a picture of 1 × 800
        // transparent pixels, 40 rows.
        terminal.advance(format!("\x1b_Ga=T,U=1,i=1,c=1,r=500,f=32,s=1,v=1,q=2;{PIXEL}\x1b\\").as_bytes());
        let tall = format!("{}AAA=", "A".repeat(4264));
        terminal.advance(format!("\x1b_Ga=T,C=1,f=32,s=1,v=800,q=2;{tall}\x1b\\").as_bytes());
        ABOVE.set(0);
        assert_eq!(terminal.visible_images().len(), 1);
        assert_eq!(ABOVE.get(), 0, "the placement in view needs no row above it");
        terminal.advance(b"\r\n\r\n\r\n\r\n\r\n\r\n");
        ABOVE.set(0);
        assert_eq!(terminal.visible_images().len(), 1);
        assert_eq!(ABOVE.get(), 3, "up to its row three above the view and no further");
    }
}
