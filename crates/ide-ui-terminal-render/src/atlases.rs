//! The atlases surfaces share (E5): every surface on the render thread that draws in the same face, size and scale
//! draws with the same fonts over the same sprites, so another pane, tab or window costs no atlas of its own and a
//! surface shown again finds its glyphs already drawn. An atlas goes with the last surface that draws with it.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};

use objc2::runtime::ProtocolObject;
use objc2_metal::MTLDevice;

use crate::fonts::Fonts;
use crate::shape::Typography;
use crate::sprites::Sprites;

static MADE: AtomicU64 = AtomicU64::new(0);
static ALIVE: AtomicU64 = AtomicU64::new(0);

/// The face the frames are drawn in.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// The family, as the settings name it.
    pub family: String,
    /// The size in points.
    pub size: f64,
    /// Ligatures, features and axes (F13).
    pub typography: Typography,
}

/// How many atlases were made so far and how many are alive, for the bench.
pub(crate) fn counts() -> (u64, u64) {
    (MADE.load(Ordering::Relaxed), ALIVE.load(Ordering::Relaxed))
}

/// The fonts of one face at one size and scale and the sprites drawn with them.
pub(crate) struct Atlas {
    pub(crate) fonts: Rc<Fonts>,
    pub(crate) sprites: Sprites,
}

impl Drop for Atlas {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

/// An atlas shared by the surfaces drawing with it.
pub(crate) type Shared = Rc<RefCell<Atlas>>;

#[derive(Debug, PartialEq)]
struct Key {
    family: String,
    size: u64,
    typography: Typography,
    scale: u64,
}

/// The atlases alive, by face and scale.
#[derive(Default)]
pub(crate) struct Atlases {
    known: Vec<(Key, Weak<RefCell<Atlas>>)>,
}

impl Atlases {
    /// The atlas for `face` at `scale` pixels per point: the one other surfaces draw with, else a new one; none when
    /// the device has no memory for one.
    pub(crate) fn get(&mut self, device: &ProtocolObject<dyn MTLDevice>, face: &Face, scale: f64) -> Option<Shared> {
        self.known.retain(|(_, atlas)| atlas.strong_count() > 0);
        let key = Key {
            family: face.family.clone(),
            size: face.size.to_bits(),
            typography: face.typography.clone(),
            scale: scale.to_bits(),
        };
        if let Some(found) = self
            .known
            .iter()
            .find(|(known, _)| *known == key)
            .and_then(|(_, atlas)| atlas.upgrade())
        {
            return Some(found);
        }
        let sprites = Sprites::new(device)?;
        let fonts = Rc::new(Fonts::styled(&face.family, face.size, scale, &face.typography));
        MADE.fetch_add(1, Ordering::Relaxed);
        ALIVE.fetch_add(1, Ordering::Relaxed);
        let atlas = Rc::new(RefCell::new(Atlas { fonts, sprites }));
        self.known.push((key, Rc::downgrade(&atlas)));
        Some(atlas)
    }

    /// How many atlases some surface still draws with.
    #[cfg(test)]
    fn alive(&self) -> usize {
        self.known.iter().filter(|(_, atlas)| atlas.strong_count() > 0).count()
    }
}

thread_local! {
    static ATLASES: RefCell<Atlases> = RefCell::new(Atlases::default());
}

/// The atlas of this thread for `face` at `scale`, shared with every surface drawing with the same.
pub(crate) fn shared(device: &ProtocolObject<dyn MTLDevice>, face: &Face, scale: f64) -> Option<Shared> {
    ATLASES.with(|atlases| atlases.borrow_mut().get(device, face, scale))
}

#[cfg(test)]
mod tests {
    use ide_terminal::{Cell, CellFlags, Cursor, CursorShape, InputModes, Point, Snapshot};

    use super::*;
    use crate::lines::Lines;
    use crate::render::{Overlay, rect};

    fn face(size: f64) -> Face {
        Face {
            family: String::new(),
            size,
            typography: Typography::default(),
        }
    }

    fn screen(text: &str) -> Snapshot {
        let theme = crate::palette::theme(true, false);
        let cell = |ch| Cell {
            ch,
            zero_width: Vec::new(),
            fg: theme.palette.foreground,
            bg: theme.palette.background,
            underline_color: None,
            flags: CellFlags::default(),
            hyperlink: None,
        };
        let row: Vec<Cell> = text.chars().map(cell).collect();
        Snapshot {
            columns: row.len(),
            lines: 1,
            rows: vec![row.into()],
            cursor: Cursor {
                point: Point { line: 0, column: 0 },
                shape: CursorShape::Block,
                visible: false,
                blinking: false,
                wide: false,
            },
            selection: None,
            display_offset: 0,
            history: 0,
            background: theme.palette.background,
            modes: InputModes::default(),
            images: Default::default(),
            glyphs: Default::default(),
            objects: Default::default(),
            camera: Default::default(),
        }
    }

    /// Draws `screen` as a surface with lines of its own does, over `atlas`.
    fn draw(lines: &mut Lines, atlas: &Shared, screen: &Snapshot) {
        let overlay = Overlay {
            focused: true,
            cursor_on: false,
            hide_cursor: true,
            marked: "",
            ghost: None,
            tint: None,
            final_line: None,
            flash: false,
        };
        let theme = crate::palette::theme(true, false);
        let mut atlas = atlas.borrow_mut();
        let Atlas { fonts, sprites } = &mut *atlas;
        let quads = lines.quads(sprites, fonts, &theme, screen, &overlay, rect(0.0, 0.0, 400.0, 40.0));
        assert!(!quads.is_empty());
        sprites.uploaded();
    }

    #[test]
    fn surfaces_with_the_same_face_and_scale_share_an_atlas_until_the_last_goes() {
        let Some(gpu) = crate::gpu::shared() else { return };
        let mut atlases = Atlases::default();
        let first = atlases.get(gpu.device(), &face(13.0), 2.0).unwrap();
        let second = atlases.get(gpu.device(), &face(13.0), 2.0).unwrap();
        assert!(Rc::ptr_eq(&first, &second), "one atlas for both");
        let larger = atlases.get(gpu.device(), &face(14.0), 2.0).unwrap();
        let sharper = atlases.get(gpu.device(), &face(13.0), 1.0).unwrap();
        assert!(!Rc::ptr_eq(&first, &larger) && !Rc::ptr_eq(&first, &sharper));
        assert_eq!(atlases.alive(), 3);
        drop((larger, sharper));
        assert_eq!(atlases.alive(), 1, "an atlas no surface draws with goes");
        drop(first);
        assert_eq!(atlases.alive(), 1, "the second surface still draws with it");
        drop(second);
        assert_eq!(atlases.alive(), 0);
    }

    #[test]
    fn a_surface_attached_again_draws_without_drawing_a_glyph_while_another_kept_the_atlas() {
        let Some(gpu) = crate::gpu::shared() else { return };
        let mut atlases = Atlases::default();
        let screen = screen("cargo build --release");
        let drawn = |atlas: &Shared| atlas.borrow().sprites.rasterized();
        let front = atlases.get(gpu.device(), &face(13.0), 2.0).unwrap();
        draw(&mut Lines::default(), &front, &screen);
        assert!(drawn(&front) > 0);

        let parked = atlases.get(gpu.device(), &face(13.0), 2.0).unwrap();
        draw(&mut Lines::default(), &parked, &screen);
        drop(parked);
        let again = atlases.get(gpu.device(), &face(13.0), 2.0).unwrap();
        let before = drawn(&again);
        draw(&mut Lines::default(), &again, &screen);
        assert_eq!(drawn(&again), before, "no glyph drawn again");

        drop((front, again));
        let fresh = atlases.get(gpu.device(), &face(13.0), 2.0).unwrap();
        assert_eq!(drawn(&fresh), 0, "a new atlas once the last surface went");
    }
}
