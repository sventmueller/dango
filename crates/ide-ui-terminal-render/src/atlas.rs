//! The textures an atlas keeps its sprites in (E5): one byte of coverage a pixel for everything drawn in the text's
//! colour, and premultiplied BGRA for emoji and other pictures with colours of their own, made only once one shows.
//! Each is filled shelf by shelf, doubles when a frame does not fit, and gets its new sprites from the next frame on
//! the GPU.

use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLDevice, MTLOrigin, MTLPixelFormat, MTLResourceOptions, MTLSize,
    MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

/// The side of the first coverage texture in pixels; it doubles when a single frame does not fit, up to `LAST_SIDE`.
pub(crate) const FIRST_SIDE: usize = 1024;
/// The first side of the texture of coloured sprites, which most screens never need.
pub(crate) const FIRST_COLOUR_SIDE: usize = 512;
pub(crate) const LAST_SIDE: usize = 8192;
/// A texture emptied again within this many frames is smaller than what the output cycles through, so it doubles
/// instead; Ghostty's only ever doubles (`font/SharedGrid.zig`, `error.AtlasFull`).
const CHURN_FRAMES: u64 = 120;

/// What a sprite's pixels hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Coverage, which the shader fills with the quad's colour.
    Mask = 0,
    /// Colours of its own, premultiplied BGRA.
    Colour = 1,
}

impl Kind {
    pub(crate) const ALL: [Kind; 2] = [Kind::Mask, Kind::Colour];

    pub(crate) fn of(coloured: bool) -> Kind {
        if coloured { Kind::Colour } else { Kind::Mask }
    }

    /// Bytes per pixel.
    pub(crate) fn bytes(self) -> usize {
        match self {
            Kind::Mask => 1,
            Kind::Colour => 4,
        }
    }

    fn format(self) -> MTLPixelFormat {
        match self {
            Kind::Mask => MTLPixelFormat::R8Unorm,
            Kind::Colour => MTLPixelFormat::BGRA8Unorm,
        }
    }

    fn first_side(self) -> usize {
        match self {
            Kind::Mask => FIRST_SIDE,
            Kind::Colour => FIRST_COLOUR_SIDE,
        }
    }
}

/// Rows of sprites of about one height, filled left to right.
#[derive(Debug, Default)]
pub(crate) struct Shelves {
    pub(crate) side: usize,
    pub(crate) rows: Vec<Shelf>,
    bottom: usize,
}

#[derive(Debug)]
pub(crate) struct Shelf {
    y: usize,
    height: usize,
    used: usize,
}

impl Shelves {
    pub(crate) fn new(side: usize) -> Shelves {
        Shelves {
            side,
            ..Shelves::default()
        }
    }

    /// Where a `width` × `height` sprite goes, leaving a pixel free to the right and below; none when it is full.
    pub(crate) fn place(&mut self, width: usize, height: usize) -> Option<(usize, usize)> {
        let side = self.side;
        if width >= side || height >= side {
            return None;
        }
        let fits = |shelf: &&mut Shelf| {
            shelf.height >= height && shelf.height <= height + height / 4 + 2 && shelf.used + width < side
        };
        if let Some(shelf) = self.rows.iter_mut().find(fits) {
            let at = (shelf.used, shelf.y);
            shelf.used += width + 1;
            return Some(at);
        }
        if self.bottom + height >= side {
            return None;
        }
        let y = self.bottom;
        self.bottom += height + 1;
        self.rows.push(Shelf {
            y,
            height,
            used: width + 1,
        });
        Some((0, y))
    }
}

/// A sprite's pixels on their way into the texture, in the bytes of its kind.
pub(crate) struct Upload {
    pub(crate) origin: MTLOrigin,
    pub(crate) size: MTLSize,
    pub(crate) pixels: Vec<u8>,
}

/// What `Page::make_room` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Room {
    /// There is more room now.
    pub(crate) made: bool,
    /// The sprites were forgotten.
    pub(crate) emptied: bool,
}

/// The texture of one kind of sprite and where they lie in it.
pub(crate) struct Page {
    kind: Kind,
    texture: Option<Texture>,
    pub(crate) shelves: Shelves,
    /// Sprites placed but not yet in the texture: the next frame copies them in on the GPU, after the frames before
    /// it read the texture, so the processor never waits for one.
    pub(crate) uploads: Vec<Upload>,
    /// The texture this one grew out of, whose pixels the next frame copies over first.
    outgrown: Option<Texture>,
    /// A sprite did not fit since the frame began.
    pub(crate) full: bool,
    /// The texture held sprites of earlier frames when the frame began.
    inherited: bool,
    /// The frame in which earlier frames' sprites last had to make room.
    made_room: Option<u64>,
    /// The side a single frame was seen to need.
    floor: usize,
}

impl Page {
    /// An empty page; the coverage texture is made at once, none when the device has no memory for it, the one of
    /// colours with its first sprite.
    pub(crate) fn new(kind: Kind, device: &ProtocolObject<dyn MTLDevice>) -> Option<Page> {
        let side = kind.first_side();
        let texture = match kind {
            Kind::Mask => Some(texture(device, kind, side)?),
            Kind::Colour => None,
        };
        Some(Page {
            kind,
            texture,
            shelves: Shelves::new(side),
            uploads: Vec::new(),
            outgrown: None,
            full: false,
            inherited: false,
            made_room: None,
            floor: side,
        })
    }

    pub(crate) fn texture(&self) -> Option<&ProtocolObject<dyn MTLTexture>> {
        self.texture.as_deref()
    }

    pub(crate) fn start_frame(&mut self) {
        self.full = false;
        self.inherited = !self.shelves.rows.is_empty();
    }

    /// Where a sprite of `width` × `height` pixels goes, making the texture where there is none yet; none when it
    /// does not fit.
    pub(crate) fn place(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        width: usize,
        height: usize,
    ) -> Option<(usize, usize)> {
        if self.texture.is_none() {
            self.texture = texture(device, self.kind, self.shelves.side);
        }
        let at = self.texture.as_ref().and_then(|_| self.shelves.place(width, height));
        if at.is_none() {
            self.full = true;
        }
        at
    }

    /// Makes room after a frame did not fit, for drawing it again: a texture that still holds sprites of earlier
    /// frames is emptied at its size, or doubles and keeps them when that keeps happening; one the frame alone filled
    /// doubles.
    pub(crate) fn make_room(&mut self, device: &ProtocolObject<dyn MTLDevice>, frame: u64) -> Room {
        if self.inherited {
            let churning = self.made_room.is_some_and(|at| frame - at <= CHURN_FRAMES);
            let emptied = !(churning && self.grow(device));
            if emptied {
                self.empty(self.shelves.side);
            }
            self.made_room = Some(frame);
            return Room { made: true, emptied };
        }
        let made = self.grow(device);
        self.floor = self.shelves.side;
        Room { made, emptied: false }
    }

    /// Moves the sprites into a texture twice the size, where they keep their places; false when it is as large as
    /// it gets.
    pub(crate) fn grow(&mut self, device: &ProtocolObject<dyn MTLDevice>) -> bool {
        let side = self.shelves.side * 2;
        if side > LAST_SIDE {
            return false;
        }
        if self.texture.is_some() {
            let Some(grown) = texture(device, self.kind, side) else {
                return false;
            };
            if let Some(outgrown) = self.texture.replace(grown) {
                // One that grew twice before a frame was committed never got the pixels of the one before it.
                self.outgrown.get_or_insert(outgrown);
            }
        }
        self.shelves.side = side;
        true
    }

    /// Starts over in the smallest texture, down to what one frame needs, that `used` pixels of sprites fill at most
    /// by half; a texture of colours none of which was used goes. Whether the sprites were forgotten.
    pub(crate) fn shrink(&mut self, device: &ProtocolObject<dyn MTLDevice>, used: usize) -> bool {
        if self.kind == Kind::Colour && used == 0 {
            if self.texture.is_none() && self.uploads.is_empty() {
                return false;
            }
            self.texture = None;
            self.floor = self.kind.first_side();
            self.empty(self.floor);
            return true;
        }
        let mut side = self.shelves.side;
        while side / 2 >= self.floor && used * 8 <= side * side {
            side /= 2;
        }
        if side < self.shelves.side
            && let Some(smaller) = texture(device, self.kind, side)
        {
            self.texture = Some(smaller);
            self.empty(side);
            return true;
        }
        false
    }

    /// Forgets every sprite; frames still on the GPU keep reading the old pixels, as Metal runs the next frame's
    /// copies over them only after those frames.
    pub(crate) fn empty(&mut self, side: usize) {
        self.uploads.clear();
        self.outgrown = None;
        self.shelves = Shelves::new(side);
    }

    /// The frame that copied the pending sprites in was committed.
    pub(crate) fn uploaded(&mut self) {
        self.uploads.clear();
        self.outgrown = None;
    }

    fn pending(&self) -> bool {
        !self.uploads.is_empty() || self.outgrown.is_some()
    }
}

/// A plain two-dimensional texture of `kind` that shaders read, `side` pixels square.
fn texture(device: &ProtocolObject<dyn MTLDevice>, kind: Kind, side: usize) -> Option<Texture> {
    // SAFETY: A plain two-dimensional texture without mipmaps.
    let descriptor = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            kind.format(),
            side,
            side,
            false,
        )
    };
    descriptor.setUsage(MTLTextureUsage::ShaderRead);
    device.newTextureWithDescriptor(&descriptor)
}

/// Copies the sprites placed in `pages` since the last committed frame into their textures, as the first pass of
/// `frame`; whether it could. They stay pending until each page is told it was uploaded.
pub(crate) fn upload(
    device: &ProtocolObject<dyn MTLDevice>,
    frame: &ProtocolObject<dyn MTLCommandBuffer>,
    pages: &[Page],
) -> bool {
    if !pages.iter().any(Page::pending) {
        return true;
    }
    let Some(blit) = crate::encoding::Blit::begin(frame) else {
        return false;
    };
    for page in pages {
        if let (Some(outgrown), Some(texture)) = (&page.outgrown, &page.texture) {
            copy_corner(&blit, outgrown, texture);
        }
    }
    // Metal reads a texture's rows from a buffer only at offsets that are a multiple of 4 bytes on the Mac.
    let mut pixels = Vec::new();
    let mut offsets = Vec::new();
    for upload in pages.iter().flat_map(|page| &page.uploads) {
        pixels.resize(pixels.len().next_multiple_of(4), 0);
        offsets.push(pixels.len());
        pixels.extend_from_slice(&upload.pixels);
    }
    if pixels.is_empty() {
        return true;
    }
    let bytes = NonNull::from(pixels.as_slice()).cast();
    // SAFETY: The pointer covers the pixels' bytes, which Metal copies into the new buffer.
    let staging =
        unsafe { device.newBufferWithBytes_length_options(bytes, pixels.len(), MTLResourceOptions::StorageModeShared) };
    let Some(staging) = staging else {
        return false;
    };
    let mut offsets = offsets.into_iter();
    for page in pages {
        for (upload, offset) in page.uploads.iter().zip(offsets.by_ref()) {
            let Some(texture) = &page.texture else { continue };
            let row = upload.size.width * page.kind.bytes();
            // SAFETY: Each copy reads one sprite's rows of the page's bytes per pixel from where they lie in the
            // staging buffer, which the command buffer retains, into a region inside the texture.
            unsafe {
                blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &staging,
                    offset,
                    row,
                    row * upload.size.height,
                    upload.size,
                    texture,
                    0,
                    0,
                    upload.origin,
                );
            }
        }
    }
    true
}

/// Copies the whole of `smaller` into the top left corner of `larger`, of the same format.
fn copy_corner(
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    smaller: &ProtocolObject<dyn MTLTexture>,
    larger: &ProtocolObject<dyn MTLTexture>,
) {
    let origin = MTLOrigin { x: 0, y: 0, z: 0 };
    let size = MTLSize {
        width: smaller.width(),
        height: smaller.height(),
        depth: 1,
    };
    // SAFETY: The whole of the smaller texture goes into the corner of the larger one of the same format; the command
    // buffer retains both.
    unsafe {
        blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
            smaller, 0, 0, origin, size, larger, 0, 0, origin,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_keep_sprites_apart_and_say_when_they_are_full() {
        let mut shelves = Shelves::new(64);
        let a = shelves.place(20, 10).unwrap();
        let b = shelves.place(20, 10).unwrap();
        let c = shelves.place(20, 30).unwrap();
        assert_eq!(a, (0, 0));
        assert_eq!(b, (21, 0));
        assert_eq!(c, (0, 11));
        assert!(shelves.place(64, 1).is_none(), "wider than the atlas");
        assert!(shelves.place(10, 40).is_none(), "no room below");
        assert_eq!(
            shelves.place(20, 9),
            Some((42, 0)),
            "a slightly lower sprite shares a shelf"
        );
    }

    #[test]
    fn coverage_takes_a_byte_a_pixel_and_colours_get_a_texture_only_once_one_comes() {
        let Some(device) = objc2_metal::MTLCreateSystemDefaultDevice() else {
            return;
        };
        let mask = Page::new(Kind::Mask, &device).unwrap();
        let texture = mask.texture().unwrap();
        assert_eq!(texture.pixelFormat(), MTLPixelFormat::R8Unorm);
        assert_eq!((texture.width(), texture.height()), (FIRST_SIDE, FIRST_SIDE));
        let mut colour = Page::new(Kind::Colour, &device).unwrap();
        assert!(colour.texture().is_none(), "no picture with colours yet");
        assert_eq!(colour.place(&device, 30, 30), Some((0, 0)));
        let texture = colour.texture().unwrap();
        assert_eq!(texture.pixelFormat(), MTLPixelFormat::BGRA8Unorm);
        assert_eq!(texture.width(), FIRST_COLOUR_SIDE);
        assert!(!colour.shrink(&device, 30 * 30), "in use");
        assert!(colour.shrink(&device, 0), "unused since the last look");
        assert!(colour.texture().is_none(), "and so it went");
    }
}
