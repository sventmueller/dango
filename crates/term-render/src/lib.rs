//! How a terminal's screen is drawn (E5): the monospaced faces and cells drawn with Core Graphics or as Metal quads
//! over a texture of sprites, line and block characters as shapes, and the colours of both appearances. P1a draws
//! with this renderer copied from Dango; the rebuild on a render thread per display follows in P1b (R18).
//!
//! Increase Contrast gives the dark appearance a black ground:
//!
//! ```
//! use term_session::Rgb;
//! use term_render::palette::theme;
//!
//! assert_eq!(theme(true, true).palette.background, Rgb::new(0, 0, 0));
//! assert_ne!(theme(true, false).palette.background, Rgb::new(0, 0, 0));
//! ```

mod archive;
mod atlas;
mod atlases;
pub mod boxdraw;
mod encoding;
pub mod ghost;
mod glyph_art;
pub mod gpu;
mod images;
mod lines;
mod objects;
pub mod palette;
mod release;
pub mod render;
pub mod shape;
mod shape_cache;
pub mod sprites;
mod surface;
mod surface_draw;
pub mod thread;
pub mod tint;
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

/// The `NSString` with the text of `s`.
pub fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

/// The point of the terminal (points from the view's top left as it shows flat) under `at` in a view of `view` points
/// showing it through `camera`; none where the surface does not cover `at` (F224).
pub fn surface_point(camera: &term_session::ratty::Camera, view: (f64, f64), at: (f64, f64)) -> Option<(f64, f64)> {
    #[expect(clippy::cast_possible_truncation, reason = "points of a view, far within f32")]
    let (view, at) = ((view.0 as f32, view.1 as f32), [at.0 as f32, at.1 as f32]);
    surface::unproject(camera, view, view, at).map(|[x, y]| (f64::from(x), f64::from(y)))
}
