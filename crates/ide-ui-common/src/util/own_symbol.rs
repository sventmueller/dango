//! Symbols the app draws itself where SF Symbols has none: template images that take a button's or image view's tint
//! like an SF Symbol does, or images in one colour for places that tint nothing, such as a window tab's title. They
//! are bitmaps, since a window tab shows no image that is drawn only when it is shown.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBezierPath, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSGraphicsContext, NSImage, NSLineCapStyle,
    NSLineJoinStyle,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::ns;

/// The name of the factory symbol of the Software Factory.
pub const FACTORY_SYMBOL: &str = "ide.factory";
/// The name of the Git symbol: a merge of two branches, drawn as a line symbol.
pub const GIT_SYMBOL: &str = "ide.git";

/// The size of the drawing at 16 points, which is as large as an SF Symbol of that point size.
const BOX: NSSize = NSSize::new(20.0, 18.0);

/// How much of the box the drawing fills, so it looks as large as the SF Symbols beside it, which leave room in theirs.
const INK: f64 = 0.8;

/// The radius of the Git symbol's commit rings, in units of the box.
const GIT_RING: f64 = 1.7;
/// The width of the Git symbol's lines, in units of the box.
const GIT_LINE: f64 = 1.45;
/// The height of the lower ring's middle, so its stroke ends at the box's bottom.
const GIT_LOW: f64 = GIT_RING + GIT_LINE / 2.0;
/// The height of the upper rings' middle, so their stroke ends at the box's top.
const GIT_HIGH: f64 = BOX.height - GIT_LOW;

/// Pixels per point of the bitmap, as many as a Retina display has.
const PIXELS_PER_POINT: f64 = 2.0;

/// Whether the app draws the symbol `name` itself.
pub fn is_own_symbol(name: &str) -> bool {
    name == FACTORY_SYMBOL || name == GIT_SYMBOL
}

/// The symbol `name` the app draws itself, as large as an SF Symbol of `points`, described for VoiceOver.
pub(crate) fn own_symbol(name: &str, description: &str, points: f64) -> Option<Retained<NSImage>> {
    let image = render(name, description, points, &NSColor::blackColor())?;
    image.setTemplate(true);
    Some(image)
}

/// The symbol `name` the app draws itself at `points`, in `color` as the current appearance shows it.
pub fn own_symbol_in(name: &str, description: &str, points: f64, color: &NSColor) -> Option<Retained<NSImage>> {
    render(name, description, points, color)
}

fn render(name: &str, description: &str, points: f64, color: &NSColor) -> Option<Retained<NSImage>> {
    let draw: fn(NSRect) = match name {
        FACTORY_SYMBOL => draw_factory,
        GIT_SYMBOL => draw_git,
        _ => return None,
    };
    let size = NSSize::new(BOX.width * points / 16.0, BOX.height * points / 16.0);
    #[expect(clippy::cast_possible_truncation, reason = "a symbol's pixels, a few dozen")]
    let (wide, high) = (
        (size.width * PIXELS_PER_POINT).ceil() as isize,
        (size.height * PIXELS_PER_POINT).ceil() as isize,
    );
    // SAFETY: Without plane pointers the image rep allocates its own buffer of the given size.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            wide,
            high,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }?;
    rep.setSize(size);
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    color.set();
    draw(NSRect::new(NSPoint::new(0.0, 0.0), size));
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    image.addRepresentation(&rep);
    image.setAccessibilityDescription(Some(&ns(description)));
    Some(image)
}

/// A chimney, a sawtooth roof of three bays and a window in each, stroked as SF Symbols' regular weight is, in the
/// colour set.
fn draw_factory(rect: NSRect) {
    let full = rect.size.width / BOX.width;
    let scale = full * INK;
    let x0 = rect.origin.x + rect.size.width * (1.0 - INK) / 2.0;
    let y0 = rect.origin.y + rect.size.height * (1.0 - INK) / 2.0;
    let at = |x: f64, y: f64| NSPoint::new(x0 + x * scale, y0 + y * scale);
    let bay = (19.0 - 4.5) / 3.0;
    let outline = NSBezierPath::bezierPath();
    outline.moveToPoint(at(1.0, 0.75));
    outline.lineToPoint(at(1.0, 17.25));
    outline.lineToPoint(at(4.5, 17.25));
    for step in 0..3 {
        let left = 4.5 + bay * f64::from(step);
        outline.lineToPoint(at(left, 9.5));
        outline.lineToPoint(at(left + bay, 12.5));
    }
    outline.lineToPoint(at(19.0, 0.75));
    outline.closePath();
    outline.setLineWidth(1.4 * full);
    outline.setLineJoinStyle(NSLineJoinStyle::Round);
    outline.setLineCapStyle(NSLineCapStyle::Round);
    outline.stroke();
    for step in 0..3 {
        let middle = 4.5 + bay * (f64::from(step) + 0.5);
        let origin = at(middle - 1.0, 3.5);
        let window = NSRect::new(origin, NSSize::new(2.0 * scale, 2.0 * scale));
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(window, 0.4 * scale, 0.4 * scale).fill();
    }
}

/// A merge: a branch that runs into the stem beside it, with a ring for each of the three commits, stroked as SF
/// Symbols' regular weight is, in the colour set; the corner at the bottom right stays empty for a number.
fn draw_git(rect: NSRect) {
    let full = rect.size.width / BOX.width;
    let at = |x: f64, y: f64| NSPoint::new(rect.origin.x + x * full, rect.origin.y + y * full);
    let (stem, side, ring) = (6.0, 14.0, GIT_RING);
    let lines = NSBezierPath::bezierPath();
    lines.moveToPoint(at(stem, GIT_HIGH - ring));
    lines.lineToPoint(at(stem, GIT_LOW + ring));
    lines.moveToPoint(at(side, GIT_HIGH - ring));
    lines.lineToPoint(at(side, 12.15));
    lines.curveToPoint_controlPoint1_controlPoint2(at(stem, 6.78), at(side, 9.37), at(stem, 9.56));
    for (x, y) in [(stem, GIT_HIGH), (side, GIT_HIGH), (stem, GIT_LOW)] {
        let origin = at(x - ring, y - ring);
        lines.appendBezierPathWithOvalInRect(NSRect::new(origin, NSSize::new(2.0 * ring * full, 2.0 * ring * full)));
    }
    lines.setLineWidth(GIT_LINE * full);
    lines.setLineJoinStyle(NSLineJoinStyle::Round);
    lines.setLineCapStyle(NSLineCapStyle::Round);
    lines.stroke();
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::NSImageRep;

    use super::*;

    #[test]
    fn the_git_symbol_is_not_cut_at_its_top_or_bottom() {
        let image = render(GIT_SYMBOL, "Git", 16.0, &NSColor::blackColor()).expect("drawn");
        let rep: Retained<NSImageRep> = image.representations().firstObject().expect("a bitmap");
        let rep = rep.downcast::<NSBitmapImageRep>().expect("a bitmap");
        let (wide, high) = (rep.pixelsWide(), rep.pixelsHigh());
        for y in [0, high - 1] {
            for x in 0..wide {
                let alpha = rep.colorAtX_y(x, y).map_or(0.0, |color| color.alphaComponent());
                assert!(
                    alpha < 0.95,
                    "pixel {x},{y} is fully inked, so the drawing runs past the edge"
                );
            }
        }
    }
}
