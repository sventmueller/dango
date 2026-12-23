//! What the view draws: the visible cells with their final colours, the cursor and the selection.

use std::sync::Arc;

use crate::input::InputModes;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    /// Two thirds as bright, as faint text is drawn.
    #[must_use]
    pub fn dim(self) -> Rgb {
        let third = |c: u8| u8::try_from(u16::from(c) * 2 / 3).unwrap_or(c);
        Rgb::new(third(self.r), third(self.g), third(self.b))
    }

    /// This colour moved `share`, from 0 to 1, of the way to `other`.
    #[must_use]
    pub fn mix(self, other: Rgb, share: f64) -> Rgb {
        let share = share.clamp(0.0, 1.0);
        let channel = |a: u8, b: u8| {
            let mixed = f64::from(a) + (f64::from(b) - f64::from(a)) * share;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to a byte"
            )]
            let byte = mixed.round().clamp(0.0, 255.0) as u8;
            byte
        };
        Rgb::new(
            channel(self.r, other.r),
            channel(self.g, other.g),
            channel(self.b, other.b),
        )
    }
}

/// The colours a session starts from; programs may change them (OSC 4, 10, 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    /// The default text colour.
    pub foreground: Rgb,
    /// The default background.
    pub background: Rgb,
    /// The cursor; `None` draws it in the text colour.
    pub cursor: Option<Rgb>,
    /// The 16 ANSI colours: black, red, green, yellow, blue, magenta, cyan, white, then their bright forms.
    pub ansi: [Rgb; 16],
    /// Bold text in one of the first eight colours uses the bright form, as most terminals do.
    pub bold_is_bright: bool,
}

impl Default for Palette {
    fn default() -> Palette {
        Palette {
            foreground: Rgb::new(0xd8, 0xd8, 0xd8),
            background: Rgb::new(0x18, 0x18, 0x18),
            cursor: None,
            ansi: [
                Rgb::new(0x00, 0x00, 0x00),
                Rgb::new(0xcd, 0x31, 0x31),
                Rgb::new(0x0d, 0xbc, 0x79),
                Rgb::new(0xe5, 0xe5, 0x10),
                Rgb::new(0x24, 0x72, 0xc8),
                Rgb::new(0xbc, 0x3f, 0xbc),
                Rgb::new(0x11, 0xa8, 0xcd),
                Rgb::new(0xe5, 0xe5, 0xe5),
                Rgb::new(0x66, 0x66, 0x66),
                Rgb::new(0xf1, 0x4c, 0x4c),
                Rgb::new(0x23, 0xd1, 0x8b),
                Rgb::new(0xf5, 0xf5, 0x43),
                Rgb::new(0x3b, 0x8e, 0xea),
                Rgb::new(0xd6, 0x70, 0xd6),
                Rgb::new(0x29, 0xb8, 0xdb),
                Rgb::new(0xff, 0xff, 0xff),
            ],
            bold_is_bright: true,
        }
    }
}

impl Palette {
    /// The 256 colours of the table, then the text colour, background and cursor, as the own core answers questions
    /// about them.
    pub(crate) fn base_colors(&self) -> Vec<(u8, u8, u8)> {
        let rgb = |c: Rgb| (c.r, c.g, c.b);
        let mut colors: Vec<(u8, u8, u8)> = (0..=255u8).map(|i| rgb(self.indexed(i))).collect();
        colors.push(rgb(self.foreground));
        colors.push(rgb(self.background));
        colors.push(rgb(self.cursor.unwrap_or(self.foreground)));
        colors
    }

    /// Colour `index` of the 256-colour table: the ANSI colours, a 6×6×6 cube, then 24 greys.
    pub(crate) fn indexed(&self, index: u8) -> Rgb {
        match index {
            0..=15 => self.ansi[usize::from(index)],
            16..=231 => {
                let level = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
                let n = index - 16;
                Rgb::new(level(n / 36), level(n / 6 % 6), level(n % 6))
            }
            _ => {
                let grey = 8 + 10 * (index - 232);
                Rgb::new(grey, grey, grey)
            }
        }
    }
}

/// How a cell is drawn besides its colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CellFlags(u16);

impl CellFlags {
    pub const BOLD: CellFlags = CellFlags(1);
    pub const ITALIC: CellFlags = CellFlags(1 << 1);
    pub(crate) const DIM: CellFlags = CellFlags(1 << 2);
    pub const UNDERLINE: CellFlags = CellFlags(1 << 3);
    pub const DOUBLE_UNDERLINE: CellFlags = CellFlags(1 << 4);
    pub const UNDERCURL: CellFlags = CellFlags(1 << 5);
    pub const DOTTED_UNDERLINE: CellFlags = CellFlags(1 << 6);
    pub const DASHED_UNDERLINE: CellFlags = CellFlags(1 << 7);
    pub const STRIKETHROUGH: CellFlags = CellFlags(1 << 8);
    /// Foreground and background are swapped; `Cell::fg` and `Cell::bg` already are.
    pub(crate) const INVERSE: CellFlags = CellFlags(1 << 9);
    /// The text is not drawn.
    pub const HIDDEN: CellFlags = CellFlags(1 << 10);
    /// A double-width character, drawn across this cell and the next.
    pub const WIDE: CellFlags = CellFlags(1 << 11);
    /// The second half of a double-width character; nothing to draw.
    pub const WIDE_SPACER: CellFlags = CellFlags(1 << 12);
    /// The line continues on the next row because it wrapped here.
    pub const WRAPPED: CellFlags = CellFlags(1 << 13);
}

impl CellFlags {
    pub(crate) fn insert(&mut self, flags: CellFlags) {
        self.0 |= flags.0;
    }

    pub fn contains(self, flags: CellFlags) -> bool {
        self.0 & flags.0 == flags.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// The character; a space when empty.
    pub ch: char,
    /// Combining characters drawn on top of it.
    pub zero_width: Vec<char>,
    /// The text colour, inverse and faint already applied.
    pub fg: Rgb,
    /// The background, inverse already applied.
    pub bg: Rgb,
    /// A colour of its own for the underline (SGR 58).
    pub underline_color: Option<Rgb>,
    pub flags: CellFlags,
    /// The target of an OSC 8 hyperlink over this cell, shared by the cells next to it that the same link covers.
    pub hyperlink: Option<Arc<str>>,
}

/// A cell position on the visible screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Point {
    /// The line, from 0 at the top.
    pub line: usize,
    /// The column, from 0 at the left.
    pub column: usize,
}

/// The cursor's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CursorShape {
    Block,
    Underline,
    Beam,
    /// A frame, as for a terminal without focus.
    HollowBlock,
}

/// The cursor as drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cursor {
    pub point: Point,
    pub shape: CursorShape,
    /// Whether to draw it: the program has not hidden it and it is not scrolled out of view.
    pub visible: bool,
    /// The program asked for a blinking cursor.
    pub blinking: bool,
    /// It stands on a double-width character.
    pub wide: bool,
}

/// The selected part of the visible screen, from `start` to `end` inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Highlight {
    pub start: Point,
    pub end: Point,
    /// Only the columns between `start` and `end` on each line, as in a block selection.
    pub block: bool,
}

/// The cells of a line, shared by the snapshots between which the line did not change.
#[derive(Debug, Clone)]
pub struct SharedRow(Arc<[Cell]>);

impl SharedRow {
    /// Whether both are the same cells in memory, which tells without looking at them that they are equal.
    pub fn shares(&self, other: &SharedRow) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for SharedRow {
    type Target = [Cell];

    fn deref(&self) -> &[Cell] {
        &self.0
    }
}

impl AsRef<[Cell]> for SharedRow {
    fn as_ref(&self) -> &[Cell] {
        &self.0
    }
}

impl From<Vec<Cell>> for SharedRow {
    fn from(cells: Vec<Cell>) -> SharedRow {
        SharedRow(cells.into())
    }
}

impl FromIterator<Cell> for SharedRow {
    fn from_iter<I: IntoIterator<Item = Cell>>(cells: I) -> SharedRow {
        SharedRow(cells.into_iter().collect())
    }
}

impl PartialEq for SharedRow {
    fn eq(&self, other: &SharedRow) -> bool {
        self.shares(other) || self.0 == other.0
    }
}

impl Eq for SharedRow {}

/// The visible screen at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub columns: usize,
    pub lines: usize,
    /// The visible lines, top first, each `columns` cells long.
    pub rows: Vec<SharedRow>,
    pub cursor: Cursor,
    /// The selection where it is visible.
    pub selection: Option<Highlight>,
    /// How many lines the view is scrolled back into the history.
    pub display_offset: usize,
    /// How many lines the history holds.
    pub history: usize,
    /// The background the screen is cleared to.
    pub background: Rgb,
    /// The input modes, such as whether the program takes the mouse.
    pub modes: InputModes,
    /// The images that show, bottom first in their stacking order (E27).
    pub images: Images,
    /// The glyphs the program registered for codepoints of the Glyph Protocol's block (F221).
    pub glyphs: Glyphs,
    /// The 3D objects of the Ratty Graphics Protocol that show (F223).
    pub objects: Objects,
    /// How the terminal is looked at (F224).
    pub camera: Viewpoint,
}

impl Snapshot {
    /// The lines whose cells differ from those of `before`; none where more than single lines changed, such as the size,
    /// the background around the cells or an image, so everything draws again. The cursor and the selection, which lie
    /// over the cells, are the caller's to compare.
    pub fn changed_lines(&self, before: &Snapshot) -> Option<Vec<usize>> {
        let flat = self.camera.0.kind == ide_vt::term::ratty::CameraKind::Flat;
        let same = flat
            && (self.columns, self.lines) == (before.columns, before.lines)
            && self.rows.len() == before.rows.len()
            && self.background == before.background
            && self.images == before.images
            && self.glyphs == before.glyphs
            && self.objects == before.objects
            && self.camera == before.camera;
        same.then(|| {
            let rows = self.rows.iter().zip(&before.rows).enumerate();
            rows.filter(|(_, (now, old))| now != old)
                .map(|(line, _)| line)
                .collect()
        })
    }

    /// The visible lines as plain text without their trailing blanks, as `Session::visible_text` gives them, for
    /// VoiceOver without the screen's lock.
    pub fn visible_text(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| {
                let mut text: String = row
                    .iter()
                    .filter(|cell| !cell.flags.contains(CellFlags::WIDE_SPACER))
                    .flat_map(|cell| std::iter::once(cell.ch).chain(cell.zero_width.iter().copied()))
                    .collect();
                text.truncate(text.trim_end().len());
                text
            })
            .collect()
    }
}

/// The camera of a snapshot, equal where every number is the same.
#[derive(Debug, Clone, Copy, Default)]
pub struct Viewpoint(pub ide_vt::term::ratty::Camera);

impl PartialEq for Viewpoint {
    fn eq(&self, other: &Viewpoint) -> bool {
        let bits = |c: &ide_vt::term::ratty::Camera| {
            (
                c.kind,
                c.scale.to_bits(),
                c.fov.to_bits(),
                c.pan.map(f32::to_bits),
                c.rotation.map(f32::to_bits),
            )
        };
        bits(&self.0) == bits(&other.0)
    }
}

impl Eq for Viewpoint {}

/// The 3D objects of a snapshot, equal where the same models show the same way at the same time.
#[derive(Debug, Clone, Default)]
pub struct Objects(pub Vec<ide_vt::term::ratty::Drawn3d>);

impl PartialEq for Objects {
    fn eq(&self, other: &Objects) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().zip(&other.0).all(|(a, b)| {
                std::sync::Arc::ptr_eq(&a.model, &b.model)
                    && a.cells.map(f64::to_bits) == b.cells.map(f64::to_bits)
                    && a.style == b.style
                    && a.seconds.to_bits() == b.seconds.to_bits()
            })
    }
}

impl Eq for Objects {}

/// The registered glyphs of a snapshot, equal where they are the same registrations.
#[derive(Debug, Clone, Default)]
pub struct Glyphs(pub ide_vt::term::Glossary);

impl PartialEq for Glyphs {
    fn eq(&self, other: &Glyphs) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0) || (self.0.is_empty() && other.0.is_empty())
    }
}

impl Eq for Glyphs {}

/// The images of a snapshot, equal where they show the same pixels at the same places.
#[derive(Debug, Clone, Default)]
pub struct Images(pub Vec<ide_vt::graphics::Drawn>);

impl PartialEq for Images {
    fn eq(&self, other: &Images) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().zip(&other.0).all(|(a, b)| {
                a.key == b.key
                    && std::sync::Arc::ptr_eq(&a.pixels, &b.pixels)
                    && a.z == b.z
                    && a.dest.map(f64::to_bits) == b.dest.map(f64::to_bits)
                    && a.source.map(f64::to_bits) == b.source.map(f64::to_bits)
            })
    }
}

impl Eq for Images {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_256_colour_table_has_the_cube_and_the_grey_ramp() {
        let palette = Palette::default();
        assert_eq!(palette.indexed(1), palette.ansi[1]);
        assert_eq!(palette.indexed(16), Rgb::new(0, 0, 0));
        assert_eq!(palette.indexed(21), Rgb::new(0, 0, 255));
        assert_eq!(palette.indexed(196), Rgb::new(255, 0, 0));
        assert_eq!(palette.indexed(231), Rgb::new(255, 255, 255));
        assert_eq!(palette.indexed(232), Rgb::new(8, 8, 8));
        assert_eq!(palette.indexed(255), Rgb::new(238, 238, 238));
    }
}
