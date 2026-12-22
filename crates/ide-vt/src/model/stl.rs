//! STL, binary or ASCII: a list of triangles with a normal each, which every triangle keeps for its corners.

use super::{MOST_TRIANGLES, Mesh, Refusal};

/// The mesh of the STL file `bytes`.
pub(super) fn read(bytes: &[u8]) -> Result<Mesh, Refusal> {
    let binary_size = bytes
        .get(80..84)
        .map(|count| 84 + 50 * u64::from(u32::from_le_bytes([count[0], count[1], count[2], count[3]])));
    if binary_size == u64::try_from(bytes.len()).ok() {
        return binary(bytes);
    }
    if bytes.trim_ascii_start().starts_with(b"solid") {
        return ascii(bytes);
    }
    Err(Refusal::Malformed)
}

fn binary(bytes: &[u8]) -> Result<Mesh, Refusal> {
    let count = (bytes.len() - 84) / 50;
    if count > MOST_TRIANGLES {
        return Err(Refusal::TooLarge);
    }
    let mut mesh = Mesh {
        base: [1.0; 4],
        ..Mesh::default()
    };
    for record in bytes[84..].as_chunks::<50>().0 {
        let float = |at: usize| f32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]]);
        let vector = |at: usize| [float(at), float(at + 4), float(at + 8)];
        let corners = [vector(12), vector(24), vector(36)];
        push_triangle(&mut mesh, vector(0), corners)?;
    }
    Ok(mesh)
}

fn ascii(bytes: &[u8]) -> Result<Mesh, Refusal> {
    let text = std::str::from_utf8(bytes).map_err(|_| Refusal::Malformed)?;
    let mut mesh = Mesh {
        base: [1.0; 4],
        ..Mesh::default()
    };
    let mut normal = [0.0; 3];
    let mut corners: Vec<[f32; 3]> = Vec::with_capacity(3);
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let numbers = |from: usize| -> Result<[f32; 3], Refusal> {
            let parse = |i: usize| {
                words
                    .get(from + i)
                    .and_then(|word| word.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or(Refusal::Malformed)
            };
            Ok([parse(0)?, parse(1)?, parse(2)?])
        };
        match words.first().copied() {
            Some("facet") => {
                normal = numbers(2)?;
                corners.clear();
            }
            Some("vertex") => corners.push(numbers(1)?),
            Some("endfacet") => {
                let [a, b, c] = corners[..] else {
                    return Err(Refusal::Malformed);
                };
                push_triangle(&mut mesh, normal, [a, b, c])?;
            }
            _ => {}
        }
        if mesh.indices.len() / 3 > MOST_TRIANGLES {
            return Err(Refusal::TooLarge);
        }
    }
    Ok(mesh)
}

/// Adds a triangle with its own three corners; a missing or zero normal is taken from its winding.
fn push_triangle(mesh: &mut Mesh, normal: [f32; 3], corners: [[f32; 3]; 3]) -> Result<(), Refusal> {
    if corners.iter().flatten().chain(&normal).any(|v| !v.is_finite()) {
        return Err(Refusal::Malformed);
    }
    let face = super::cross(super::sub(corners[1], corners[0]), super::sub(corners[2], corners[0]));
    let normal = if normal == [0.0; 3] {
        super::normalized(face)
    } else {
        super::normalized(normal)
    };
    let first = u32::try_from(mesh.positions.len()).map_err(|_| Refusal::TooLarge)?;
    mesh.positions.extend(corners);
    mesh.normals.extend([normal; 3]);
    mesh.indices.extend([first, first + 1, first + 2]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_and_ascii_give_the_same_triangle() {
        let mut binary = vec![0u8; 80];
        binary.extend(1u32.to_le_bytes());
        for v in [0.0f32, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            binary.extend(v.to_le_bytes());
        }
        binary.extend([0, 0]);
        let ascii = b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n";
        let (a, b) = (read(&binary).unwrap(), read(ascii).unwrap());
        assert_eq!(a.positions, b.positions);
        assert_eq!(a.normals, [[0.0, 0.0, 1.0]; 3]);
        assert_eq!(read(b"neither").unwrap_err(), Refusal::Malformed);
    }
}
