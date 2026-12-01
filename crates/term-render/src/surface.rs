//! The terminal seen in 3D (F224): its picture laid on a plane or a Möbius band and looked at through a camera as the
//! Ratty Graphics Protocol's `c` verb or the window's toggle sets it, orthographic or in perspective. The same
//! geometry serves the GPU, Core Graphics and the mouse, which finds the cell under it through the projection.

use term_session::ratty::{Camera, CameraKind};

/// A vertex of the surface: where it is (terminal pixels, y up, centred, z towards the viewer) and which point of
/// the picture it shows (0 to 1 from the top left).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SurfacePoint {
    pub(crate) position: [f32; 3],
    pub(crate) uv: [f32; 2],
}

/// How much room the surface leaves around it in the view.
const MARGIN: f32 = 1.15;

/// The surface's vertices and triangles for a terminal of `width` × `height` pixels.
pub(crate) fn mesh(kind: CameraKind, width: f32, height: f32) -> (Vec<SurfacePoint>, Vec<u32>) {
    mesh_of(
        kind,
        width,
        height,
        if kind == CameraKind::Mobius { (96, 6) } else { (16, 16) },
    )
}

/// The surface in `steps` columns and rows of quads, two triangles each.
pub(crate) fn mesh_of(
    kind: CameraKind,
    width: f32,
    height: f32,
    (columns, rows): (usize, usize),
) -> (Vec<SurfacePoint>, Vec<u32>) {
    let mut points = Vec::with_capacity((columns + 1) * (rows + 1));
    for row in 0..=rows {
        for column in 0..=columns {
            #[expect(clippy::cast_precision_loss, reason = "a few dozen steps")]
            let (u, v) = (column as f32 / columns as f32, row as f32 / rows as f32);
            points.push(SurfacePoint {
                position: at(kind, u, v, width, height),
                uv: [u, v],
            });
        }
    }
    let mut indices = Vec::with_capacity(columns * rows * 6);
    let stride = u32::try_from(columns + 1).unwrap_or(0);
    for row in 0..u32::try_from(rows).unwrap_or(0) {
        for column in 0..u32::try_from(columns).unwrap_or(0) {
            let a = row * stride + column;
            indices.extend([a, a + 1, a + stride, a + 1, a + stride + 1, a + stride]);
        }
    }
    (points, indices)
}

/// The point of the surface at `u` along and `v` down the picture.
fn at(kind: CameraKind, u: f32, v: f32, width: f32, height: f32) -> [f32; 3] {
    if kind != CameraKind::Mobius {
        return [(u - 0.5) * width, (0.5 - v) * height, 0.0];
    }
    // A ring as long as the terminal is wide, its width turning half round once on the way, the middle in front.
    let radius = width / std::f32::consts::TAU;
    let theta = std::f32::consts::TAU * (u - 0.5);
    let across = (0.5 - v) * height;
    let (sin, cos) = theta.sin_cos();
    let (half_sin, half_cos) = (theta / 2.0).sin_cos();
    [
        radius * sin + across * half_sin * sin,
        across * half_cos,
        radius * cos + across * half_sin * cos,
    ]
}

/// The matrix from surface space to clip space for a view of `view` pixels showing a terminal of `width` ×
/// `height` pixels, column-major.
pub(crate) fn camera_matrix(camera: &Camera, (width, height): (f32, f32), view: (f32, f32)) -> [f32; 16] {
    let [pitch, yaw, roll] = camera.rotation.map(f32::to_radians);
    let extent = if camera.kind == CameraKind::Mobius {
        let radius = width / std::f32::consts::TAU;
        (radius + height / 2.0).max(height / 2.0)
    } else {
        (width / 2.0).max(height / 2.0)
    };
    // Pan and dolly are in the surface's pixels, as Ratty's world units are; a larger scale shows more, as Bevy's.
    let pan = translate([-camera.pan[0], -camera.pan[1], 0.0]);
    let turn = multiply(multiply(rotate_z(roll), rotate_x(pitch)), rotate_y(-yaw));
    let scene = multiply(pan, turn);
    let aspect = view.0 / view.1.max(1.0);
    let projection = if camera.kind == CameraKind::Persp {
        let fov = camera.fov.to_radians().clamp(0.05, std::f32::consts::PI - 0.05);
        let fit = (height / 2.0).max(width / 2.0 / aspect) * MARGIN;
        let distance = (fit / (fov / 2.0).tan() + camera.pan[2]).max(fit * 0.05);
        let (near, far) = (distance * 0.05, distance + extent * 4.0);
        multiply(perspective(fov, aspect, near, far), translate([0.0, 0.0, -distance]))
    } else {
        let scale = camera.scale.max(0.01);
        let half_height = (height / 2.0).max(width / 2.0 / aspect).max(extent / aspect.max(1.0)) * MARGIN * scale;
        orthographic(half_height * aspect, half_height, extent * 4.0)
    };
    multiply(projection, scene)
}

/// Where `point` of the surface lands in the view: pixels from its top left, and depth (0 near, 1 far).
pub(crate) fn project(matrix: &[f32; 16], point: [f32; 3], view: (f32, f32)) -> Option<([f32; 2], f32)> {
    let clip = transform(matrix, point);
    if clip[3] <= 1e-6 {
        return None;
    }
    let (x, y, z) = (clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3]);
    Some(([(x + 1.0) / 2.0 * view.0, (1.0 - y) / 2.0 * view.1], z))
}

/// The point of the terminal picture (pixels from its top left) that shows at `at` in the view, the nearest where
/// the surface covers it more than once; none where it shows the background.
pub(crate) fn unproject(camera: &Camera, terminal: (f32, f32), view: (f32, f32), at: [f32; 2]) -> Option<[f32; 2]> {
    let (points, indices) = mesh(camera.kind, terminal.0, terminal.1);
    let matrix = camera_matrix(camera, terminal, view);
    let projected: Vec<Option<([f32; 2], f32)>> = points.iter().map(|p| project(&matrix, p.position, view)).collect();
    let mut best: Option<(f32, [f32; 2])> = None;
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|i| usize::try_from(i).unwrap_or(0));
        let (Some((pa, da)), Some((pb, db)), Some((pc, dc))) = (projected[a], projected[b], projected[c]) else {
            continue;
        };
        let Some([wa, wb, wc]) = barycentric(at, pa, pb, pc) else {
            continue;
        };
        let depth = wa * da + wb * db + wc * dc;
        if best.is_some_and(|(nearest, _)| nearest <= depth) {
            continue;
        }
        let uv = [0, 1].map(|i| wa * points[a].uv[i] + wb * points[b].uv[i] + wc * points[c].uv[i]);
        best = Some((depth, [uv[0] * terminal.0, uv[1] * terminal.1]));
    }
    best.map(|(_, point)| point)
}

/// The weights of `p` in the triangle `a`, `b`, `c`; none outside it.
fn barycentric(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Option<[f32; 3]> {
    let det = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
    if det.abs() < 1e-9 {
        return None;
    }
    let wa = ((b[1] - c[1]) * (p[0] - c[0]) + (c[0] - b[0]) * (p[1] - c[1])) / det;
    let wb = ((c[1] - a[1]) * (p[0] - c[0]) + (a[0] - c[0]) * (p[1] - c[1])) / det;
    let wc = 1.0 - wa - wb;
    let inside = |w: f32| (-1e-4..=1.0 + 1e-4).contains(&w);
    (inside(wa) && inside(wb) && inside(wc)).then_some([wa, wb, wc])
}

fn transform(m: &[f32; 16], [x, y, z]: [f32; 3]) -> [f32; 4] {
    [0, 1, 2, 3].map(|r| m[r] * x + m[4 + r] * y + m[8 + r] * z + m[12 + r])
}

/// `a` after `b`, column-major.
pub(crate) fn multiply(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for column in 0..4 {
        for row in 0..4 {
            out[column * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum();
        }
    }
    out
}

fn translate([x, y, z]: [f32; 3]) -> [f32; 16] {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0]
}

fn rotate_x(a: f32) -> [f32; 16] {
    let (s, c) = a.sin_cos();
    [1.0, 0.0, 0.0, 0.0, 0.0, c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn rotate_y(a: f32) -> [f32; 16] {
    let (s, c) = a.sin_cos();
    [c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn rotate_z(a: f32) -> [f32; 16] {
    let (s, c) = a.sin_cos();
    [c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
}

/// Metal's clip space for a box of half width and height `x` and `y`, depth from `depth` in front to behind.
fn orthographic(x: f32, y: f32, depth: f32) -> [f32; 16] {
    [
        1.0 / x,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0 / y,
        0.0,
        0.0,
        0.0,
        0.0,
        -0.5 / depth,
        0.0,
        0.0,
        0.0,
        0.5,
        1.0,
    ]
}

/// Metal's clip space for a perspective of vertical field `fov`, depth 0 at `near` and 1 at `far`.
fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let y = 1.0 / (fov / 2.0).tan();
    let z = far / (near - far);
    [
        y / aspect,
        0.0,
        0.0,
        0.0,
        0.0,
        y,
        0.0,
        0.0,
        0.0,
        0.0,
        z,
        -1.0,
        0.0,
        0.0,
        z * near,
        0.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(kind: CameraKind, rotation: [f32; 3]) -> Camera {
        Camera {
            kind,
            rotation,
            ..Camera::default()
        }
    }

    #[test]
    fn straight_on_the_middle_of_the_view_is_the_middle_of_the_terminal_in_every_kind() {
        let terminal = (800.0, 400.0);
        for kind in [CameraKind::Ortho, CameraKind::Persp, CameraKind::Mobius] {
            let found = unproject(&camera(kind, [0.0; 3]), terminal, terminal, [400.0, 200.0]).unwrap();
            assert!(
                (found[0] - 400.0).abs() < 2.0 && (found[1] - 200.0).abs() < 2.0,
                "{kind:?}: {found:?}"
            );
        }
    }

    #[test]
    fn a_corner_maps_back_to_its_corner_and_the_background_to_nothing() {
        let terminal = (800.0, 400.0);
        let tilted = camera(CameraKind::Persp, [10.0, 20.0, 0.0]);
        let matrix = camera_matrix(&tilted, terminal, terminal);
        let corner = mesh(CameraKind::Persp, terminal.0, terminal.1).0[0];
        let (on_screen, _) = project(&matrix, corner.position, terminal).unwrap();
        let inside = [on_screen[0] + 3.0, on_screen[1] + 3.0];
        let found = unproject(&tilted, terminal, terminal, inside).unwrap();
        assert!(found[0] < 20.0 && found[1] < 20.0, "{found:?}");
        assert!(unproject(&camera(CameraKind::Ortho, [0.0; 3]), terminal, terminal, [2.0, 2.0]).is_none());
    }

    #[test]
    fn the_mobius_band_turns_half_round_and_closes() {
        let (w, h) = (628.3185, 100.0);
        let start = at(CameraKind::Mobius, 0.0, 0.0, w, h);
        let end = at(CameraKind::Mobius, 1.0, 1.0, w, h);
        assert!(
            (0..3).all(|i| (start[i] - end[i]).abs() < 1e-2),
            "the top edge meets the bottom: {start:?} {end:?}"
        );
        let front = at(CameraKind::Mobius, 0.5, 0.0, w, h);
        assert!(
            front[0].abs() < 1e-3 && (front[1] - 50.0).abs() < 1e-3 && (front[2] - 100.0).abs() < 1e-3,
            "the middle in front, upright: {front:?}"
        );
    }
}
