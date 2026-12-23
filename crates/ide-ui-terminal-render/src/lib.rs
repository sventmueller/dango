//! How a terminal's screen is drawn (E5): the monospaced faces and cells drawn with Core Graphics or as Metal quads
//! over a texture of sprites, line and block characters as shapes, and the colours of both appearances; the Metal path
//! draws on a render thread per display (`thread.rs`, R18).
//!
//! The modules lie in layers, each naming only those before it: the cell and the faces (`metrics`, `face`, `shape`,
//! `fonts`); what is painted onto and with (`boxdraw`, `bitmap`, `drawing`, `glyph_art`, `underline`, `tint`,
//! `canvas`); what is painted (`cells`, `tinted`, `ghost`); the GPU (`atlas`, `sprites`, `images`, `pipelines`, `gpu`,
//! `objects`, `surface_draw`); whole frames (`render`, `lines`, `atlases`); and the render thread (`thread`).
//!
//! Increase Contrast gives the dark appearance a black ground:
//!
//! ```
//! use ide_terminal::Rgb;
//! use ide_ui_terminal_render::palette::theme;
//!
//! assert_eq!(theme(true, true).palette.background, Rgb::new(0, 0, 0));
//! assert_ne!(theme(true, false).palette.background, Rgb::new(0, 0, 0));
//! ```

mod archive;
mod atlas;
mod atlases;
mod bitmap;
pub mod boxdraw;
mod canvas;
mod cells;
mod drawables;
mod drawing;
mod encoding;
mod face;
mod fonts;
pub mod ghost;
mod glyph_art;
pub mod gpu;
mod images;
mod lines;
mod metrics;
mod objects;
pub mod palette;
mod pipelines;
mod release;
pub mod render;
pub mod shape;
mod shape_cache;
mod shaped_text;
pub mod sprites;
mod surface;
mod surface_draw;
pub mod thread;
pub mod tint;
mod tinted;
mod underline;

use objc2::rc::Retained;
use objc2_foundation::NSString;

/// Reads a constant that AppKit or Foundation exports.
#[macro_export]
macro_rules! constant {
    ($name:path) => {
        // SAFETY: the frameworks set their exported constants when they load, before any Rust code runs, and never
        // change them.
        unsafe { $name }
    };
}

pub fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

/// The point of the terminal (points from the view's top left as it shows flat) under `at` in a view of `view` points
/// showing it through `camera`; none where the surface does not cover `at` (F224).
pub fn surface_point(camera: &ide_terminal::ratty::Camera, view: (f64, f64), at: (f64, f64)) -> Option<(f64, f64)> {
    #[expect(clippy::cast_possible_truncation, reason = "points of a view, far within f32")]
    let (view, at) = ((view.0 as f32, view.1 as f32), [at.0 as f32, at.1 as f32]);
    surface::unproject(camera, view, view, at).map(|[x, y]| (f64::from(x), f64::from(y)))
}

#[cfg(test)]
mod tests {
    use ide_terminal::ratty::{Camera, CameraKind};

    use super::*;

    fn camera(kind: CameraKind) -> Camera {
        Camera {
            kind,
            ..Camera::default()
        }
    }

    #[test]
    fn a_point_of_the_view_finds_the_terminal_under_it_through_each_camera_and_the_band_twists_it() {
        let view = (800.0, 400.0);
        for kind in [CameraKind::Ortho, CameraKind::Persp] {
            let (x, y) = surface_point(&camera(kind), view, (400.0, 200.0)).expect("the middle shows the terminal");
            assert!((x - 400.0).abs() < 2.0 && (y - 200.0).abs() < 2.0, "{kind:?}: {x}, {y}");
        }
        let (x, y) =
            surface_point(&camera(CameraKind::Mobius), view, (400.0, 200.0)).expect("the band is in the middle");
        assert!(
            (0.0..=800.0).contains(&x) && (0.0..=400.0).contains(&y),
            "Mobius: {x}, {y}"
        );
        assert_eq!(surface_point(&camera(CameraKind::Ortho), view, (2.0, 2.0)), None);
    }

    #[test]
    fn a_string_becomes_the_same_ns_string() {
        assert_eq!(ns("Möbius ∞").to_string(), "Möbius ∞");
    }
}
