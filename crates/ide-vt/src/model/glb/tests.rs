use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use super::*;

const TRIANGLE: &str = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"translation":[2,0,0]}],
"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":0}]}],
"materials":[{"pbrMetallicRoughness":{"baseColorFactor":[1,0,0,1]}}],
"buffers":[{"byteLength":44}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":6}],
"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}]}"#;

/// One triangle's positions and indices.
fn triangle_bin() -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin.extend(v.to_le_bytes());
    }
    bin.extend([0u16, 1, 2].iter().flat_map(|i| i.to_le_bytes()));
    bin.extend([0, 0]);
    bin
}

/// A GLB of `json` and one triangle's positions and indices.
fn glb(json: &str) -> Vec<u8> {
    glb_of(json, &triangle_bin())
}

/// A GLB of `json` and the binary chunk `bin`.
fn glb_of(json: &str, bin: &[u8]) -> Vec<u8> {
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
    glb.extend(bin);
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

/// A triangle's nodes, meshes and accessors 0 (positions) and 1 (indices) as in `TRIANGLE`, with `change` applied.
fn triangle(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut json: Value = serde_json::from_str(TRIANGLE).unwrap();
    change(&mut json);
    glb(&json.to_string())
}

#[test]
fn normals_texture_coordinates_and_colours_are_read_from_normalized_integers() {
    let mut bin = triangle_bin();
    bin.extend([0, 0, 127, 0].repeat(3));
    for uv in [[0u16, 0], [65535, 0], [0, 65535]] {
        bin.extend(uv.iter().flat_map(|v| v.to_le_bytes()));
    }
    bin.extend([255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]);
    let json = json!({
        "nodes": [{"mesh": 0, "scale": [2, 2, 2]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 2, "TEXCOORD_0": 3, "COLOR_0": 4}}]}],
        "buffers": [{"byteLength": 80}],
        "bufferViews": [
            {"byteLength": 36},
            {"byteOffset": 36, "byteLength": 6},
            {"byteOffset": 44, "byteLength": 12, "byteStride": 4},
            {"byteOffset": 56, "byteLength": 12},
            {"byteOffset": 68, "byteLength": 9},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"},
            {"bufferView": 2, "componentType": 5120, "normalized": true, "count": 3, "type": "VEC3"},
            {"bufferView": 3, "componentType": 5123, "normalized": true, "count": 3, "type": "VEC2"},
            {"bufferView": 4, "componentType": 5121, "normalized": true, "count": 3, "type": "VEC3"},
        ],
    });
    let meshes = read(&glb_of(&json.to_string(), &bin), None).unwrap();
    assert_eq!(meshes.len(), 1, "a file without scenes shows its nodes");
    let mesh = &meshes[0];
    assert_eq!(mesh.positions, [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]]);
    assert_eq!(mesh.indices, [0, 1, 2], "without indices the positions in order");
    assert_eq!(mesh.normals, [[0.0, 0.0, 1.0]; 3], "scaled, then normalized again");
    assert_eq!(mesh.uvs, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
    assert_eq!(
        mesh.colors,
        [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]]
    );
    assert_eq!(mesh.base, [1.0; 4]);
    assert!(mesh.texture.is_none());
}

#[test]
fn attributes_of_another_length_than_the_positions_are_dropped() {
    let bytes = triangle(|json| {
        json["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"] = json!(2);
        json["accessors"]
            .as_array_mut()
            .unwrap()
            .push(json!({"componentType": 5126, "count": 2, "type": "VEC2"}));
    });
    let meshes = read(&bytes, None).unwrap();
    assert!(meshes[0].uvs.is_empty());
}

#[test]
fn nodes_carry_their_transforms_down_to_their_children() {
    let bytes = triangle(|json| {
        json["nodes"] = json!([
            {"children": [1], "translation": [0, 0, 5]},
            {"mesh": 0, "scale": [2, 2, 2]},
        ]);
    });
    let meshes = read(&bytes, None).unwrap();
    assert_eq!(meshes[0].positions, [[0.0, 0.0, 5.0], [2.0, 0.0, 5.0], [0.0, 2.0, 5.0]]);
    let matrix = triangle(|json| {
        json["nodes"][0] = json!({"mesh": 0, "matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 7, 8, 9, 1]});
    });
    let meshes = read(&matrix, None).unwrap();
    assert_eq!(meshes[0].positions[0], [7.0, 8.0, 9.0]);
}

#[test]
fn a_rotation_turns_and_a_scale_stretches_each_axis() {
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let turned = local(&json!({"rotation": [0, 0, half, half]})).unwrap();
    let p = point(&turned, [1.0, 0.0, 0.0]);
    assert!(
        (p[0]).abs() < 1e-6 && (p[1] - 1.0).abs() < 1e-6 && p[2].abs() < 1e-6,
        "{p:?}"
    );
    let scaled = local(&json!({"scale": [2, 3, 4], "translation": [1, 1, 1]})).unwrap();
    assert_eq!(point(&scaled, [1.0, 1.0, 1.0]), [3.0, 4.0, 5.0]);
    assert_eq!(direction(&scaled, [1.0, 1.0, 1.0]), [2.0, 3.0, 4.0]);
    assert_eq!(local(&json!({"matrix": [1, 0, 0]})).unwrap_err(), Refusal::Malformed);
    assert_eq!(local(&json!({"translation": [1, 2]})).unwrap_err(), Refusal::Malformed);
    assert_eq!(local(&json!({"rotation": [0, 0, 1]})).unwrap_err(), Refusal::Malformed);
    assert_eq!(local(&json!({"scale": [1]})).unwrap_err(), Refusal::Malformed);
    assert_eq!(multiply(IDENTITY, scaled), scaled);
}

#[test]
fn lines_and_points_are_skipped_and_strips_and_fans_become_triangles() {
    let lines = triangle(|json| json["meshes"][0]["primitives"][0]["mode"] = json!(1));
    assert!(read(&lines, None).unwrap().is_empty());
    let fan = triangle(|json| json["meshes"][0]["primitives"][0]["mode"] = json!(6));
    assert_eq!(read(&fan, None).unwrap()[0].indices, [0, 1, 2]);
    assert_eq!(
        triangles(&[0, 1, 2, 3, 4], 4),
        [0, 1, 2],
        "a list's last incomplete triangle goes"
    );
    let unlit = triangle(|json| json["extensionsRequired"] = json!(["KHR_materials_unlit"]));
    assert_eq!(read(&unlit, None).unwrap().len(), 1);
}

/// A change to a file's JSON.
type Change = fn(&mut Value);

#[test]
fn broken_scenes_nodes_meshes_and_primitives_are_malformed() {
    let cases: [(&str, Change); 6] = [
        ("a missing root", |json| json["scenes"][0]["nodes"] = json!([5])),
        ("a missing mesh", |json| json["nodes"][0]["mesh"] = json!(3)),
        ("no attributes", |json| {
            json["meshes"][0]["primitives"][0] = json!({});
        }),
        ("no positions", |json| {
            json["meshes"][0]["primitives"][0]["attributes"] = json!({});
        }),
        ("an index past the positions", |json| {
            json["accessors"][0]["count"] = json!(2)
        }),
        ("a node matrix of three numbers", |json| {
            json["nodes"][0]["matrix"] = json!([1, 2, 3])
        }),
    ];
    for (name, change) in cases {
        assert_eq!(read(&triangle(change), None).unwrap_err(), Refusal::Malformed, "{name}");
    }
    let cycle = triangle(|json| json["nodes"][0]["children"] = json!([0]));
    assert_eq!(read(&cycle, None).unwrap_err(), Refusal::TooLarge);
    let image = triangle(|json| json["images"] = json!([{"uri": "a.png"}]));
    assert_eq!(read(&image, None).unwrap_err(), Refusal::Unsupported);
}

#[test]
fn files_whose_chunks_are_broken_are_malformed() {
    let good = glb(TRIANGLE);
    assert_eq!(read(&good[..good.len() - 4], None).unwrap_err(), Refusal::Malformed);
    assert_eq!(read(b"nope\x02\0\0\0\0\0\0\0", None).unwrap_err(), Refusal::Malformed);
    let mut no_json = b"glTF".to_vec();
    no_json.extend(2u32.to_le_bytes());
    no_json.extend(20u32.to_le_bytes());
    no_json.extend(0u32.to_le_bytes());
    no_json.extend(0x1234u32.to_le_bytes());
    assert_eq!(
        read(&no_json, None).unwrap_err(),
        Refusal::Malformed,
        "an unknown chunk, and no JSON"
    );
    assert_eq!(read(&glb_of("{nope", &[]), None).unwrap_err(), Refusal::Malformed);
}

/// The views and accessors of `elements_reads_every_component_type_and_refuses_what_it_cannot`.
fn accessors() -> (Value, Vec<u8>) {
    let mut bin = vec![0x80, 0x7f];
    bin.extend((-32768i16).to_le_bytes());
    bin.extend(32767i16.to_le_bytes());
    bin.extend(7u32.to_le_bytes());
    bin.extend(9u32.to_le_bytes());
    bin.extend(f32::NAN.to_le_bytes());
    bin.push(200);
    bin.extend(1.5f32.to_le_bytes());
    bin.extend((-1.0f32).to_le_bytes());
    let scalar =
        |view: usize, kind: u32| json!({"bufferView": view, "componentType": kind, "count": 1, "type": "SCALAR"});
    let json = json!({
        "bufferViews": [
            {"byteOffset": 0, "byteLength": 2},
            {"byteOffset": 2, "byteLength": 4},
            {"byteOffset": 6, "byteLength": 8},
            {"byteOffset": 14, "byteLength": 4},
            {"buffer": 1, "byteLength": 1},
            {"byteOffset": 0},
            {"byteOffset": 10, "byteLength": 100},
            {"byteOffset": 18, "byteLength": 1},
            {"byteOffset": 19, "byteLength": 8},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5120, "normalized": true, "count": 2, "type": "SCALAR"},
            {"bufferView": 1, "componentType": 5122, "normalized": true, "count": 2, "type": "SCALAR"},
            {"bufferView": 2, "componentType": 5125, "count": 2, "type": "SCALAR"},
            {"componentType": 5126, "count": 2, "type": "VEC2"},
            {"bufferView": 0, "componentType": 5121, "count": 1, "type": "SCALAR", "sparse": {}},
            {"bufferView": 0, "componentType": 5121, "count": 1, "type": "MAT4"},
            {"bufferView": 0, "componentType": 5124, "count": 1, "type": "SCALAR"},
            {"bufferView": 0, "componentType": 5121, "type": "SCALAR"},
            {"componentType": 5121, "count": MOST_VERTICES * 3 + 1, "type": "SCALAR"},
            scalar(3, 5126),
            scalar(7, 5121),
            scalar(4, 5121),
            scalar(5, 5121),
            scalar(6, 5121),
            {"bufferView": 0, "componentType": 5121, "count": 0, "type": "SCALAR", "byteOffset": 1},
            scalar(8, 5126),
            {"bufferView": 8, "componentType": 5126, "count": 1, "type": "SCALAR", "byteOffset": 4},
        ],
    });
    (json, bin)
}

fn reader<'a>(json: &'a Value, bin: &'a [u8], loader: Option<&'a dyn Loader>) -> Reader<'a> {
    Reader {
        json,
        bin,
        loader,
        textures: HashMap::new(),
        meshes: Vec::new(),
        visited: 0,
    }
}

#[test]
fn elements_reads_every_component_type_and_refuses_what_it_cannot() {
    let (json, bin) = accessors();
    let reader = reader(&json, &bin, None);
    assert_eq!(reader.elements(0), Ok(vec![vec![-1.0], vec![1.0]]));
    assert_eq!(reader.elements(1), Ok(vec![vec![-1.0], vec![1.0]]));
    assert_eq!(reader.elements(2), Ok(vec![vec![7.0], vec![9.0]]));
    assert_eq!(reader.indices(2), Ok(vec![7, 9]));
    assert_eq!(
        reader.elements(3),
        Ok(vec![vec![0.0, 0.0]; 2]),
        "an accessor without a view holds zeros"
    );
    assert_eq!(reader.elements(4), Err(Refusal::Unsupported), "sparse");
    assert_eq!(reader.elements(5), Err(Refusal::Unsupported), "a matrix");
    assert_eq!(reader.elements(6), Err(Refusal::Malformed), "a 32-bit signed component");
    assert_eq!(reader.elements(7), Err(Refusal::Malformed), "no count");
    assert_eq!(reader.elements(8), Err(Refusal::TooLarge));
    assert_eq!(reader.elements(9), Err(Refusal::Malformed), "not a number");
    assert_eq!(reader.elements(10), Ok(vec![vec![200.0]]));
    assert_eq!(reader.colors(10), Ok(vec![[200.0, 1.0, 1.0, 1.0]]));
    assert_eq!(reader.floats::<3>(10), Err(Refusal::Malformed));
    assert_eq!(reader.elements(11), Err(Refusal::Unsupported), "another buffer");
    assert_eq!(reader.elements(12), Err(Refusal::Malformed), "a view without a length");
    assert_eq!(
        reader.elements(13),
        Err(Refusal::Malformed),
        "a view past the binary chunk"
    );
    assert_eq!(reader.elements(14), Ok(Vec::new()));
    assert_eq!(reader.indices(15), Err(Refusal::Malformed), "a fraction");
    assert_eq!(reader.indices(16), Err(Refusal::Malformed), "a negative index");
    assert_eq!(reader.elements(99), Err(Refusal::Malformed));
}

/// A loader that decodes any picture as 3 × 1 pixels and counts its decodes.
#[derive(Default)]
struct Counting(AtomicUsize);

impl Loader for Counting {
    fn read(&self, _medium: crate::graphics::Medium, _name: &str, _offset: u64, _size: u64) -> Option<Vec<u8>> {
        None
    }

    fn decode(&self, _bytes: &[u8]) -> Option<Pixels> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Pixels::new(3, 1, vec![1; 12])
    }
}

#[test]
fn a_materials_colour_texture_is_decoded_once_and_its_factor_taken() {
    let json = json!({
        "bufferViews": [{"byteLength": 4}],
        "images": [{"bufferView": 0}, {}],
        "textures": [{"source": 0}, {"source": 1}],
        "materials": [
            {"pbrMetallicRoughness": {"baseColorFactor": [0.5, 0.25, 1, 1], "baseColorTexture": {"index": 0}}},
            {"pbrMetallicRoughness": {"baseColorFactor": [0.5], "baseColorTexture": {"index": 1}}},
        ],
    });
    let bin = [0u8; 4];
    let loader = Counting::default();
    let mut decoding = reader(&json, &bin, Some(&loader));
    let (base, texture) = decoding.material(&json!({"material": 0})).unwrap();
    assert_eq!(base, [0.5, 0.25, 1.0, 1.0]);
    assert_eq!(texture.map(|t| (t.width, t.height)), Some((3, 1)));
    let (_, again) = decoding.material(&json!({"material": 0})).unwrap();
    assert!(again.is_some());
    assert_eq!(loader.0.load(Ordering::Relaxed), 1);
    let (base, texture) = decoding.material(&json!({"material": 1})).unwrap();
    assert_eq!(base, [1.0; 4], "a factor of the wrong length");
    assert!(texture.is_none(), "an image without a view");
    assert_eq!(decoding.material(&json!({})).unwrap(), ([1.0; 4], None));
    let mut without = reader(&json, &bin, None);
    assert!(
        without.texture(0).unwrap().is_none(),
        "nothing decodes without a loader"
    );
}

#[test]
fn a_texture_too_large_drops_every_other_pixel_until_it_fits() {
    let rgba: Vec<u8> = (0..9u8).flat_map(|i| [i; 4]).collect();
    let pixels = Pixels::new(3, 3, rgba).unwrap();
    let shrunk = shrink(pixels.clone(), 2);
    assert_eq!((shrunk.width, shrunk.height), (2, 2));
    let picked: Vec<u8> = shrunk.rgba.chunks(4).map(|p| p[0]).collect();
    assert_eq!(picked, [0, 2, 6, 8]);
    assert_eq!(shrink(pixels.clone(), 3), pixels);
    assert_eq!(narrow(0.5), 0.5);
}
