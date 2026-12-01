//! The images a snapshot shows (E27): a texture for each, made once and kept while frames show it, and a quad for
//! each placement, clipped to the grid, below the text where its stacking order is negative and above it otherwise.

use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGContext, CGDataProvider, CGImage, CGImageAlphaInfo,
    kCGColorSpaceSRGB,
};
use objc2_metal::{
    MTLDevice, MTLOrigin, MTLPixelFormat, MTLRegion, MTLSize, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use term_session::graphics::{Drawn, Pixels};

use crate::sprites::Quad;

/// How an image quad samples its texture: smoothly, as images are scaled.
pub(crate) const IMAGE: u32 = 3;

/// An image's texture, with the pixels it was made from.
struct Known {
    pixels: Arc<Pixels>,
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
}

/// The textures of the images a surface shows.
#[derive(Default)]
pub(crate) struct ImageTextures {
    known: HashMap<u64, Known>,
    unused: crate::release::Unused,
}

impl std::fmt::Debug for ImageTextures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageTextures")
            .field("known", &self.known.len())
            .finish()
    }
}

/// Where a frame's images go, in pixels of the drawable: the first cell's top left, a cell, the cell the core measured
/// the images in, and the grid they are clipped to.
pub(crate) type Placing = (((f64, f64), (f64, f64), (f64, f64)), [f64; 4]);

/// Where the images of `screen` go in a drawable of `scale` pixels per point, with cells of `m`.
pub(crate) fn placing(m: &crate::render::Metrics, scale: f64, screen: &term_session::Snapshot) -> Placing {
    let origin = (crate::render::INSET_X * scale, crate::render::INSET_Y * scale);
    let cell = (m.cell_width * scale, m.cell_height * scale);
    let measured = (f64::from(m.pixels(m.cell_width)), f64::from(m.pixels(m.cell_height)));
    let grid = [
        origin.0,
        origin.1,
        screen.columns as f64 * cell.0,
        screen.lines as f64 * cell.1,
    ];
    ((origin, cell, measured), grid)
}

/// The image quads of a frame and their textures, below and above the text.
#[derive(Default)]
pub(crate) struct Layers {
    pub(crate) below: Vec<(Quad, Retained<ProtocolObject<dyn MTLTexture>>)>,
    pub(crate) above: Vec<(Quad, Retained<ProtocolObject<dyn MTLTexture>>)>,
}

impl ImageTextures {
    /// The layers of `images`, placed as `placing` says. Textures of images no longer shown go.
    pub(crate) fn layers(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        images: &[Drawn],
        ((origin, cell, measured), grid): Placing,
    ) -> Layers {
        self.known.retain(|key, known| {
            images
                .iter()
                .any(|image| image.key == *key && Arc::ptr_eq(&image.pixels, &known.pixels))
        });
        let mut layers = Layers::default();
        for image in images {
            let Some(texture) = self.texture(device, image) else {
                continue;
            };
            let (sx, sy) = (cell.0 / measured.0.max(1.0), cell.1 / measured.1.max(1.0));
            let dest = [
                origin.0 + image.dest[0] * sx,
                origin.1 + image.dest[1] * sy,
                image.dest[2] * sx,
                image.dest[3] * sy,
            ];
            let Some((rect, uv)) = clip(dest, image.source, grid) else {
                continue;
            };
            #[expect(clippy::cast_possible_truncation, reason = "pixels of a drawable, far within f32")]
            let quad = Quad {
                rect: rect.map(|v| v as f32),
                uv: uv.map(|v| v as f32),
                color: [1.0, 1.0, 1.0, 1.0],
                mode: [IMAGE, 0, 0, 0],
            };
            if image.z < 0 {
                layers.below.push((quad, texture));
            } else {
                layers.above.push((quad, texture));
            }
        }
        layers
    }

    /// A frame drawn at `now` showed images or not; whether textures wait to go.
    pub(crate) fn shown(&mut self, any: bool, now: std::time::Instant) -> bool {
        self.unused.frame(any, now) && !self.known.is_empty()
    }

    /// Lets go of the textures once frames went without images for a while.
    pub(crate) fn sweep(&mut self, now: std::time::Instant) {
        if self.unused.expired(now) {
            self.known.clear();
        }
    }

    /// The texture of `image`, made where it is new or its pixels changed.
    fn texture(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        image: &Drawn,
    ) -> Option<Retained<ProtocolObject<dyn MTLTexture>>> {
        if let Some(known) = self.known.get(&image.key)
            && Arc::ptr_eq(&known.pixels, &image.pixels)
        {
            return Some(known.texture.clone());
        }
        let texture = upload(device, &image.pixels)?;
        self.known.insert(
            image.key,
            Known {
                pixels: Arc::clone(&image.pixels),
                texture: texture.clone(),
            },
        );
        Some(texture)
    }
}

/// A texture of `pixels`, premultiplied BGRA as the shader blends it.
pub(crate) fn upload(
    device: &ProtocolObject<dyn MTLDevice>,
    pixels: &Pixels,
) -> Option<Retained<ProtocolObject<dyn MTLTexture>>> {
    let (width, height) = (
        usize::try_from(pixels.width).ok()?,
        usize::try_from(pixels.height).ok()?,
    );
    // SAFETY: A plain two-dimensional texture without mipmaps.
    let descriptor = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            MTLPixelFormat::BGRA8Unorm,
            width,
            height,
            false,
        )
    };
    descriptor.setUsage(MTLTextureUsage::ShaderRead);
    let texture = device.newTextureWithDescriptor(&descriptor)?;
    let bgra: Vec<u8> = pixels
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| {
            let times = |c: u8| u8::try_from(u16::from(c) * u16::from(a) / 255).unwrap_or(u8::MAX);
            [times(b), times(g), times(r), a]
        })
        .collect();
    let region = MTLRegion {
        origin: MTLOrigin { x: 0, y: 0, z: 0 },
        size: MTLSize {
            width,
            height,
            depth: 1,
        },
    };
    // SAFETY: The texture is `width` × `height` BGRA pixels of shared storage, and `bgra` holds exactly those rows of
    // `width * 4` bytes; the bytes are copied before the call returns.
    unsafe {
        texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
            region,
            0,
            NonNull::new(bgra.as_ptr().cast_mut().cast())?,
            width * 4,
        );
    }
    Some(texture)
}

/// Draws the images of `screen` below the text (`below`) or above it into `ctx`, a flipped context in points, for
/// pictures of the view and where there is no GPU.
pub(crate) fn draw_with_core_graphics(
    ctx: &CGContext,
    m: &crate::render::Metrics,
    screen: &term_session::Snapshot,
    below: bool,
) {
    let ((origin, cell, measured), grid) = placing(m, 1.0, screen);
    for image in screen.images.0.iter().filter(|image| (image.z < 0) == below) {
        let (sx, sy) = (cell.0 / measured.0.max(1.0), cell.1 / measured.1.max(1.0));
        let dest = [
            origin.0 + image.dest[0] * sx,
            origin.1 + image.dest[1] * sy,
            image.dest[2] * sx,
            image.dest[3] * sy,
        ];
        let Some((rect, source)) = clip(dest, image.source, grid) else {
            continue;
        };
        let Some(picture) = cg_image(&image.pixels) else {
            continue;
        };
        let cut = CGRect::new(CGPoint::new(source[0], source[1]), CGSize::new(source[2], source[3]));
        let Some(part) = CGImage::with_image_in_rect(Some(&picture), cut) else {
            continue;
        };
        CGContext::save_g_state(Some(ctx));
        // Core Graphics draws an image upright in unflipped coordinates; the view's are flipped.
        CGContext::translate_ctm(Some(ctx), rect[0], rect[1] + rect[3]);
        CGContext::scale_ctm(Some(ctx), 1.0, -1.0);
        CGContext::draw_image(
            Some(ctx),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(rect[2], rect[3])),
            Some(&part),
        );
        CGContext::restore_g_state(Some(ctx));
    }
}

/// `pixels` as a Core Graphics image: the RGBA rows as they are, not decoded from any file format.
fn cg_image(pixels: &Pixels) -> Option<objc2_core_foundation::CFRetained<CGImage>> {
    let data = objc2_core_foundation::CFData::from_bytes(&pixels.rgba);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    // SAFETY: Core Graphics exports its colour space names when it loads and never changes them.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let (width, height) = (
        usize::try_from(pixels.width).ok()?,
        usize::try_from(pixels.height).ok()?,
    );
    // SAFETY: The provider holds `width * 4 * height` bytes of 8-bit RGBA with straight alpha last, as described; no
    // decode array is passed.
    unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            width * 4,
            Some(&space),
            CGBitmapInfo(CGImageAlphaInfo::Last.0),
            Some(&provider),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

/// `dest` cut to `grid` and the part of `source` that remains, both as x, y, width, height; none where nothing does.
fn clip(dest: [f64; 4], source: [f64; 4], grid: [f64; 4]) -> Option<([f64; 4], [f64; 4])> {
    let left = dest[0].max(grid[0]);
    let top = dest[1].max(grid[1]);
    let right = (dest[0] + dest[2]).min(grid[0] + grid[2]);
    let bottom = (dest[1] + dest[3]).min(grid[1] + grid[3]);
    if right <= left || bottom <= top || dest[2] <= 0.0 || dest[3] <= 0.0 {
        return None;
    }
    let (scale_x, scale_y) = (source[2] / dest[2], source[3] / dest[3]);
    Some((
        [left, top, right - left, bottom - top],
        [
            source[0] + (left - dest[0]) * scale_x,
            source[1] + (top - dest[1]) * scale_y,
            (right - left) * scale_x,
            (bottom - top) * scale_y,
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_go_once_frames_went_without_images_for_a_while() {
        let Some(gpu) = crate::gpu::shared() else { return };
        let image = Drawn {
            key: 1,
            pixels: Arc::new(Pixels::new(1, 1, vec![255, 0, 0, 255]).unwrap()),
            dest: [0.0, 0.0, 10.0, 10.0],
            source: [0.0, 0.0, 1.0, 1.0],
            z: 0,
        };
        let mut textures = ImageTextures::default();
        let placing = (((0.0, 0.0), (10.0, 20.0), (10.0, 20.0)), [0.0, 0.0, 100.0, 100.0]);
        assert_eq!(textures.layers(gpu.device(), &[image], placing).above.len(), 1);
        let start = std::time::Instant::now();
        assert!(!textures.shown(true, start));
        assert!(textures.shown(false, start), "the first frame without images");
        textures.sweep(start + crate::release::GRACE / 2);
        assert_eq!(textures.known.len(), 1, "kept for a quick way back");
        textures.sweep(start + crate::release::GRACE);
        assert!(textures.known.is_empty());
    }

    #[test]
    fn an_image_reaching_past_the_grid_is_cut_with_its_source() {
        let cut = clip([-10.0, 0.0, 40.0, 20.0], [0.0, 0.0, 4.0, 2.0], [0.0, 0.0, 20.0, 100.0]);
        assert_eq!(cut, Some(([0.0, 0.0, 20.0, 20.0], [1.0, 0.0, 2.0, 2.0])));
        assert_eq!(clip([30.0, 0.0, 10.0, 10.0], [0.0; 4], [0.0, 0.0, 20.0, 20.0]), None);
    }
}
