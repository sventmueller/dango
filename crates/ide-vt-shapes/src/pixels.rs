//! A decoded picture's pixels.

/// The longest side of an image a terminal takes.
const MOST_SIDE: u32 = 10_000;

/// An image's pixels: rows of RGBA, straight alpha, sRGB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Four bytes per pixel, row after row.
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// Pixels of `width` × `height` from `rgba`, if it holds exactly that many.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Pixels> {
        let fine = width > 0
            && height > 0
            && width <= MOST_SIDE
            && height <= MOST_SIDE
            && rgba.len() == usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
        fine.then_some(Pixels { width, height, rgba })
    }
}
