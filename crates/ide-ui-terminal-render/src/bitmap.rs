//! Pictures drawn with Core Graphics into memory.

use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextGetBytesPerRow, CGBitmapContextGetData, CGColorSpace, CGContext,
    CGImageAlphaInfo, CGImageByteOrderInfo, kCGColorSpaceSRGB,
};

/// The BGRA pixels `draw` paints into a `width` × `height` bitmap that starts at `origin` pixels from the point
/// sprites are drawn at, in points scaled by `scale` and running down like the view's.
pub fn bitmap(
    width: usize,
    height: usize,
    scale: f64,
    origin: (f64, f64),
    draw: &dyn Fn(&CGContext),
) -> Option<Vec<u8>> {
    let ctx = context(width, height)?;
    let c = Some(&*ctx);
    CGContext::translate_ctm(c, 0.0, height as f64);
    CGContext::scale_ctm(c, 1.0, -1.0);
    CGContext::translate_ctm(c, -origin.0, -origin.1);
    CGContext::scale_ctm(c, scale, scale);
    draw(&ctx);
    let data = CGBitmapContextGetData(c).cast::<u8>();
    let stride = CGBitmapContextGetBytesPerRow(c);
    if data.is_null() {
        return None;
    }
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        // SAFETY: The context's buffer holds `height` rows of `stride` bytes, each starting with `width` pixels.
        let line = unsafe { std::slice::from_raw_parts(data.add(row * stride), width * 4) };
        pixels.extend_from_slice(line);
    }
    Some(pixels)
}

/// A transparent sRGB bitmap of `width` × `height` pixels, BGRA in memory like the texture of coloured sprites.
fn context(width: usize, height: usize) -> Option<CFRetained<CGContext>> {
    // SAFETY: The name is one of Core Graphics' own colour spaces.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: A null buffer lets Core Graphics allocate one for the size given.
    unsafe { CGBitmapContextCreate(std::ptr::null_mut(), width, height, 8, 0, Some(&space), info) }
}
