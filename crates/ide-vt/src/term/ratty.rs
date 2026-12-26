//! The Ratty Graphics Protocol (E27, F223; the text this follows is `ratty-graphics.md` of
//! <https://github.com/orhun/ratty>): 3D models registered by id from a file beneath an `assets` folder of the
//! program's directory or sent in base64 chunks, placed around a cell, updated, deleted, and ten camera presets.
//! Placements scroll with their row, as Ratty's do, and a new placement takes the place of those it overlaps.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_vt_shapes::ratty::{self, Cameras, Loads, Registration, SUPPORT, params};
pub use ide_vt_shapes::ratty::{Camera, CameraKind, Style};

use super::loads::Then;
use super::{Size, Terminal};
use crate::graphics::load::{Failure, Outcome, Source, Work};
use crate::graphics::{Medium, Screen};
use crate::grid::Grid;
use crate::model::{self, Model};

/// The most models a session keeps registered.
const MOST_MODELS: usize = 64;
/// The most placements a session keeps.
const MOST_OBJECTS: usize = 256;
/// How often a frame of an animated object is drawn.
const FRAME: Duration = Duration::from_millis(16);

/// A session's models, placements and cameras.
#[derive(Debug)]
pub(crate) struct Ratty {
    models: HashMap<u32, Arc<Model>>,
    loads: Loads,
    objects: HashMap<u32, Object>,
    cameras: Cameras,
    /// When the session started, from which animations count their time.
    epoch: Instant,
    /// When animated objects next move; past where none moved for a while, so that one coming into view moves at once.
    due: Instant,
    next_key: u64,
}

impl Default for Ratty {
    fn default() -> Ratty {
        let now = Instant::now();
        Ratty {
            models: HashMap::new(),
            loads: Loads::default(),
            objects: HashMap::new(),
            cameras: Cameras::default(),
            epoch: now,
            due: now,
            next_key: 0,
        }
    }
}

/// A placement: its model, the top-left cell of its cells, how many, and how it looks.
#[derive(Debug, Clone)]
struct Object {
    model: Arc<Model>,
    screen: Screen,
    serial: u64,
    column: usize,
    cells: (usize, usize),
    style: Style,
}

/// An object to draw: its model, the cells it takes in pixels from the top left of the first cell (x, y, width,
/// height), the terminal's size in pixels, how it looks, and the seconds its animation has run.
#[derive(Debug, Clone)]
pub struct Drawn3d {
    pub model: Arc<Model>,
    /// Its cells, x, y, width and height.
    pub cells: [f64; 4],
    /// The terminal's width and height.
    pub screen: [f64; 2],
    /// A cell's height, which an animated object bobs by a part of.
    pub cell_height: f64,
    pub style: Style,
    /// How long its animation has run.
    pub seconds: f32,
}

impl Terminal {
    /// An APC string after `ratty;g;`.
    pub(super) fn ratty_command(&mut self, body: &[u8]) {
        let fields: Vec<&[u8]> = body.split(|&b| b == b';').collect();
        let Some((verb, rest)) = fields.split_first() else {
            return;
        };
        match *verb {
            b"s" => self.events.reply(format!("\x1b_ratty;g;s;{SUPPORT}\x1b\\")),
            b"r" => {
                if let Some((id, work)) = self.ratty.register(rest) {
                    self.start_load(work, Then::Model(id), None);
                }
            }
            b"p" => {
                let rows: Vec<u64> = self.grid.rows().iter().map(|row| row.serial).collect();
                self.ratty.place(&params(rest), &rows, self.size, self.modes.screen());
            }
            b"u" => self.ratty.update(&params(rest)),
            b"d" => self
                .ratty
                .delete(params(rest).get("id").and_then(|id| id.parse::<u32>().ok())),
            b"c" => self.ratty.cameras.set(&params(rest)),
            _ => {}
        }
    }

    pub fn camera(&self) -> Camera {
        self.ratty.cameras.active()
    }

    /// The objects whose rows show in the view, with their cells in the pixels of `set_cell_pixels`.
    pub fn visible_objects(&self) -> Vec<Drawn3d> {
        if self.ratty.objects.is_empty() {
            return Vec::new();
        }
        let mut lines: HashMap<u64, usize> = HashMap::new();
        for line in 0..self.size.lines {
            if let Some(serial) = self.grid.view_serial(line) {
                lines.insert(serial, line);
            }
        }
        let cell = (f64::from(self.graphics.cell.0), f64::from(self.graphics.cell.1));
        self.ratty.visible(&lines, cell, self.size, self.modes.screen())
    }
}

impl Ratty {
    /// The `r` verb with its `fields`: the work that reads the model, at once or by the owner (`start_load`), and the id
    /// it is registered under; none while more of it comes or where no more models may be registered.
    fn register(&mut self, fields: &[&[u8]]) -> Option<(u32, Work)> {
        let Registration {
            id,
            format,
            normalize,
            source,
        } = self.loads.register(fields)?;
        if self.models.len() >= MOST_MODELS && !self.models.contains_key(&id) {
            return None;
        }
        let source = match source {
            ratty::Source::Sent(bytes) => Source::Sent(bytes),
            ratty::Source::Asset(name) => Source::Named {
                medium: Medium::Asset,
                name,
                offset: 0,
                size: u64::try_from(model::MOST_BYTES).unwrap_or(0),
            },
        };
        self.next_key += 1;
        let work = Work::Model {
            source,
            format,
            normalize,
            key: self.next_key,
        };
        Some((id, work))
    }

    /// Registers the model a load read as `id`.
    pub(super) fn loaded(&mut self, id: u32, outcome: Result<Outcome, Failure>) {
        let Ok(Outcome::Model(model)) = outcome else {
            return;
        };
        if self.models.len() < MOST_MODELS || self.models.contains_key(&id) {
            self.models.insert(id, Arc::new(model));
        }
    }

    /// The `p` verb: places a model around a cell of the screen in use, whose rows have the serials `rows`.
    fn place(&mut self, params: &HashMap<&str, &str>, rows: &[u64], size: Size, screen: Screen) {
        let number = |key: &str| params.get(key).and_then(|v| v.parse::<usize>().ok());
        let (Some(id), Some(row), Some(column), Some(width), Some(height)) = (
            params.get("id").and_then(|id| id.parse::<u32>().ok()),
            number("row"),
            number("col"),
            number("w"),
            number("h"),
        ) else {
            return;
        };
        let Some(model) = self.models.get(&id).cloned() else {
            return;
        };
        let (width, height) = (width.clamp(1, size.columns), height.clamp(1, size.lines));
        let top = row.saturating_sub((height - 1).div_ceil(2)).min(size.lines - 1);
        let left = column.saturating_sub((width - 1).div_ceil(2)).min(size.columns - 1);
        // The objects the new one overlaps go, as in Ratty.
        let area = (top, top + height, left, left + width);
        self.objects.retain(|known, object| {
            let Some(at) = rows
                .iter()
                .position(|&serial| serial == object.serial)
                .filter(|_| object.screen == screen)
            else {
                return true;
            };
            let (t, l) = (at, object.column);
            *known == id || t >= area.1 || t + object.cells.1 <= area.0 || l >= area.3 || l + object.cells.0 <= area.2
        });
        let mut style = self.objects.get(&id).map_or_else(Style::default, |object| object.style);
        style.apply(params);
        if self.objects.len() >= MOST_OBJECTS && !self.objects.contains_key(&id) {
            return;
        }
        self.objects.insert(
            id,
            Object {
                model,
                screen,
                serial: rows[top],
                column: left,
                cells: (width, height),
                style,
            },
        );
    }

    fn update(&mut self, params: &HashMap<&str, &str>) {
        let Some(id) = params.get("id").and_then(|id| id.parse::<u32>().ok()) else {
            return;
        };
        if let Some(object) = self.objects.get_mut(&id) {
            object.style.apply(params);
        }
    }

    /// The `d` verb: forgets model `id` and its placement, or with none every one.
    fn delete(&mut self, id: Option<u32>) {
        match id {
            Some(id) => {
                self.objects.remove(&id);
                self.models.remove(&id);
            }
            None => {
                self.objects.clear();
                self.models.clear();
            }
        }
    }

    /// The objects on `screen` whose rows show in the view at `lines`, by serial, with their cells in pixels of `cell`.
    fn visible(
        &self,
        lines: &HashMap<u64, usize>,
        (cell_width, cell_height): (f64, f64),
        size: Size,
        screen: Screen,
    ) -> Vec<Drawn3d> {
        let seconds = self.epoch.elapsed().as_secs_f32();
        let mut drawn: Vec<(u32, Drawn3d)> = self
            .objects
            .iter()
            .filter(|(_, object)| object.screen == screen)
            .filter_map(|(&id, object)| {
                let line = *lines.get(&object.serial)?;
                Some((
                    id,
                    Drawn3d {
                        model: Arc::clone(&object.model),
                        cells: [
                            object.column as f64 * cell_width,
                            line as f64 * cell_height,
                            object.cells.0 as f64 * cell_width,
                            object.cells.1 as f64 * cell_height,
                        ],
                        screen: [size.columns as f64 * cell_width, size.lines as f64 * cell_height],
                        cell_height,
                        style: object.style,
                        seconds,
                    },
                ))
            })
            .collect();
        drawn.sort_by_key(|(id, _)| *id);
        drawn.into_iter().map(|(_, object)| object).collect()
    }

    /// When an animated object on `screen`, the one `grid` holds, next needs a frame.
    pub(super) fn next_frame(&self, grid: &Grid, screen: Screen) -> Option<Instant> {
        self.animates(grid, screen).then_some(self.due)
    }

    /// Moves the animated objects on that show, where that is due by `now`; whether any did.
    pub(super) fn animate(&mut self, grid: &Grid, screen: Screen, now: Instant) -> bool {
        let moves = self.due <= now && self.animates(grid, screen);
        if moves {
            self.due = now + FRAME;
        }
        moves
    }

    /// Whether an animated object on `screen` shows in the view of `grid`.
    fn animates(&self, grid: &Grid, screen: Screen) -> bool {
        let animated: Vec<u64> = self
            .objects
            .values()
            .filter(|object| object.style.animate && object.screen == screen)
            .map(|object| object.serial)
            .collect();
        !animated.is_empty()
            && (0..grid.lines()).any(|line| grid.view_serial(line).is_some_and(|serial| animated.contains(&serial)))
    }

    /// The serials of the rows the objects on `screen` are anchored to.
    pub(super) fn anchors(&self, screen: Screen) -> impl Iterator<Item = u64> + '_ {
        self.objects
            .values()
            .filter(move |object| object.screen == screen)
            .map(|object| object.serial)
    }

    /// Forgets the objects on `screen` whose rows went, as `alive` tells by their serials.
    pub(super) fn prune(&mut self, screen: Screen, alive: &dyn Fn(u64) -> bool) {
        self.objects
            .retain(|_, object| object.screen != screen || alive(object.serial));
    }

    /// Forgets the objects on the alternate screen, as switching screens does.
    pub(super) fn clear_alternate(&mut self) {
        self.objects.retain(|_, object| object.screen != Screen::Alternate);
    }
}
