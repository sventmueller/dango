//! Pictures in the terminal (E27, F23, F24): the images programs send and where they placed them. An image is pixels
//! the protocols handed over, decoded where they came as a file format (`LoadRequest`); a placement shows an image, or
//! part of it, at a cell of a screen, anchored to the row's serial so that it scrolls with the text into the history
//! and goes when its row does. A placement may instead be virtual, shown wherever the program writes kitty's Unicode
//! placeholder, or relative to another one. kitty's protocol is in `term/kitty.rs`.

pub(crate) mod budget;
pub(crate) mod diacritics;
pub(crate) mod load;
pub(crate) mod sixel;

pub use budget::{ImageBudget, Waker};
pub use load::{LoadRequest, Loaded};

use std::sync::Arc;

/// Where the bytes of an image come from when a program names them instead of sending them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    /// A regular file by its path (kitty `t=f`).
    File,
    /// A temporary file, deleted once read (kitty `t=t`).
    TemporaryFile,
    /// A POSIX shared memory object by its name (kitty `t=s`).
    SharedMemory,
    /// A file by its path relative to the working directory of the program in front (Ratty's `path=`), checked to
    /// hold only plain names.
    Asset,
}

/// What the owner does for the graphics protocols: reading what a program names and decoding image file formats in
/// the sandboxed decoder (E16, E22). Either may refuse, which the program learns only as one failure.
pub trait Loader: Send + Sync {
    /// `size` bytes (all where 0) from `offset` of what `name` names; none where it may not or cannot be read.
    fn read(&self, medium: Medium, name: &str, offset: u64, size: u64) -> Option<Vec<u8>>;
    /// The pixels of an image file such as a PNG; none where it does not decode.
    fn decode(&self, bytes: &[u8]) -> Option<Pixels>;
    /// Whether a font the terminal draws with has `c`, for the Glyph Protocol's query; none where it cannot tell
    /// quickly.
    fn covers(&self, _c: char) -> Option<bool> {
        None
    }
    /// How long the output may wait for one of its reads or decodes before the image is given up.
    fn deadline(&self) -> std::time::Duration {
        LOAD_DEADLINE
    }
}

/// A sandboxed decoder may take its own ten seconds for one try, so a shorter wait would give up images it still
/// delivers on a busy Mac.
const LOAD_DEADLINE: std::time::Duration = std::time::Duration::from_secs(12);

/// The most bytes of pixels a terminal keeps, as kitty's default quota; images without placements go first.
const QUOTA: usize = 320 << 20;
/// The longest side of an image a terminal takes.
pub(crate) const MOST_SIDE: u32 = 10_000;
/// The most placements kept; past it the oldest go (R30).
const MOST_PLACEMENTS: usize = 10_000;

/// An image's pixels: rows of RGBA, straight alpha, sRGB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Four bytes per pixel, row after row.
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// Pixels of `width` × `height` from `rgba`, if it holds exactly that many.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Pixels> {
        let fine = width > 0
            && height > 0
            && width <= MOST_SIDE
            && height <= MOST_SIDE
            && rgba.len() == usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
        fine.then_some(Pixels { width, height, rgba })
    }
}

/// Which screen a placement is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    Main,
    Alternate,
}

/// An image a program sent.
#[derive(Debug, Clone)]
pub(crate) struct Image {
    /// The terminal's own number for it, unique for the terminal's life.
    pub(crate) key: u64,
    /// The program's id for it (`i`), 0 for none.
    pub(crate) id: u32,
    /// The program's number for it (`I`), 0 for none.
    pub(crate) number: u32,
    /// Its pixels, those of the frame shown where it is animated; none while they are still being read or decoded.
    pub(crate) pixels: Option<Arc<Pixels>>,
    /// Its frames and how they run, once a program gave it more than one or controlled it.
    pub(crate) animation: Option<Box<Animation>>,
}

/// The frames of an animated image and how they run (kitty's `a=f`, `a=a` and `a=c`).
#[derive(Debug, Clone)]
pub(crate) struct Animation {
    /// Every frame, the root first, with the milliseconds it shows for; one of 0 is passed over.
    pub(crate) frames: Vec<(Arc<Pixels>, u32)>,
    /// The frame shown.
    pub(crate) current: usize,
    pub(crate) run: Run,
    /// How often it starts again from the first frame before it stops; none for ever.
    pub(crate) loops: Option<u32>,
    pub(crate) looped: u32,
    /// When the next frame is due while it runs.
    pub(crate) due: Option<std::time::Instant>,
}

/// Whether an animation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Run {
    Stopped,
    /// It runs and waits at the last frame for more to come.
    Loading,
    /// It runs and starts again after the last frame.
    Looping,
}

/// Where a placement is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Anchor {
    /// At a cell of a screen: the row by its serial, the column from 0.
    Cell { screen: Screen, serial: u64, column: usize },
    /// Nowhere by itself: shown where kitty's placeholder character is written (`U=1`).
    Virtual,
    /// At `h` columns and `v` rows from the top left of another placement (`P`, `Q`, `H`, `V`).
    Relative { image: u64, placement: u32, h: i32, v: i32 },
}

/// One showing of an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placement {
    /// The image's key.
    pub(crate) image: u64,
    /// The program's id for the placement (`p`), 0 for none.
    pub(crate) id: u32,
    pub(crate) anchor: Anchor,
    /// The part of the image shown, x, y, width and height in its pixels.
    pub(crate) source: [u32; 4],
    /// The cells it covers.
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    /// Fit into `columns` × `rows`, keeping its aspect ratio, rather than shown at its own size (`c` and `r`).
    pub(crate) scaled: bool,
    /// Its offset into the first cell, in pixels (`X`, `Y`).
    pub(crate) offset: (u32, u32),
    /// Its stacking order: below the text where negative.
    pub(crate) z: i32,
    /// The rows cut off its top and bottom where scrolling within margins took them past the margin (kitty's rule);
    /// a cell anchor names the first row still shown.
    pub(crate) cut: (u32, u32),
}

/// One image to draw: where on the screen, and which part of which pixels.
#[derive(Debug, Clone)]
pub struct Drawn {
    /// The image's key, which stays as long as its pixels do.
    pub key: u64,
    /// The pixels.
    pub pixels: Arc<Pixels>,
    /// Where on the grid, x, y, width and height in pixels from the top left of the first cell; may reach past
    /// the screen, which clips it.
    pub dest: [f64; 4],
    /// The part of the pixels, x, y, width and height.
    pub source: [f64; 4],
    /// Its stacking order: below the text where negative.
    pub z: i32,
}

/// An image written into cells, each of which names its part (iTerm2 images, sixel): it lasts while a cell does.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CellImage {
    pub(crate) key: u64,
    /// The size it is drawn at from the top left of its first cell, in pixels.
    pub(crate) size: [f64; 2],
}

/// The images and placements of a terminal.
#[derive(Debug, Default)]
pub(crate) struct Graphics {
    pub(crate) images: Vec<Image>,
    pub(crate) placements: Vec<Placement>,
    pub(crate) cell_images: Vec<CellImage>,
    next_key: u64,
    /// The cell's size in pixels, as the owner draws it.
    pub(crate) cell: (u32, u32),
    /// A transmission in chunks that is not complete yet.
    pub(crate) loading: Option<crate::term::kitty::Loading>,
    /// An iTerm2 file whose parts are still coming.
    pub(crate) iterm: Option<crate::term::iterm::Parts>,
    /// The most bytes of pixels kept.
    pub(crate) quota: usize,
    /// The place in the budget the terminal shares with others, if its owner gave it one.
    pub(crate) share: Option<budget::Share>,
    /// The bytes of pixels last reported to the shared budget.
    reported: usize,
}

impl Graphics {
    pub(crate) fn new() -> Graphics {
        Graphics {
            cell: (8, 16),
            quota: QUOTA,
            ..Graphics::default()
        }
    }

    pub(crate) fn next_key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }

    /// An id no image has, for an image the program gave only a number (`I`); counted down from the top, where
    /// programs choosing their own ids rarely go.
    pub(crate) fn fresh_id(&self) -> u32 {
        (1..=u32::MAX)
            .rev()
            .find(|id| self.by_id(*id).is_none())
            .unwrap_or(u32::MAX)
    }

    pub(crate) fn image(&self, key: u64) -> Option<&Image> {
        self.images.iter().find(|image| image.key == key)
    }

    /// The image with the program's id `id`.
    pub(crate) fn by_id(&self, id: u32) -> Option<&Image> {
        self.images.iter().rev().find(|image| image.id == id && id != 0)
    }

    /// The newest image with the program's number `number`.
    pub(crate) fn by_number(&self, number: u32) -> Option<&Image> {
        self.images
            .iter()
            .rev()
            .find(|image| image.number == number && number != 0)
    }

    /// Adds `image`, replacing one with the same id and its placements, and keeps within the quota by dropping
    /// others.
    pub(crate) fn add(&mut self, image: Image) {
        if image.id != 0
            && let Some(old) = self.by_id(image.id).map(|old| old.key)
        {
            self.remove_image(old);
        }
        let key = image.key;
        self.images.push(image);
        self.keep_quota(key);
    }

    /// Forgets the image `key` with its placements and those placed relative to them.
    pub(crate) fn remove_image(&mut self, key: u64) {
        self.images.retain(|image| image.key != key);
        self.placements.retain(|placement| placement.image != key);
        self.drop_orphans();
    }

    /// Adds `placement`, replacing one of the same image with the same nonzero id.
    pub(crate) fn place(&mut self, placement: Placement) {
        if placement.id != 0 {
            self.placements
                .retain(|known| !(known.image == placement.image && known.id == placement.id));
        }
        self.placements.push(placement);
        if self.placements.len() > MOST_PLACEMENTS {
            self.remove_at(&[0]);
        }
    }

    /// Removes the placements `doomed` picks, with those placed relative to them; with `free`, the images left
    /// without a placement go too.
    pub(crate) fn remove_placements(&mut self, doomed: impl Fn(&Placement) -> bool, free: bool) {
        let before: Vec<u64> = self.placements.iter().map(|placement| placement.image).collect();
        self.placements.retain(|placement| !doomed(placement));
        self.drop_orphans();
        if free {
            for key in before {
                if !self.placements.iter().any(|placement| placement.image == key) {
                    self.images.retain(|image| image.key != key);
                }
            }
        }
    }

    /// Removes the placements at `indices`, with those placed relative to them.
    pub(crate) fn remove_at(&mut self, indices: &[usize]) {
        let mut index = 0;
        self.placements.retain(|_| {
            index += 1;
            !indices.contains(&(index - 1))
        });
        self.drop_orphans();
    }

    /// Removes relative placements whose parent went, until none is left without one.
    fn drop_orphans(&mut self) {
        loop {
            let before = self.placements.len();
            let known: Vec<(u64, u32)> = self.placements.iter().map(|p| (p.image, p.id)).collect();
            self.placements.retain(|placement| match placement.anchor {
                Anchor::Relative { image, placement, .. } => known.contains(&(image, placement)),
                _ => true,
            });
            if self.placements.len() == before {
                return;
            }
        }
    }

    /// The bytes of pixels kept, every frame of an animation counted.
    pub(crate) fn bytes(&self) -> usize {
        self.images
            .iter()
            .map(|image| match &image.animation {
                Some(animation) => animation.frames.iter().map(|(pixels, _)| pixels.rgba.len()).sum(),
                None => image.pixels.as_ref().map_or(0, |pixels| pixels.rgba.len()),
            })
            .sum()
    }

    /// Drops images other than `new`, those without placements first and the oldest first, until the pixels fit the
    /// quota; `new` has no placement yet even where the command that sent it places it.
    fn keep_quota(&mut self, new: u64) {
        while self.bytes() > self.quota {
            match self.victim(Some(new)) {
                Some(key) => self.remove_image(key),
                None => return,
            }
        }
    }

    /// The image to drop next for room, other than `keep`: one without placements first, the oldest first.
    fn victim(&self, keep: Option<u64>) -> Option<u64> {
        let placed = |key: u64| {
            self.placements.iter().any(|placement| placement.image == key)
                || self.cell_images.iter().any(|image| image.key == key)
        };
        let candidates = || {
            self.images
                .iter()
                .filter(|image| Some(image.key) != keep && image.pixels.is_some())
        };
        candidates()
            .find(|image| !placed(image.key))
            .or_else(|| candidates().next())
            .map(|image| image.key)
    }

    /// Drops images in `victim`'s order until `bytes` are freed; the bytes freed.
    fn shed(&mut self, bytes: usize, keep: Option<u64>) -> usize {
        let before = self.bytes();
        while before - self.bytes() < bytes {
            match self.victim(keep) {
                Some(key) => self.remove_image(key),
                None => break,
            }
        }
        before - self.bytes()
    }

    /// Reports the pixels kept to the shared budget where they changed or it asked for some, and gives up what it
    /// asks; whether images went. A terminal asked by another gives up even its newest image, one that just added it
    /// keeps it, which may be waiting for its placement.
    pub(crate) fn keep_budget(&mut self) -> bool {
        let Some(share) = self.share.take() else {
            return false;
        };
        let (owed, bytes) = (share.owed(), self.bytes());
        let mut freed = 0;
        if owed > 0 || bytes != self.reported {
            let own = share.report(bytes);
            let keep = if owed == 0 {
                self.images.last().map(|image| image.key)
            } else {
                None
            };
            freed = self.shed(own, keep);
            if freed > 0 {
                share.report(self.bytes());
            }
            self.reported = self.bytes();
        }
        self.share = Some(share);
        freed > 0
    }

    /// Room in the shared budget for `bytes` of a transmission under way: the hold that keeps it, none without a
    /// shared budget, or a failure where every terminal together holds too much.
    pub(crate) fn hold(&self, bytes: usize) -> Result<Option<budget::Held>, load::Failure> {
        match &self.share {
            None => Ok(None),
            Some(share) => share.hold(bytes).map(Some).ok_or(load::TOO_MUCH_LOADING),
        }
    }

    /// Forgets the images written into cells no cell in `referenced` shows any more, and the images left with
    /// neither a placement nor a number by which a program could place them.
    pub(crate) fn sweep(&mut self, referenced: &std::collections::HashSet<u64>) {
        self.cell_images.retain(|image| referenced.contains(&image.key));
        let (placements, cells) = (&self.placements, &self.cell_images);
        self.images.retain(|image| {
            image.id != 0
                || image.number != 0
                || placements.iter().any(|placement| placement.image == image.key)
                || cells.iter().any(|cell| cell.key == image.key)
        });
    }

    /// Forgets the placements on `screen`, as clearing it or leaving the alternate screen does.
    pub(crate) fn clear_screen(&mut self, screen: Screen, serials: &[u64]) {
        self.remove_placements(
            |placement| match placement.anchor {
                Anchor::Cell { screen: on, serial, .. } => on == screen && serials.contains(&serial),
                _ => false,
            },
            false,
        );
    }

    /// Forgets everything, as a full reset does.
    pub(crate) fn reset(&mut self) {
        let (cell, quota, share, reported) = (self.cell, self.quota, self.share.take(), self.reported);
        *self = Graphics::new();
        (self.cell, self.quota, self.share, self.reported) = (cell, quota, share, reported);
        self.keep_budget();
    }

    /// The pixel size a placement of `source` covers on screen and the cells it takes, from the cells asked for
    /// (`columns`, `rows`, 0 for none) and the offset into the first cell.
    pub(crate) fn extent(&self, source: [u32; 4], columns: u32, rows: u32, offset: (u32, u32)) -> (u32, u32) {
        let (cell_width, cell_height) = (self.cell.0.max(1), self.cell.1.max(1));
        let [_, _, width, height] = source;
        let (width, height) = (u64::from(width.max(1)), u64::from(height.max(1)));
        let cells = |pixels: u64, cell: u32| u32::try_from(pixels.div_ceil(u64::from(cell))).unwrap_or(u32::MAX);
        match (columns, rows) {
            (0, 0) => (
                cells(width + u64::from(offset.0), cell_width),
                cells(height + u64::from(offset.1), cell_height),
            ),
            (0, rows) => {
                let shown_height = u64::from(rows) * u64::from(cell_height);
                (cells(width * shown_height / height, cell_width), rows)
            }
            (columns, 0) => {
                let shown_width = u64::from(columns) * u64::from(cell_width);
                (columns, cells(height * shown_width / width, cell_height))
            }
            both => both,
        }
    }

    /// Where `placement` shows within its cells, in pixels from the top left of its first cell: at its own size, or
    /// fit into the cells keeping the aspect ratio and centred, as kitty letterboxes.
    pub(crate) fn fitted(&self, placement: &Placement) -> [f64; 4] {
        let (cell_width, cell_height) = (f64::from(self.cell.0), f64::from(self.cell.1));
        let [_, _, width, height] = placement.source;
        let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
        let (x, y) = (f64::from(placement.offset.0), f64::from(placement.offset.1));
        if !placement.scaled {
            return [x, y, width, height];
        }
        let box_width = f64::from(placement.columns) * cell_width;
        let box_height = f64::from(placement.rows) * cell_height;
        let scale = (box_width / width).min(box_height / height);
        let (shown_width, shown_height) = (width * scale, height * scale);
        [
            x + (box_width - shown_width) / 2.0,
            y + (box_height - shown_height) / 2.0,
            shown_width,
            shown_height,
        ]
    }

    /// The source rectangle `[x, y, w, h]` asked for, cut to `pixels`; the whole image where none is asked for.
    pub(crate) fn source(pixels: Option<&Pixels>, asked: [u32; 4]) -> [u32; 4] {
        let (width, height) = pixels.map_or((asked[2], asked[3]), |pixels| (pixels.width, pixels.height));
        let x = asked[0].min(width);
        let y = asked[1].min(height);
        let w = if asked[2] == 0 {
            width - x
        } else {
            asked[2].min(width - x)
        };
        let h = if asked[3] == 0 {
            height - y
        } else {
            asked[3].min(height - y)
        };
        [x, y, w, h]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graphics() -> Graphics {
        let mut graphics = Graphics::new();
        graphics.cell = (10, 20);
        graphics
    }

    #[test]
    fn an_image_takes_the_cells_its_size_and_offset_need_or_the_ones_asked_for() {
        let graphics = graphics();
        assert_eq!(graphics.extent([0, 0, 95, 40], 0, 0, (0, 0)), (10, 2));
        assert_eq!(graphics.extent([0, 0, 95, 40], 0, 0, (6, 1)), (11, 3));
        assert_eq!(
            graphics.extent([0, 0, 100, 50], 5, 0, (0, 0)),
            (5, 2),
            "rows from the aspect ratio"
        );
        assert_eq!(
            graphics.extent([0, 0, 100, 50], 0, 4, (0, 0)),
            (16, 4),
            "columns from the aspect ratio"
        );
        assert_eq!(graphics.extent([0, 0, 100, 50], 3, 7, (0, 0)), (3, 7));
    }

    #[test]
    fn a_scaled_placement_is_letterboxed_into_its_cells() {
        let graphics = graphics();
        let placement = Placement {
            image: 1,
            id: 0,
            anchor: Anchor::Virtual,
            source: [0, 0, 100, 50],
            columns: 4,
            rows: 4,
            scaled: true,
            offset: (0, 0),
            z: 0,
            cut: (0, 0),
        };
        // 100 × 50 into 40 × 80 pixels: scaled to 40 × 20 and centred top to bottom.
        assert_eq!(graphics.fitted(&placement), [0.0, 30.0, 40.0, 20.0]);
    }

    #[test]
    fn the_source_is_cut_to_the_image() {
        let pixels = Pixels::new(10, 8, vec![0; 320]).unwrap();
        assert_eq!(Graphics::source(Some(&pixels), [0, 0, 0, 0]), [0, 0, 10, 8]);
        assert_eq!(Graphics::source(Some(&pixels), [4, 2, 100, 3]), [4, 2, 6, 3]);
        assert_eq!(Graphics::source(Some(&pixels), [20, 20, 5, 5]), [10, 8, 0, 0]);
    }

    #[test]
    fn deleting_a_parent_takes_its_relative_placements_and_free_drops_bare_images() {
        let mut graphics = graphics();
        for key in [1, 2] {
            graphics.add(Image {
                key,
                id: u32::try_from(key).unwrap(),
                number: 0,
                pixels: Pixels::new(1, 1, vec![0; 4]).map(Arc::new),
                animation: None,
            });
        }
        let at = |image: u64, id: u32, anchor: Anchor| Placement {
            image,
            id,
            anchor,
            source: [0, 0, 1, 1],
            columns: 1,
            rows: 1,
            scaled: false,
            offset: (0, 0),
            z: 0,
            cut: (0, 0),
        };
        let cell = Anchor::Cell {
            screen: Screen::Main,
            serial: 5,
            column: 0,
        };
        graphics.place(at(1, 7, cell));
        graphics.place(at(
            2,
            1,
            Anchor::Relative {
                image: 1,
                placement: 7,
                h: 1,
                v: 0,
            },
        ));
        graphics.remove_placements(|placement| placement.image == 1, true);
        assert!(
            graphics.placements.is_empty(),
            "the relative placement goes with its parent"
        );
        assert_eq!(graphics.images.len(), 0, "both images were left without placements");
    }
    #[test]
    fn past_the_quota_unplaced_images_go_first_then_the_oldest_with_their_placements() {
        let mut graphics = graphics();
        graphics.quota = 12;
        let image = |key: u64| Image {
            key,
            id: u32::try_from(key).unwrap(),
            number: 0,
            pixels: Pixels::new(1, 1, vec![0; 4]).map(Arc::new),
            animation: None,
        };
        let placed = |image: u64| Placement {
            image,
            id: 0,
            anchor: Anchor::Virtual,
            source: [0, 0, 1, 1],
            columns: 1,
            rows: 1,
            scaled: false,
            offset: (0, 0),
            z: 0,
            cut: (0, 0),
        };
        let keys = |graphics: &Graphics| graphics.images.iter().map(|image| image.key).collect::<Vec<_>>();
        graphics.add(image(1));
        graphics.place(placed(1));
        for key in 2..=4 {
            graphics.add(image(key));
        }
        assert_eq!(keys(&graphics), [1, 3, 4], "the oldest image without a placement went");
        graphics.place(placed(3));
        graphics.place(placed(4));
        graphics.add(image(5));
        assert_eq!(
            keys(&graphics),
            [3, 4, 5],
            "the new image stays, though its placement is still to come"
        );
        assert!(
            graphics.placements.iter().all(|placement| placement.image != 1),
            "the oldest went with its placement"
        );
        assert!(graphics.bytes() <= graphics.quota);
    }
    #[test]
    fn past_the_most_placements_the_oldest_goes() {
        let mut graphics = graphics();
        let placed = |id: u32| Placement {
            image: 1,
            id,
            anchor: Anchor::Virtual,
            source: [0, 0, 1, 1],
            columns: 1,
            rows: 1,
            scaled: false,
            offset: (0, 0),
            z: 0,
            cut: (0, 0),
        };
        for id in 1..=u32::try_from(MOST_PLACEMENTS).unwrap() + 1 {
            graphics.place(placed(id));
        }
        assert_eq!(graphics.placements.len(), MOST_PLACEMENTS);
        assert_eq!(graphics.placements[0].id, 2);
    }
}
