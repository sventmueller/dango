//! The Ratty Graphics Protocol (E27, F223; the text this follows is `~/.cache/tapa-specs/ratty/ratty-graphics.md`):
//! 3D models registered by id from a file beneath an `assets` folder of the program's directory or sent in base64
//! chunks, placed around a cell, updated, deleted, and ten camera presets. Placements scroll with their row, as
//! Ratty's do, and a new placement takes the place of those it overlaps.

use std::collections::HashMap;
use std::path::{Component, Path};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::Terminal;
use super::loads::Then;
use crate::graphics::load::{Failure, Outcome, Source, Work};
use crate::graphics::{Medium, Screen};
use crate::model::{self, Format, Model};

/// The most models a session keeps registered.
const MOST_MODELS: usize = 64;
/// The most placements a session keeps.
const MOST_OBJECTS: usize = 256;
/// The most base64 a model sent in chunks may take.
const MOST_ENCODED: usize = model::MOST_BYTES / 3 * 4 + 4;
/// The most models whose chunks may be coming at once.
const MOST_LOADS: usize = 4;
/// The most base64 the models whose chunks are coming may take together: one model's worth.
const MOST_IN_FLIGHT: usize = MOST_ENCODED;
/// How often a frame of an animated object is drawn.
const FRAME: Duration = Duration::from_millis(16);

/// The `s` reply: what this terminal takes.
const SUPPORT: &str = "v=1;fmt=obj|glb|stl;path=1;payload=1;chunk=1;anim=1;depth=1;color=1;brightness=1;transform=1;\
update=1;normalize=1;camera=1";

/// A session's models, placements and cameras.
#[derive(Debug)]
pub(crate) struct Ratty {
    models: HashMap<u32, Arc<Model>>,
    /// The models whose chunks are still coming, by id, the oldest first.
    loading: Vec<(u32, Loading)>,
    objects: HashMap<u32, Object>,
    cameras: [Camera; 10],
    active: usize,
    /// When the session started, from which animations count their time.
    epoch: Instant,
    next_key: u64,
}

impl Default for Ratty {
    fn default() -> Ratty {
        Ratty {
            models: HashMap::new(),
            loading: Vec::new(),
            objects: HashMap::new(),
            cameras: [Camera::default(); 10],
            active: 0,
            epoch: Instant::now(),
            next_key: 0,
        }
    }
}

/// A model whose chunks are still coming.
#[derive(Debug)]
struct Loading {
    format: Format,
    normalize: bool,
    data: Vec<u8>,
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

/// How a placement looks; the fields `p` and `u` set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Spins, tilts and bobs as Ratty's default animation does.
    pub animate: bool,
    /// Scales the model beyond filling its cells.
    pub scale: f32,
    /// Lifts the object towards the viewer and turns it to an oblique view where positive.
    pub depth: f32,
    /// Tints the model.
    pub color: Option<[u8; 3]>,
    /// Multiplies the light.
    pub brightness: f32,
    /// Offsets as fractions of the terminal's width and height, and depth.
    pub offset: [f32; 3],
    /// Rotation about x, y and z in degrees.
    pub rotation: [f32; 3],
    /// Scale along x, y and z.
    pub scale3: [f32; 3],
}

impl Default for Style {
    fn default() -> Style {
        Style {
            animate: false,
            scale: 1.0,
            depth: 0.0,
            color: None,
            brightness: 1.0,
            offset: [0.0; 3],
            rotation: [0.0; 3],
            scale3: [1.0; 3],
        }
    }
}

/// How the terminal is looked at (the `c` verb).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// How the terminal is shown.
    pub kind: CameraKind,
    /// The orthographic scale, at least 0.01.
    pub scale: f32,
    /// The vertical field of view in degrees.
    pub fov: f32,
    /// Pan right, pan up and dolly back, in the terminal's pixels.
    pub pan: [f32; 3],
    /// Pitch, yaw and roll in degrees.
    pub rotation: [f32; 3],
}

impl Default for Camera {
    fn default() -> Camera {
        // Ratty's default pose: a little turned and tilted, so a 3D view shows that it is one.
        Camera {
            kind: CameraKind::Flat,
            scale: 1.0,
            fov: 50.0,
            pan: [0.0; 3],
            rotation: [0.08f32.to_degrees(), 0.18f32.to_degrees(), 0.0],
        }
    }
}

/// A camera preset's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the protocol's own names")]
pub enum CameraKind {
    Flat,
    Ortho,
    Persp,
    Mobius,
}

/// An object to draw: its model, the cells it takes in pixels from the top left of the first cell (x, y, width,
/// height), the terminal's size in pixels, how it looks, and the seconds its animation has run.
#[derive(Debug, Clone)]
pub struct Drawn3d {
    /// The model.
    pub model: Arc<Model>,
    /// Its cells, x, y, width and height.
    pub cells: [f64; 4],
    /// The terminal's width and height.
    pub screen: [f64; 2],
    /// A cell's height, which an animated object bobs by a part of.
    pub cell_height: f64,
    /// How it looks.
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
            b"s" => self.reply(format!("\x1b_ratty;g;s;{SUPPORT}\x1b\\")),
            b"r" => self.ratty_register(rest),
            b"p" => self.ratty_place(&params(rest)),
            b"u" => self.ratty_update(&params(rest)),
            b"d" => match params(rest).get("id").and_then(|id| id.parse::<u32>().ok()) {
                Some(id) => {
                    self.ratty.objects.remove(&id);
                    self.ratty.models.remove(&id);
                }
                None => {
                    self.ratty.objects.clear();
                    self.ratty.models.clear();
                }
            },
            b"c" => self.ratty_camera(&params(rest)),
            _ => {}
        }
    }

    fn ratty_register(&mut self, fields: &[&[u8]]) {
        let all = params(fields);
        let Some(id) = all.get("id").and_then(|id| id.parse::<u32>().ok()) else {
            return;
        };
        if all.get("source").copied() == Some("payload") {
            // The payload is the last field; base64 may end in `=`, so it is told from a key by the key's name.
            let keys = ["id", "fmt", "source", "more", "name", "normalize"];
            let is_key = |field: &[u8]| {
                std::str::from_utf8(field)
                    .ok()
                    .and_then(|text| text.split_once('='))
                    .is_some_and(|(key, _)| keys.contains(&key))
            };
            let payload = fields
                .last()
                .filter(|field| !is_key(field))
                .copied()
                .unwrap_or_default();
            let Some(loading) = self.ratty_chunk(id, &all, payload) else {
                return;
            };
            if let Some(bytes) = super::perform::base64(&loading.data) {
                self.ratty_keep(id, loading.format, &bytes, loading.normalize);
            }
            return;
        }
        let (Some(format), Some(path)) = (all.get("fmt").and_then(|name| Format::named(name)), all.get("path")) else {
            return;
        };
        if !asset_path(path) {
            return;
        }
        let source = Source::Named {
            medium: Medium::Asset,
            name: (*path).to_string(),
            offset: 0,
            size: u64::try_from(model::MOST_BYTES).unwrap_or(0),
        };
        self.ratty_load(id, format, source, all.get("normalize").copied() != Some("0"));
    }

    /// Adds `payload` to the load of model `id`; the load once its last chunk came. Past the most loads or bytes in
    /// flight the oldest other loads go, and a load past its own limit goes itself, without a word, as the protocol
    /// has no answer for a refused load.
    fn ratty_chunk(&mut self, id: u32, all: &HashMap<&str, &str>, payload: &[u8]) -> Option<Loading> {
        let loading = &mut self.ratty.loading;
        let mut at = match loading.iter().position(|(known, _)| *known == id) {
            Some(at) => at,
            None => {
                if loading.len() >= MOST_LOADS {
                    loading.remove(0);
                }
                loading.push((
                    id,
                    Loading {
                        format: all
                            .get("fmt")
                            .and_then(|name| Format::named(name))
                            .unwrap_or(Format::Obj),
                        normalize: all.get("normalize").copied() != Some("0"),
                        data: Vec::new(),
                    },
                ));
                loading.len() - 1
            }
        };
        if loading[at].1.data.len() + payload.len() > MOST_ENCODED {
            loading.remove(at);
            return None;
        }
        while loading.iter().map(|(_, load)| load.data.len()).sum::<usize>() + payload.len() > MOST_IN_FLIGHT {
            let Some(oldest) = (0..loading.len()).find(|&index| index != at) else {
                break;
            };
            loading.remove(oldest);
            if oldest < at {
                at -= 1;
            }
        }
        loading[at].1.data.extend_from_slice(payload);
        if all.get("more").copied() == Some("1") {
            return None;
        }
        Some(loading.remove(at).1)
    }

    fn ratty_keep(&mut self, id: u32, format: Format, bytes: &[u8], normalize: bool) {
        self.ratty_load(id, format, Source::Sent(bytes.to_vec()), normalize);
    }

    /// Reads the model `source` holds, at once or by the owner (`start_load`), to register it as `id`.
    fn ratty_load(&mut self, id: u32, format: Format, source: Source, normalize: bool) {
        if self.ratty.models.len() >= MOST_MODELS && !self.ratty.models.contains_key(&id) {
            return;
        }
        self.ratty.next_key += 1;
        let work = Work::Model {
            source,
            format,
            normalize,
            key: self.ratty.next_key,
        };
        self.start_load(work, Then::Model(id));
    }

    /// Registers the model a load read as `id`.
    pub(super) fn ratty_loaded(&mut self, id: u32, outcome: Result<Outcome, Failure>) {
        let Ok(Outcome::Model(model)) = outcome else {
            return;
        };
        if self.ratty.models.len() < MOST_MODELS || self.ratty.models.contains_key(&id) {
            self.ratty.models.insert(id, Arc::new(model));
        }
    }

    fn ratty_place(&mut self, params: &HashMap<&str, &str>) {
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
        let Some(model) = self.ratty.models.get(&id).cloned() else {
            return;
        };
        let (width, height) = (width.clamp(1, self.size.columns), height.clamp(1, self.size.lines));
        let top = row.saturating_sub((height - 1).div_ceil(2)).min(self.size.lines - 1);
        let left = column
            .saturating_sub((width - 1).div_ceil(2))
            .min(self.size.columns - 1);
        // The objects the new one overlaps go, as in Ratty.
        let area = (top, top + height, left, left + width);
        let rows: Vec<u64> = self.grid.rows.iter().map(|row| row.serial).collect();
        let screen = self.screen();
        self.ratty.objects.retain(|known, object| {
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
        let mut style = self
            .ratty
            .objects
            .get(&id)
            .map_or_else(Style::default, |object| object.style);
        restyle(&mut style, params);
        if self.ratty.objects.len() >= MOST_OBJECTS && !self.ratty.objects.contains_key(&id) {
            return;
        }
        self.ratty.objects.insert(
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

    fn ratty_update(&mut self, params: &HashMap<&str, &str>) {
        let Some(id) = params.get("id").and_then(|id| id.parse::<u32>().ok()) else {
            return;
        };
        if let Some(object) = self.ratty.objects.get_mut(&id) {
            restyle(&mut object.style, params);
        }
    }

    fn ratty_camera(&mut self, params: &HashMap<&str, &str>) {
        let Some(slot) = params
            .get("id")
            .and_then(|id| id.parse::<usize>().ok())
            .filter(|slot| *slot < 10)
        else {
            return;
        };
        let set = match params.get("set").copied() {
            None | Some("0") => false,
            Some("1") => true,
            Some(_) => return,
        };
        let kind = match params.get("type").copied() {
            None => None,
            Some("Flat") => Some(CameraKind::Flat),
            Some("Ortho") => Some(CameraKind::Ortho),
            Some("Persp") => Some(CameraKind::Persp),
            Some("Mobius") => Some(CameraKind::Mobius),
            Some(_) => return,
        };
        let mut numbers = HashMap::new();
        for key in ["scale", "fov", "px", "py", "pz", "rx", "ry", "rz"] {
            if let Some(value) = params.get(key) {
                match value.parse::<f32>() {
                    Ok(v) if v.is_finite() => numbers.insert(key, v),
                    _ => return,
                };
            }
        }
        let camera = &mut self.ratty.cameras[slot];
        if let Some(kind) = kind {
            camera.kind = kind;
        }
        if let Some(&scale) = numbers.get("scale").filter(|scale| **scale >= 0.01) {
            camera.scale = scale;
        }
        if let Some(&fov) = numbers.get("fov").filter(|fov| (2.87..=177.13).contains(*fov)) {
            camera.fov = fov;
        }
        for (i, key) in ["px", "py", "pz"].iter().enumerate() {
            if let Some(&v) = numbers.get(key) {
                camera.pan[i] = v;
            }
        }
        for (i, key) in ["rx", "ry", "rz"].iter().enumerate() {
            if let Some(&v) = numbers.get(key) {
                camera.rotation[i] = v;
            }
        }
        if set {
            self.ratty.active = slot;
        }
    }

    /// The camera the terminal is looked at with.
    pub fn camera(&self) -> Camera {
        self.ratty.cameras[self.ratty.active]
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
        let (cell_width, cell_height) = (f64::from(self.graphics.cell.0), f64::from(self.graphics.cell.1));
        let screen = self.screen();
        let seconds = self.ratty.epoch.elapsed().as_secs_f32();
        let mut drawn: Vec<(u32, Drawn3d)> = self
            .ratty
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
                        screen: [
                            self.size.columns as f64 * cell_width,
                            self.size.lines as f64 * cell_height,
                        ],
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

    /// When an animated object next needs a frame.
    pub(super) fn ratty_next_frame(&self) -> Option<Instant> {
        self.ratty_animates().then(|| Instant::now() + FRAME)
    }

    /// Whether an animated object shows, so a new frame is due.
    pub(super) fn ratty_animates(&self) -> bool {
        let screen = self.screen();
        let animated: Vec<u64> = self
            .ratty
            .objects
            .values()
            .filter(|object| object.style.animate && object.screen == screen)
            .map(|object| object.serial)
            .collect();
        !animated.is_empty()
            && (0..self.size.lines).any(|line| {
                self.grid
                    .view_serial(line)
                    .is_some_and(|serial| animated.contains(&serial))
            })
    }

    /// The serials of the rows the objects on `screen` are anchored to.
    pub(super) fn ratty_anchors(&self, screen: Screen) -> impl Iterator<Item = u64> + '_ {
        self.ratty
            .objects
            .values()
            .filter(move |object| object.screen == screen)
            .map(|object| object.serial)
    }

    /// Forgets the objects on `screen` whose rows went, as `alive` tells by their serials.
    pub(super) fn prune_objects(&mut self, screen: Screen, alive: &dyn Fn(u64) -> bool) {
        self.ratty
            .objects
            .retain(|_, object| object.screen != screen || alive(object.serial));
    }

    /// Forgets the objects on the alternate screen, as switching screens does.
    pub(super) fn clear_alternate_objects(&mut self) {
        self.ratty
            .objects
            .retain(|_, object| object.screen != Screen::Alternate);
    }

    /// Forgets everything, as a full reset does.
    pub(super) fn reset_ratty(&mut self) {
        self.ratty = Ratty::default();
    }
}

/// Whether `path` names a file beneath an `assets` folder by plain names only, so it cannot leave it through `..`
/// or start from the root, as Ratty asks.
fn asset_path(path: &str) -> bool {
    let path = Path::new(path);
    path.components().all(|part| matches!(part, Component::Normal(_)))
        && path
            .components()
            .any(|part| part == Component::Normal("assets".as_ref()))
}

/// Applies the fields `p` and `u` share to `style`; a value that does not read is passed over.
fn restyle(style: &mut Style, params: &HashMap<&str, &str>) {
    let float = |key: &str| {
        params
            .get(key)
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
    };
    if let Some(animate) = params.get("animate") {
        style.animate = *animate == "1";
    }
    if let Some(v) = float("scale") {
        style.scale = v.max(0.001);
    }
    if let Some(v) = float("depth") {
        style.depth = v;
    }
    if let Some(v) = float("brightness") {
        style.brightness = v.max(0.0);
    }
    if let Some(colour) = params.get("color") {
        style.color = u32::from_str_radix(colour, 16)
            .ok()
            .filter(|_| colour.len() == 6)
            .map(|rgb| [16, 8, 0].map(|shift| u8::try_from((rgb >> shift) & 0xff).unwrap_or(0)));
    }
    for (i, key) in ["px", "py", "pz"].iter().enumerate() {
        if let Some(v) = float(key) {
            style.offset[i] = v;
        }
    }
    for (i, key) in ["rx", "ry", "rz"].iter().enumerate() {
        if let Some(v) = float(key) {
            style.rotation[i] = v;
        }
    }
    for (i, key) in ["sx", "sy", "sz"].iter().enumerate() {
        if let Some(v) = float(key) {
            style.scale3[i] = v.max(0.001);
        }
    }
}

/// The `key=value` fields of a message.
fn params<'a>(fields: &[&'a [u8]]) -> HashMap<&'a str, &'a str> {
    fields
        .iter()
        .filter_map(|field| std::str::from_utf8(field).ok()?.split_once('='))
        .collect()
}
