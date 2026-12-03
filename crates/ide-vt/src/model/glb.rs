//! Binary glTF 2.0 (GLB): the default scene's nodes with their transforms, each mesh primitive of triangles, strips or
//! fans with its positions, normals, texture coordinates and colours, and its material's base colour and colour
//! texture, which the loader decodes. Everything must be in the file, as Ratty asks: an external or data URI and any
//! required extension are refused.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use super::{MOST_TRIANGLES, MOST_VERTICES, Mesh, Refusal};
use crate::graphics::{Loader, Pixels};

/// The most nodes walked, and how deep.
const MOST_NODES: usize = 4096;
const MOST_DEPTH: usize = 32;
/// The longest side a texture keeps.
const TEXTURE_SIDE: u32 = 2048;

const JSON: u32 = 0x4e4f_534a;
const BIN: u32 = 0x004e_4942;

type Matrix = [f32; 16];
const IDENTITY: Matrix = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// The meshes of the GLB file `bytes`.
pub(super) fn read(bytes: &[u8], loader: Option<&dyn Loader>) -> Result<Vec<Mesh>, Refusal> {
    let word = |at: usize| -> Result<u32, Refusal> {
        let b = bytes.get(at..at + 4).ok_or(Refusal::Malformed)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if bytes.get(..4) != Some(b"glTF") || word(4)? != 2 {
        return Err(Refusal::Malformed);
    }
    let (mut json, mut bin) = (None, &[][..]);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let length = usize::try_from(word(at)?).map_err(|_| Refusal::Malformed)?;
        let kind = word(at + 4)?;
        let data = bytes.get(at + 8..at + 8 + length).ok_or(Refusal::Malformed)?;
        match kind {
            JSON if json.is_none() => json = Some(data),
            BIN => bin = data,
            _ => {}
        }
        at += 8 + length;
    }
    let json: Value = serde_json::from_slice(json.ok_or(Refusal::Malformed)?).map_err(|_| Refusal::Malformed)?;
    let required = json
        .get("extensionsRequired")
        .and_then(Value::as_array)
        .is_some_and(|list| list.iter().any(|name| name.as_str() != Some("KHR_materials_unlit")));
    let external = array(&json, "buffers")
        .iter()
        .chain(array(&json, "images"))
        .any(|item| item.get("uri").is_some());
    if required || external {
        return Err(Refusal::Unsupported);
    }
    let mut reader = Reader {
        json: &json,
        bin,
        loader,
        textures: HashMap::new(),
        meshes: Vec::new(),
        visited: 0,
    };
    let scene = json.get("scene").and_then(Value::as_u64).unwrap_or(0);
    let roots: Vec<u64> = match array(&json, "scenes").get(usize::try_from(scene).map_err(|_| Refusal::Malformed)?) {
        Some(scene) => array(scene, "nodes").iter().filter_map(Value::as_u64).collect(),
        // A file without scenes shows every node no other node holds.
        None => (0..u64::try_from(array(&json, "nodes").len()).unwrap_or(0)).collect(),
    };
    for root in roots {
        reader.node(root, IDENTITY, 0)?;
    }
    Ok(reader.meshes)
}

/// A JSON number as glTF's single-precision floats hold it.
fn narrow(value: f64) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "glTF numbers are single-precision floats"
    )]
    let value = value as f32;
    value
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn index(value: &Value, key: &str) -> Option<usize> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
}

struct Reader<'a> {
    json: &'a Value,
    bin: &'a [u8],
    loader: Option<&'a dyn Loader>,
    textures: HashMap<usize, Option<Arc<Pixels>>>,
    meshes: Vec<Mesh>,
    visited: usize,
}

impl Reader<'_> {
    fn node(&mut self, at: u64, parent: Matrix, depth: usize) -> Result<(), Refusal> {
        self.visited += 1;
        if depth > MOST_DEPTH || self.visited > MOST_NODES {
            return Err(Refusal::TooLarge);
        }
        let node = array(self.json, "nodes")
            .get(usize::try_from(at).map_err(|_| Refusal::Malformed)?)
            .ok_or(Refusal::Malformed)?;
        let world = multiply(parent, local(node)?);
        if let Some(mesh) = index(node, "mesh") {
            let mesh = array(self.json, "meshes").get(mesh).ok_or(Refusal::Malformed)?;
            for primitive in array(mesh, "primitives") {
                self.primitive(primitive, &world)?;
            }
        }
        for child in array(node, "children").iter().filter_map(Value::as_u64) {
            self.node(child, world, depth + 1)?;
        }
        Ok(())
    }

    fn primitive(&mut self, primitive: &Value, world: &Matrix) -> Result<(), Refusal> {
        let mode = primitive.get("mode").and_then(Value::as_u64).unwrap_or(4);
        if !matches!(mode, 4..=6) {
            return Ok(());
        }
        let attributes = primitive.get("attributes").ok_or(Refusal::Malformed)?;
        let position = index(attributes, "POSITION").ok_or(Refusal::Malformed)?;
        let positions: Vec<[f32; 3]> = self
            .floats::<3>(position)?
            .into_iter()
            .map(|p| point(world, p))
            .collect();
        let total: usize = self.meshes.iter().map(|mesh| mesh.positions.len()).sum::<usize>() + positions.len();
        if total > MOST_VERTICES {
            return Err(Refusal::TooLarge);
        }
        let count = positions.len();
        let normals = match index(attributes, "NORMAL") {
            Some(at) => self
                .floats::<3>(at)?
                .into_iter()
                .map(|n| super::normalized(direction(world, n)))
                .collect(),
            None => Vec::new(),
        };
        let uvs = match index(attributes, "TEXCOORD_0") {
            Some(at) => self.floats::<2>(at)?,
            None => Vec::new(),
        };
        let colors = match index(attributes, "COLOR_0") {
            Some(at) => self.colors(at)?,
            None => Vec::new(),
        };
        let sequence = match index(primitive, "indices") {
            Some(at) => self.indices(at)?,
            None => (0..u32::try_from(count).map_err(|_| Refusal::TooLarge)?).collect(),
        };
        if sequence
            .iter()
            .any(|&i| usize::try_from(i).map_or(true, |i| i >= count))
        {
            return Err(Refusal::Malformed);
        }
        let indices = triangles(&sequence, mode);
        if self.meshes.iter().map(|mesh| mesh.indices.len()).sum::<usize>() + indices.len() > MOST_TRIANGLES * 3 {
            return Err(Refusal::TooLarge);
        }
        let (base, texture) = self.material(primitive)?;
        let keep = |len: usize| len == count;
        self.meshes.push(Mesh {
            normals: if keep(normals.len()) { normals } else { Vec::new() },
            uvs: if keep(uvs.len()) { uvs } else { Vec::new() },
            colors: if keep(colors.len()) { colors } else { Vec::new() },
            positions,
            indices,
            base,
            texture,
        });
        Ok(())
    }

    /// The base colour factor and colour texture of a primitive's material.
    fn material(&mut self, primitive: &Value) -> Result<([f32; 4], Option<Arc<Pixels>>), Refusal> {
        let Some(material) = index(primitive, "material").and_then(|at| array(self.json, "materials").get(at)) else {
            return Ok(([1.0; 4], None));
        };
        let pbr = material.get("pbrMetallicRoughness");
        let factor = pbr.map(|pbr| array(pbr, "baseColorFactor")).unwrap_or_default();
        let base = match factor {
            [r, g, b, a] => [r, g, b, a].map(|v| narrow(v.as_f64().unwrap_or(1.0))),
            _ => [1.0; 4],
        };
        let texture = pbr
            .and_then(|pbr| pbr.get("baseColorTexture"))
            .and_then(|texture| index(texture, "index"))
            .and_then(|at| array(self.json, "textures").get(at))
            .and_then(|texture| index(texture, "source"));
        let texture = match texture {
            Some(image) => self.texture(image)?,
            None => None,
        };
        Ok((base, texture))
    }

    /// The picture `image` holds in a buffer view, decoded by the loader once.
    fn texture(&mut self, image: usize) -> Result<Option<Arc<Pixels>>, Refusal> {
        if let Some(known) = self.textures.get(&image) {
            return Ok(known.clone());
        }
        let view = array(self.json, "images")
            .get(image)
            .and_then(|image| index(image, "bufferView"));
        let bytes = match view {
            Some(view) => self.view(view)?.0,
            None => return Ok(None),
        };
        let pixels = self
            .loader
            .and_then(|loader| loader.decode(bytes))
            .map(|pixels| Arc::new(shrink(pixels, TEXTURE_SIDE)));
        self.textures.insert(image, pixels.clone());
        Ok(pixels)
    }

    /// A buffer view's bytes in the binary chunk and its stride.
    fn view(&self, at: usize) -> Result<(&[u8], Option<usize>), Refusal> {
        let view = array(self.json, "bufferViews").get(at).ok_or(Refusal::Malformed)?;
        if index(view, "buffer").unwrap_or(0) != 0 {
            return Err(Refusal::Unsupported);
        }
        let offset = index(view, "byteOffset").unwrap_or(0);
        let length = index(view, "byteLength").ok_or(Refusal::Malformed)?;
        let bytes = self
            .bin
            .get(offset..offset.checked_add(length).ok_or(Refusal::Malformed)?)
            .ok_or(Refusal::Malformed)?;
        Ok((bytes, index(view, "byteStride")))
    }

    /// The elements of accessor `at`: their bytes, how many, how many components each, the component type and
    /// whether integers stand for fractions.
    fn elements(&self, at: usize) -> Result<Vec<Vec<f32>>, Refusal> {
        let accessor = array(self.json, "accessors").get(at).ok_or(Refusal::Malformed)?;
        if accessor.get("sparse").is_some() {
            return Err(Refusal::Unsupported);
        }
        let count = index(accessor, "count").ok_or(Refusal::Malformed)?;
        if count > MOST_VERTICES * 3 {
            return Err(Refusal::TooLarge);
        }
        let components = match accessor.get("type").and_then(Value::as_str) {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            _ => return Err(Refusal::Unsupported),
        };
        let kind = accessor
            .get("componentType")
            .and_then(Value::as_u64)
            .ok_or(Refusal::Malformed)?;
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(Refusal::Malformed),
        };
        let normalized = accessor.get("normalized").and_then(Value::as_bool).unwrap_or(false);
        let Some(view) = index(accessor, "bufferView") else {
            return Ok(vec![vec![0.0; components]; count]);
        };
        let (bytes, stride) = self.view(view)?;
        let offset = index(accessor, "byteOffset").unwrap_or(0);
        let element = size * components;
        let stride = stride.unwrap_or(element).max(element);
        let needed = if count == 0 {
            0
        } else {
            offset + (count - 1) * stride + element
        };
        if needed > bytes.len() {
            return Err(Refusal::Malformed);
        }
        let value = |at: usize| -> f32 {
            let b = &bytes[at..at + size];
            let raw = match kind {
                5120 => f32::from(i8::from_le_bytes([b[0]])),
                5121 => f32::from(b[0]),
                5122 => f32::from(i16::from_le_bytes([b[0], b[1]])),
                5123 => f32::from(u16::from_le_bytes([b[0], b[1]])),
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "an index or colour, far within f32's whole numbers"
                )]
                5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            };
            match (normalized, kind) {
                (true, 5120) => (raw / 127.0).max(-1.0),
                (true, 5121) => raw / 255.0,
                (true, 5122) => (raw / 32767.0).max(-1.0),
                (true, 5123) => raw / 65535.0,
                _ => raw,
            }
        };
        let elements: Vec<Vec<f32>> = (0..count)
            .map(|i| (0..components).map(|c| value(offset + i * stride + c * size)).collect())
            .collect();
        if elements.iter().flatten().any(|v| !v.is_finite()) {
            return Err(Refusal::Malformed);
        }
        Ok(elements)
    }

    fn floats<const N: usize>(&self, at: usize) -> Result<Vec<[f32; N]>, Refusal> {
        self.elements(at)?
            .into_iter()
            .map(|element| {
                element
                    .get(..N)
                    .and_then(|values| values.try_into().ok())
                    .ok_or(Refusal::Malformed)
            })
            .collect()
    }

    fn colors(&self, at: usize) -> Result<Vec<[f32; 4]>, Refusal> {
        Ok(self
            .elements(at)?
            .into_iter()
            .map(|c| {
                [
                    c.first().copied().unwrap_or(1.0),
                    c.get(1).copied().unwrap_or(1.0),
                    c.get(2).copied().unwrap_or(1.0),
                    c.get(3).copied().unwrap_or(1.0),
                ]
            })
            .collect())
    }

    fn indices(&self, at: usize) -> Result<Vec<u32>, Refusal> {
        self.elements(at)?
            .into_iter()
            .map(|element| {
                let value = element.first().copied().ok_or(Refusal::Malformed)?;
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "checked to be a whole number in u32's range"
                )]
                let index = value as u32;
                (value >= 0.0 && value.fract() == 0.0 && value <= u32::MAX as f32)
                    .then_some(index)
                    .ok_or(Refusal::Malformed)
            })
            .collect()
    }
}

/// Triangles from a list, a strip or a fan.
fn triangles(sequence: &[u32], mode: u64) -> Vec<u32> {
    match mode {
        5 => (2..sequence.len())
            .flat_map(|i| {
                if i % 2 == 0 {
                    [sequence[i - 2], sequence[i - 1], sequence[i]]
                } else {
                    [sequence[i - 1], sequence[i - 2], sequence[i]]
                }
            })
            .collect(),
        6 => (2..sequence.len())
            .flat_map(|i| [sequence[0], sequence[i - 1], sequence[i]])
            .collect(),
        _ => sequence[..sequence.len() / 3 * 3].to_vec(),
    }
}

/// A node's own transform: its matrix, else translation, rotation and scale.
fn local(node: &Value) -> Result<Matrix, Refusal> {
    let numbers = |key: &str| -> Option<Vec<f32>> {
        node.get(key)?
            .as_array()?
            .iter()
            .map(|v| v.as_f64().map(narrow))
            .collect()
    };
    if let Some(matrix) = numbers("matrix") {
        return matrix.try_into().map_err(|_| Refusal::Malformed);
    }
    let t = numbers("translation").unwrap_or_else(|| vec![0.0; 3]);
    let r = numbers("rotation").unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0]);
    let s = numbers("scale").unwrap_or_else(|| vec![1.0; 3]);
    let [tx, ty, tz] = <[f32; 3]>::try_from(t).map_err(|_| Refusal::Malformed)?;
    let [x, y, z, w] = <[f32; 4]>::try_from(r).map_err(|_| Refusal::Malformed)?;
    let [sx, sy, sz] = <[f32; 3]>::try_from(s).map_err(|_| Refusal::Malformed)?;
    // Column-major, as glTF writes matrices: rotation from the quaternion, columns scaled, translation last.
    Ok([
        (1.0 - 2.0 * (y * y + z * z)) * sx,
        (2.0 * (x * y + z * w)) * sx,
        (2.0 * (x * z - y * w)) * sx,
        0.0,
        (2.0 * (x * y - z * w)) * sy,
        (1.0 - 2.0 * (x * x + z * z)) * sy,
        (2.0 * (y * z + x * w)) * sy,
        0.0,
        (2.0 * (x * z + y * w)) * sz,
        (2.0 * (y * z - x * w)) * sz,
        (1.0 - 2.0 * (x * x + y * y)) * sz,
        0.0,
        tx,
        ty,
        tz,
        1.0,
    ])
}

/// `a` after `b`, column-major.
fn multiply(a: Matrix, b: Matrix) -> Matrix {
    let mut out = [0.0; 16];
    for column in 0..4 {
        for row in 0..4 {
            out[column * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum();
        }
    }
    out
}

fn point(m: &Matrix, [x, y, z]: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r] * x + m[4 + r] * y + m[8 + r] * z + m[12 + r])
}

fn direction(m: &Matrix, [x, y, z]: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r] * x + m[4 + r] * y + m[8 + r] * z)
}

/// `pixels` no wider or higher than `side`, every other pixel dropped as often as that takes.
fn shrink(pixels: Pixels, side: u32) -> Pixels {
    let mut pixels = pixels;
    while pixels.width > side || pixels.height > side {
        let (width, height) = (pixels.width.div_ceil(2), pixels.height.div_ceil(2));
        let mut rgba = Vec::with_capacity(usize::try_from(width * height * 4).unwrap_or(0));
        for y in 0..height {
            for x in 0..width {
                let at = usize::try_from(((y * 2) * pixels.width + x * 2) * 4).unwrap_or(0);
                rgba.extend_from_slice(&pixels.rgba[at..at + 4]);
            }
        }
        pixels = Pixels { width, height, rgba };
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIANGLE: &str = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"translation":[2,0,0]}],
"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":0}]}],
"materials":[{"pbrMetallicRoughness":{"baseColorFactor":[1,0,0,1]}}],
"buffers":[{"byteLength":44}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":6}],
"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}]}"#;

    /// A GLB of `json` and one triangle's positions and indices.
    fn glb(json: &str) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend(v.to_le_bytes());
        }
        bin.extend([0u16, 1, 2].iter().flat_map(|i| i.to_le_bytes()));
        bin.extend([0, 0]);
        let mut json = json.as_bytes().to_vec();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut glb = b"glTF".to_vec();
        glb.extend(2u32.to_le_bytes());
        glb.extend(
            u32::try_from(12 + 8 + json.len() + 8 + bin.len())
                .unwrap()
                .to_le_bytes(),
        );
        glb.extend(u32::try_from(json.len()).unwrap().to_le_bytes());
        glb.extend(JSON.to_le_bytes());
        glb.extend(&json);
        glb.extend(u32::try_from(bin.len()).unwrap().to_le_bytes());
        glb.extend(BIN.to_le_bytes());
        glb.extend(&bin);
        glb
    }

    #[test]
    fn a_triangle_comes_out_moved_by_its_node_with_its_material() {
        let meshes = read(&glb(TRIANGLE), None).unwrap();
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].positions, [[2.0, 0.0, 0.0], [3.0, 0.0, 0.0], [2.0, 1.0, 0.0]]);
        assert_eq!(meshes[0].indices, [0, 1, 2]);
        assert_eq!(meshes[0].base, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn external_files_required_extensions_and_broken_files_are_refused() {
        let external = TRIANGLE.replace(r#""byteLength":44}"#, r#""byteLength":44,"uri":"a.bin"}"#);
        assert_eq!(read(&glb(&external), None).unwrap_err(), Refusal::Unsupported);
        let draco = TRIANGLE.replacen('{', r#"{"extensionsRequired":["KHR_draco_mesh_compression"],"#, 1);
        assert_eq!(read(&glb(&draco), None).unwrap_err(), Refusal::Unsupported);
        let past = TRIANGLE.replace(r#""count":3,"type":"VEC3""#, r#""count":4,"type":"VEC3""#);
        assert_eq!(
            read(&glb(&past), None).unwrap_err(),
            Refusal::Malformed,
            "an accessor past its view"
        );
        assert_eq!(read(b"glTF\x01\0\0\0", None).unwrap_err(), Refusal::Malformed);
        assert_eq!(triangles(&[0, 1, 2, 3], 5), [0, 1, 2, 2, 1, 3]);
        assert_eq!(triangles(&[0, 1, 2, 3], 6), [0, 1, 2, 0, 2, 3]);
    }
}
