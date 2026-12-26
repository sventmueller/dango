//! The shapes a program sends a terminal to draw, read from untrusted bytes with fixed limits: 3D models and the fields
//! of the Ratty Graphics Protocol that place them, and the vector glyphs of the Glyph Protocol. Nothing here knows the
//! terminal's screen.

mod base64;
pub mod glyph;
pub mod model;
mod pixels;
pub mod ratty;

pub use base64::base64;
pub use pixels::Pixels;
