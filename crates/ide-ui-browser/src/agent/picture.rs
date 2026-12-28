//! A picture of what an agent's tab shows, small enough for a model to read.

use std::path::PathBuf;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadOnly};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSGraphicsContext, NSImage, NSRectFill,
};
use objc2_foundation::{NSDictionary, NSError, NSPoint, NSRect, NSSize};
use objc2_web_kit::{WKSnapshotConfiguration, WKWebView};

use super::Fault;
use ide_ui_common::util::guarded;

/// The longest side of a picture, in pixels.
const LONGEST: f64 = 1568.0;
/// The longest side of a picture kept as a file, in pixels.
const LONGEST_KEPT: f64 = 16_000.0;
/// The bytes from which a picture is sent as JPEG.
const MOST_PNG: usize = 1_500_000;

/// An encoded picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    /// Its media type, such as `image/png`.
    pub media_type: &'static str,
    /// Where it lies in full size, where that was asked for.
    pub file: Option<PathBuf>,
}

/// What of a page a picture shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Shot {
    /// What the tab shows.
    #[default]
    Visible,
    /// The page from its top to its end.
    Whole,
    /// The element with this id.
    Element(String),
}

/// A picture for the model and, where asked for, one in full size for a file.
pub(super) type Taken = (Picture, Option<Vec<u8>>);

/// Takes a picture of the part of the page `web` shows, or of `part` of that, also in full size with `keeps`.
pub(super) fn take(web: &WKWebView, part: Option<NSRect>, keeps: bool, done: impl Fn(Result<Taken, Fault>) + 'static) {
    let handler = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
        guarded((), || {
            // SAFETY: WebKit hands over the picture, or nil, valid for the duration of the call.
            let image = unsafe { image.as_ref() };
            let taken = image.and_then(|image| {
                let full = || drawn(image, LONGEST_KEPT).and_then(|rep| bytes_of(&rep, NSBitmapImageFileType::PNG));
                Some((encoded(image)?, keeps.then(full).flatten()))
            });
            done(taken.ok_or(Fault::Picture));
        });
    });
    // SAFETY: A plain configuration of the visible part. Waiting for screen updates would wait for a tab that shows
    // behind others to be drawn.
    unsafe {
        let configuration = WKSnapshotConfiguration::new(web.mtm());
        configuration.setAfterScreenUpdates(false);
        if let Some(part) = part {
            configuration.setRect(part);
        }
        web.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &handler);
    }
}

/// The pixels a picture of `size` points gets: one each, fewer where a side would be longer than `longest`.
fn pixels(size: NSSize, longest: f64) -> Option<(isize, isize)> {
    let (width, height) = (size.width, size.height);
    if !(width >= 1.0 && height >= 1.0 && width.is_finite() && height.is_finite()) {
        return None;
    }
    let scale = (longest / width.max(height)).min(1.0);
    #[expect(clippy::cast_possible_truncation, reason = "between 1 and `longest`")]
    let side = |length: f64| (length * scale).round().clamp(1.0, longest) as isize;
    Some((side(width), side(height)))
}

fn drawn(image: &NSImage, longest: f64) -> Option<Retained<NSBitmapImageRep>> {
    let (width, height) = pixels(image.size(), longest)?;
    // SAFETY: Without plane pointers the image rep allocates its own buffer of the given size.
    let rep: Retained<NSBitmapImageRep> = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width,
            height,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width as f64, height as f64));
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    NSColor::whiteColor().setFill();
    NSRectFill(frame);
    image.drawInRect(frame);
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    Some(rep)
}

fn bytes_of(rep: &NSBitmapImageRep, kind: NSBitmapImageFileType) -> Option<Vec<u8>> {
    // SAFETY: An empty property dictionary, which every file type accepts.
    let data = unsafe { rep.representationUsingType_properties(kind, &NSDictionary::new()) };
    data.map(|data| data.to_vec())
}

fn encoded(image: &NSImage) -> Option<Picture> {
    let rep = drawn(image, LONGEST)?;
    // Text stays sharp as PNG; a page of photos would grow beyond what a model takes.
    if let Some(bytes) = bytes_of(&rep, NSBitmapImageFileType::PNG).filter(|bytes| bytes.len() <= MOST_PNG) {
        return Some(Picture {
            bytes,
            media_type: "image/png",
            file: None,
        });
    }
    Some(Picture {
        bytes: bytes_of(&rep, NSBitmapImageFileType::JPEG)?,
        media_type: "image/jpeg",
        file: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_shape_within_the_longest_side() {
        assert_eq!(pixels(NSSize::new(1280.0, 800.0), LONGEST), Some((1280, 800)));
        assert_eq!(pixels(NSSize::new(3136.0, 1000.0), LONGEST), Some((1568, 500)));
        assert_eq!(pixels(NSSize::new(1000.0, 15680.0), LONGEST), Some((100, 1568)));
        assert_eq!(pixels(NSSize::new(9000.0, 1.0), LONGEST), Some((1568, 1)));
        assert_eq!(pixels(NSSize::new(0.0, 800.0), LONGEST), None);
    }
}
