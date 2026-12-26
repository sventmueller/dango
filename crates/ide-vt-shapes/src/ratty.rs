//! The fields of the Ratty Graphics Protocol (E27, F223; the text this follows is `ratty-graphics.md` of
//! <https://github.com/orhun/ratty>): how a placement looks, the ten camera presets, and the models a program
//! registers by a file beneath an `assets` folder of its directory or sends in base64 chunks.

use std::collections::HashMap;
use std::path::{Component, Path};

use crate::base64;
use crate::model::{self, Format};

/// The most base64 a model sent in chunks may take.
const MOST_ENCODED: usize = model::MOST_BYTES / 3 * 4 + 4;
/// The most models whose chunks may be coming at once.
const MOST_LOADS: usize = 4;
/// The most base64 the models whose chunks are coming may take together: one model's worth.
const MOST_IN_FLIGHT: usize = MOST_ENCODED;

/// The `s` reply: what the terminal takes.
pub const SUPPORT: &str = "v=1;fmt=obj|glb|stl;path=1;payload=1;chunk=1;anim=1;depth=1;color=1;brightness=1;transform=1;\
update=1;normalize=1;camera=1";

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

impl Style {
    /// Applies the fields `p` and `u` share; a value that does not read is passed over.
    pub fn apply(&mut self, params: &HashMap<&str, &str>) {
        let float = |key: &str| {
            params
                .get(key)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
        };
        if let Some(animate) = params.get("animate") {
            self.animate = *animate == "1";
        }
        if let Some(v) = float("scale") {
            self.scale = v.max(0.001);
        }
        if let Some(v) = float("depth") {
            self.depth = v;
        }
        if let Some(v) = float("brightness") {
            self.brightness = v.max(0.0);
        }
        if let Some(colour) = params.get("color") {
            self.color = u32::from_str_radix(colour, 16)
                .ok()
                .filter(|_| colour.len() == 6)
                .map(|rgb| [16, 8, 0].map(|shift| u8::try_from((rgb >> shift) & 0xff).unwrap_or(0)));
        }
        for (i, key) in ["px", "py", "pz"].iter().enumerate() {
            if let Some(v) = float(key) {
                self.offset[i] = v;
            }
        }
        for (i, key) in ["rx", "ry", "rz"].iter().enumerate() {
            if let Some(v) = float(key) {
                self.rotation[i] = v;
            }
        }
        for (i, key) in ["sx", "sy", "sz"].iter().enumerate() {
            if let Some(v) = float(key) {
                self.scale3[i] = v.max(0.001);
            }
        }
    }
}

/// How the terminal is looked at (the `c` verb).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraKind {
    Flat,
    Ortho,
    Persp,
    Mobius,
}

/// The camera presets and which of them is in use.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cameras {
    presets: [Camera; 10],
    active: usize,
}

impl Cameras {
    /// The camera in use.
    pub fn active(&self) -> Camera {
        self.presets[self.active]
    }

    /// The `c` verb: changes a preset by the fields given and takes it into use where asked.
    pub fn set(&mut self, params: &HashMap<&str, &str>) {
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
        let camera = &mut self.presets[slot];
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
            self.active = slot;
        }
    }
}

/// A model a program registered, still to be read.
#[derive(Debug)]
pub struct Registration {
    pub id: u32,
    pub format: Format,
    /// Whether an OBJ is fitted into the unit cube.
    pub normalize: bool,
    pub source: Source,
}

/// Where a registered model's file comes from.
#[derive(Debug)]
pub enum Source {
    /// Its bytes, sent in chunks.
    Sent(Vec<u8>),
    /// A file beneath an `assets` folder of the program's directory, by its path of plain names only.
    Asset(String),
}

/// The models whose chunks are still coming, by id, the oldest first.
#[derive(Debug, Default)]
pub struct Loads(Vec<(u32, Loading)>);

/// A model whose chunks are still coming.
#[derive(Debug)]
struct Loading {
    format: Format,
    normalize: bool,
    data: Vec<u8>,
}

impl Loads {
    /// The `r` verb with its `fields`: the model to read and the id it is registered under, once all of it came.
    pub fn register(&mut self, fields: &[&[u8]]) -> Option<Registration> {
        let all = params(fields);
        let id = all.get("id").and_then(|id| id.parse::<u32>().ok())?;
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
            let loading = self.chunk(id, &all, payload)?;
            return Some(Registration {
                id,
                format: loading.format,
                normalize: loading.normalize,
                source: Source::Sent(base64(&loading.data)?),
            });
        }
        let format = all.get("fmt").and_then(|name| Format::named(name))?;
        let path = all.get("path").filter(|path| asset_path(path))?;
        Some(Registration {
            id,
            format,
            normalize: all.get("normalize").copied() != Some("0"),
            source: Source::Asset((*path).to_owned()),
        })
    }

    /// Adds `payload` to the load of model `id`; the load once its last chunk came. Past the most loads or bytes in
    /// flight the oldest other loads go, and a load past its own limit goes itself, without a word, as the protocol
    /// has no answer for a refused load.
    fn chunk(&mut self, id: u32, all: &HashMap<&str, &str>, payload: &[u8]) -> Option<Loading> {
        let loading = &mut self.0;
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

/// The `key=value` fields of a message.
pub fn params<'a>(fields: &[&'a [u8]]) -> HashMap<&'a str, &'a str> {
    fields
        .iter()
        .filter_map(|field| std::str::from_utf8(field).ok()?.split_once('='))
        .collect()
}
