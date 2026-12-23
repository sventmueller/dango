//! Colours, glyphs and lines of text in a Core Graphics context whose y axis runs down, as the view's does.

use std::ptr::NonNull;

use ide_terminal::Rgb;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSFont, NSFontAttributeName};
use objc2_core_foundation::{CFAttributedString, CFRetained, CFString, CGAffineTransform, CGPoint, CGRect};
use objc2_core_graphics::{CGContext, CGGlyph};
use objc2_core_text::{CTFont, CTLine, kCTForegroundColorFromContextAttributeName};
use objc2_foundation::{NSMutableAttributedString, NSNumber, NSRange, NSString};

use crate::face::Face;
use crate::fonts::Fonts;
use crate::{constant, ns};

pub fn fill(ctx: &CGContext, color: Rgb, area: CGRect) {
    set_color(ctx, color, 1.0);
    CGContext::fill_rect(Some(ctx), area);
}

/// Makes `color` at `alpha` what the context fills and strokes with.
pub fn set_color(ctx: &CGContext, color: Rgb, alpha: f64) {
    let channel = |v: u8| f64::from(v) / 255.0;
    let (r, g, b) = (channel(color.r), channel(color.g), channel(color.b));
    CGContext::set_rgb_fill_color(Some(ctx), r, g, b, alpha);
    CGContext::set_rgb_stroke_color(Some(ctx), r, g, b, alpha);
}

/// Draws `glyphs` of `font` at `positions` along `baseline`, in a space turned upright for them.
pub fn show_glyphs(ctx: &CGContext, font: &CTFont, glyphs: &[CGGlyph], positions: &[CGPoint], baseline: f64) {
    let count = glyphs.len().min(positions.len());
    let c = Some(ctx);
    CGContext::save_g_state(c);
    CGContext::translate_ctm(c, 0.0, baseline);
    CGContext::scale_ctm(c, 1.0, -1.0);
    upright_text(ctx);
    // SAFETY: Both buffers hold at least `count` entries.
    unsafe {
        font.draw_glyphs(
            NonNull::from(glyphs).cast(),
            NonNull::from(positions).cast(),
            count,
            ctx,
        );
    }
    CGContext::restore_g_state(c);
}

/// Resets the text matrix, which AppKit leaves flipped for flipped views and whose translation is the position where
/// the last text drawn into the context ended; glyph positions are taken relative to it.
fn upright_text(ctx: &CGContext) {
    let identity = CGAffineTransform {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };
    CGContext::set_text_matrix(Some(ctx), identity);
}

/// A line of Core Text in `face` whose glyphs take the context's fill colour.
pub fn line_of(fonts: &Fonts, text: &str, face: Face) -> CFRetained<CTLine> {
    let font = fonts.font(face.index());
    let string = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(text));
    let whole = NSRange::new(0, string.length());
    // SAFETY: CTFont and NSFont are toll-free bridged, as are CFString and NSString.
    let (font, from_context) = unsafe {
        (
            &*std::ptr::from_ref::<CTFont>(&font).cast::<NSFont>(),
            &*std::ptr::from_ref::<CFString>(kCTForegroundColorFromContextAttributeName).cast::<NSString>(),
        )
    };
    let font_key = constant!(NSFontAttributeName);
    // SAFETY: The font key takes a font, Core Text's context colour key a boolean number.
    unsafe {
        string.addAttribute_value_range(font_key, font, whole);
        string.addAttribute_value_range(from_context, &NSNumber::numberWithBool(true), whole);
    }
    // SAFETY: NSAttributedString and CFAttributedString are toll-free bridged.
    let attributed = unsafe { &*Retained::as_ptr(&string).cast::<CFAttributedString>() };
    // SAFETY: The attributed string is valid for the call.
    unsafe { CTLine::with_attributed_string(attributed) }
}

pub fn line_width(line: &CTLine) -> f64 {
    // SAFETY: Null pointers skip the metrics not asked for.
    unsafe { line.typographic_bounds(std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) }
}

pub fn draw_line(ctx: &CGContext, line: &CTLine, x: f64, baseline: f64, color: Rgb) {
    set_color(ctx, color, 1.0);
    let c = Some(ctx);
    CGContext::save_g_state(c);
    CGContext::translate_ctm(c, x, baseline);
    CGContext::scale_ctm(c, 1.0, -1.0);
    upright_text(ctx);
    // SAFETY: The context is the one being drawn into.
    unsafe { line.draw(ctx) };
    CGContext::restore_g_state(c);
}
