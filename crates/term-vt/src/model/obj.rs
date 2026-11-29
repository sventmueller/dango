//! Wavefront OBJ: positions (with colours where a line has six numbers), texture coordinates, normals and faces of
//! any number of corners, made into triangles as fans; materials are not read, as Ratty reads none either.

use std::collections::HashMap;

use super::{MOST_TRIANGLES, MOST_VERTICES, Mesh, Refusal};

/// The meshes of the OBJ text `bytes`, one for all its faces.
pub(super) fn read(bytes: &[u8]) -> Result<Vec<Mesh>, Refusal> {
    let text = std::str::from_utf8(bytes).map_err(|_| Refusal::Malformed)?;
    let (mut positions, mut colors, mut uvs, mut normals) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut mesh = Mesh {
        base: [1.0; 4],
        ..Mesh::default()
    };
    let mut corners: HashMap<(usize, Option<usize>, Option<usize>), u32> = HashMap::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(kind) = words.next() else { continue };
        match kind {
            "v" => {
                let numbers = numbers(words)?;
                let [x, y, z, ref rest @ ..] = numbers[..] else {
                    return Err(Refusal::Malformed);
                };
                positions.push([x, y, z]);
                if let [r, g, b, ..] = *rest {
                    colors.push([r, g, b, 1.0]);
                }
                if positions.len() > MOST_VERTICES {
                    return Err(Refusal::TooLarge);
                }
            }
            "vt" => {
                let numbers = numbers(words)?;
                let [u, v, ..] = numbers[..] else {
                    return Err(Refusal::Malformed);
                };
                uvs.push([u, 1.0 - v]);
            }
            "vn" => {
                let numbers = numbers(words)?;
                let [x, y, z, ..] = numbers[..] else {
                    return Err(Refusal::Malformed);
                };
                normals.push(super::normalized([x, y, z]));
            }
            "f" => {
                let face: Vec<u32> = words
                    .map(|corner| {
                        let key = corner_of(corner, (positions.len(), uvs.len(), normals.len()))?;
                        let next = u32::try_from(corners.len()).map_err(|_| Refusal::TooLarge)?;
                        let index = *corners.entry(key).or_insert(next);
                        if index == next {
                            mesh.positions.push(positions[key.0]);
                            if colors.len() == positions.len() {
                                mesh.colors.push(colors[key.0]);
                            }
                            mesh.uvs.push(key.1.map_or([0.0, 0.0], |i| uvs[i]));
                            mesh.normals.push(key.2.map_or([0.0, 0.0, 0.0], |i| normals[i]));
                        }
                        Ok(index)
                    })
                    .collect::<Result<_, Refusal>>()?;
                if face.len() < 3 {
                    return Err(Refusal::Malformed);
                }
                for i in 1..face.len() - 1 {
                    mesh.indices.extend([face[0], face[i], face[i + 1]]);
                }
                if mesh.indices.len() / 3 > MOST_TRIANGLES || mesh.positions.len() > MOST_VERTICES {
                    return Err(Refusal::TooLarge);
                }
            }
            _ => {}
        }
    }
    if mesh.normals.contains(&[0.0, 0.0, 0.0]) {
        mesh.normals.clear();
    }
    if uvs.is_empty() {
        mesh.uvs.clear();
    }
    Ok(vec![mesh])
}

fn numbers<'a>(words: impl Iterator<Item = &'a str>) -> Result<Vec<f32>, Refusal> {
    words
        .map(|word| {
            word.parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or(Refusal::Malformed)
        })
        .collect()
}

/// A face corner `v`, `v/t`, `v//n` or `v/t/n` as indices from 0, negative ones counting back from the end of
/// `counts` (positions, texture coordinates, normals so far).
fn corner_of(corner: &str, counts: (usize, usize, usize)) -> Result<(usize, Option<usize>, Option<usize>), Refusal> {
    let mut parts = corner.split('/');
    let resolve = |part: Option<&str>, count: usize| -> Result<Option<usize>, Refusal> {
        let Some(text) = part.filter(|text| !text.is_empty()) else {
            return Ok(None);
        };
        let value: i64 = text.parse().map_err(|_| Refusal::Malformed)?;
        let count = i64::try_from(count).map_err(|_| Refusal::TooLarge)?;
        let index = if value < 0 { count + value } else { value - 1 };
        if !(0..count).contains(&index) {
            return Err(Refusal::Malformed);
        }
        Ok(usize::try_from(index).ok())
    };
    let position = resolve(parts.next(), counts.0)?.ok_or(Refusal::Malformed)?;
    let uv = resolve(parts.next(), counts.1)?;
    let normal = resolve(parts.next(), counts.2)?;
    Ok((position, uv, normal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_in_every_form_and_quads_become_triangles() {
        let text = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0 1 0 0\nvt 0 0\nvn 0 0 1\nf 1/1/1 2/1/1 3//1 -1/1\n";
        let meshes = read(text).unwrap();
        assert_eq!(meshes[0].indices, [0, 1, 2, 0, 2, 3]);
        assert_eq!(meshes[0].positions.len(), 4);
        assert!(
            meshes[0].normals.is_empty(),
            "a corner without a normal leaves them to be made"
        );
        assert!(meshes[0].colors.is_empty(), "only one line has a colour");
        assert_eq!(read(b"v 0 0 0\nf 1 2 3\n").unwrap_err(), Refusal::Malformed);
        assert_eq!(read(b"v 0 0 nan\n").unwrap_err(), Refusal::Malformed);
    }
}
