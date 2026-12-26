//! 3D models of the Ratty Graphics Protocol (E27, F223): OBJ, STL and binary glTF read here in safe Rust with fixed
//! limits, as the owner decided for model geometry, into triangle meshes ready for the renderer. Pictures a glTF
//! file embeds are decoded by the owner, in the sandboxed decoder.

mod glb;
mod obj;
mod stl;

use std::sync::Arc;

use crate::Pixels;

/// The most bytes of a model file.
pub const MOST_BYTES: usize = 32 << 20;
/// The most vertices of a model, all meshes together.
const MOST_VERTICES: usize = 1 << 20;
/// The most triangles of a model, all meshes together.
const MOST_TRIANGLES: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Obj,
    Stl,
    Glb,
}

impl Format {
    /// The format named so in the protocol.
    pub fn named(name: &str) -> Option<Format> {
        match name {
            "obj" => Some(Format::Obj),
            "stl" => Some(Format::Stl),
            "glb" => Some(Format::Glb),
            _ => None,
        }
    }
}

/// A model: meshes in its own units, centred and scaled into the unit cube unless the program asked to keep an OBJ's.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// The terminal's number for it, for caches of its buffers.
    pub key: u64,
    /// Its meshes, one for each material.
    pub meshes: Vec<Mesh>,
}

/// A mesh of triangles with one material.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mesh {
    /// The corners of its triangles.
    pub positions: Vec<[f32; 3]>,
    /// One normal for each position.
    pub normals: Vec<[f32; 3]>,
    /// Texture coordinates, one for each position, or none.
    pub uvs: Vec<[f32; 2]>,
    /// Colours, one for each position, or none.
    pub colors: Vec<[f32; 4]>,
    /// Three indices into the positions for each triangle.
    pub indices: Vec<u32>,
    /// The material's colour, multiplied with the texture and the vertex colours.
    pub base: [f32; 4],
    /// The material's colour texture.
    pub texture: Option<Arc<Pixels>>,
}

/// Why a model was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The file breaks its format.
    Malformed,
    /// It has more than the limits allow.
    TooLarge,
    /// It needs something this reader does not do, such as an external file or a compression extension.
    Unsupported,
}

/// The owner's decoder of an image file such as a PNG; none where it does not decode.
pub type Decode<'a> = dyn Fn(&[u8]) -> Option<Pixels> + 'a;

/// The model in `bytes` of `format`; `normalize` fits an OBJ into the unit cube (the other formats always are), and
/// `decode` decodes the pictures a glTF file embeds.
pub fn read(
    format: Format,
    bytes: &[u8],
    normalize: bool,
    decode: Option<&Decode<'_>>,
    key: u64,
) -> Result<Model, Refusal> {
    if bytes.len() > MOST_BYTES {
        return Err(Refusal::TooLarge);
    }
    let (mut meshes, fit) = match format {
        Format::Obj => (obj::read(bytes)?, normalize),
        Format::Stl => (vec![stl::read(bytes)?], true),
        Format::Glb => (glb::read(bytes, decode)?, true),
    };
    meshes.retain(|mesh| !mesh.indices.is_empty());
    if meshes.is_empty() {
        return Err(Refusal::Malformed);
    }
    let vertices: usize = meshes.iter().map(|mesh| mesh.positions.len()).sum();
    let triangles: usize = meshes.iter().map(|mesh| mesh.indices.len() / 3).sum();
    if vertices > MOST_VERTICES || triangles > MOST_TRIANGLES {
        return Err(Refusal::TooLarge);
    }
    for mesh in &mut meshes {
        if mesh.normals.len() != mesh.positions.len() {
            mesh.normals = smooth_normals(&mesh.positions, &mesh.indices);
        }
    }
    if fit {
        into_unit_cube(&mut meshes);
    }
    Ok(Model { key, meshes })
}

/// Centres the meshes on their bounding box and scales them by its largest side, so they fill the unit cube.
fn into_unit_cube(meshes: &mut [Mesh]) {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for point in meshes.iter().flat_map(|mesh| &mesh.positions) {
        for axis in 0..3 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    let side = (0..3)
        .map(|axis| high[axis] - low[axis])
        .fold(0.0f32, f32::max)
        .max(1e-6);
    let centre = [0, 1, 2].map(|axis| (low[axis] + high[axis]) / 2.0);
    for point in meshes.iter_mut().flat_map(|mesh| &mut mesh.positions) {
        for axis in 0..3 {
            point[axis] = (point[axis] - centre[axis]) / side;
        }
    }
}

/// Normals for each position, the area-weighted mean of its triangles' faces.
fn smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0f32; 3]; positions.len()];
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = [0, 1, 2].map(|i| usize::try_from(triangle[i]).unwrap_or(usize::MAX));
        let (Some(pa), Some(pb), Some(pc)) = (positions.get(a), positions.get(b), positions.get(c)) else {
            continue;
        };
        let face = cross(sub(*pb, *pa), sub(*pc, *pa));
        for index in [a, b, c] {
            for axis in 0..3 {
                normals[index][axis] += face[axis];
            }
        }
    }
    normals.iter().map(|n| normalized(*n)).collect()
}

pub(crate) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn normalized(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length > 0.0 {
        [v[0] / length, v[1] / length, v[2] / length]
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TETRAHEDRON: &[u8] = b"v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";

    #[test]
    fn an_obj_is_fitted_into_the_unit_cube_unless_kept() {
        let model = read(Format::Obj, TETRAHEDRON, true, None, 1).unwrap();
        let points = &model.meshes[0].positions;
        assert_eq!(points.len(), 4);
        assert!(
            points.iter().all(|p| p.iter().all(|v| (-0.5..=0.5).contains(v))),
            "{points:?}"
        );
        assert_eq!(model.meshes[0].indices.len(), 12);
        assert_eq!(model.meshes[0].normals.len(), 4, "made where the file has none");
        let kept = read(Format::Obj, TETRAHEDRON, false, None, 1).unwrap();
        assert!(
            kept.meshes[0].positions.contains(&[2.0, 0.0, 0.0]),
            "the authored units"
        );
    }

    #[test]
    fn empty_and_oversized_models_are_refused() {
        assert_eq!(
            read(Format::Obj, b"v 0 0 0\n", true, None, 1).unwrap_err(),
            Refusal::Malformed
        );
        assert_eq!(
            read(Format::Obj, &vec![b' '; MOST_BYTES + 1], true, None, 1).unwrap_err(),
            Refusal::TooLarge
        );
    }
}
