//! What a frame is painted onto, and what it shows besides the screen.

use ide_terminal::{Point, Rgb};
use objc2_core_foundation::CGRect;

use crate::boxdraw::Pen;
use crate::face::Face;
use crate::fonts::Glyph;
use crate::tint::Tint;
use crate::underline::Stroke;

/// What a frame shows besides the screen itself.
pub struct Overlay<'a> {
    /// The view has the keyboard focus and its window is the key window.
    pub focused: bool,
    /// The cursor is in the visible phase of its blinking.
    pub cursor_on: bool,
    /// Something of the view stands in for the cursor, such as copy mode's, so the program's is not drawn.
    pub hide_cursor: bool,
    /// Text an input method is composing, shown at the cursor.
    pub marked: &'a str,
    /// A suggestion for the rest of the line being typed and the cursor position it was made for; it shows faint
    /// from the cursor on, and only while the cursor is still there.
    pub ghost: Option<(Point, &'a str)>,
    /// The colours of the command typed at the prompt, over the shell's own text, while the cursor is where they were
    /// found for.
    pub tint: Option<&'a Tint>,
    /// A line drawn after the program ended, and where.
    pub final_line: Option<(usize, &'a str)>,
    /// The bell's flash.
    pub flash: bool,
}

/// What a frame is drawn onto, in points from the view's top left: a Core Graphics context, or the GPU's quads.
pub trait Canvas {
    fn fill(&mut self, color: Rgb, alpha: f64, area: CGRect);
    /// `glyph` with its origin at `x` on `baseline`.
    fn glyph(&mut self, glyph: Glyph, x: f64, baseline: f64, color: Rgb);
    /// Draws `c` into `pen`'s cells if it is a line or block character drawn by hand; whether it is one.
    fn boxdraw(&mut self, c: char, pen: &Pen, color: Rgb) -> bool;
    /// Draws a glyph the program registered into `span`, the text's baseline at `baseline`.
    fn registered(&mut self, glyph: &ide_terminal::glyph::Glyph, span: CGRect, baseline: f64, color: Rgb);
    fn measure(&mut self, text: &str, face: Face) -> f64;
    /// `text` shaped by Core Text in `face`, starting at `x` on `baseline`.
    fn line(&mut self, text: &str, face: Face, x: f64, baseline: f64, color: Rgb);
    /// An underline of `kind` across `area` whose top is at `y`.
    fn underline(&mut self, kind: Stroke, area: CGRect, y: f64, color: Rgb);
}
