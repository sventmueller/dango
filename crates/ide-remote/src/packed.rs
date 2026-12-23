//! Large files the app bundle carries packed: the length of the file as eight bytes little-endian, then its LZMA
//! stream of Apple's Compression framework, which `xtask/src/packing.rs` writes.

use std::io;
use std::path::Path;

/// The extension of a packed file, after its own name.
pub const EXTENSION: &str = "lzma";

/// The bytes of the file at `path`, unpacked where its name says it is packed.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    let bytes = std::fs::read(path)?;
    if path.extension().is_none_or(|extension| extension != EXTENSION) {
        return Ok(bytes);
    }
    unpack(&bytes).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the packed file is damaged"))
}

/// Only a Mac has a bundle to read from.
#[cfg(not(target_vendor = "apple"))]
fn unpack(_packed: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(target_vendor = "apple")]
fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    use std::ffi::{c_int, c_void};

    /// `COMPRESSION_LZMA` of `<compression.h>`.
    const LZMA: c_int = 0x306;
    /// More than any file the bundle carries; a length beyond it is a broken file, not memory to ask for.
    const LONGEST: usize = 1 << 30;

    #[link(name = "compression")]
    unsafe extern "C" {
        fn compression_decode_buffer(
            dst: *mut u8,
            dst_size: usize,
            src: *const u8,
            src_size: usize,
            scratch: *mut c_void,
            algorithm: c_int,
        ) -> usize;
    }

    let (length, stream) = packed.split_first_chunk::<8>()?;
    let length = usize::try_from(u64::from_le_bytes(*length))
        .ok()
        .filter(|length| *length <= LONGEST)?;
    // The decoder stops at the end of the buffer without saying so; a byte to spare shows a stream that holds more.
    let mut bytes = vec![0; length + 1];
    // SAFETY: Both buffers are valid for the lengths given; without a scratch buffer the library allocates its own.
    let written = unsafe {
        compression_decode_buffer(
            bytes.as_mut_ptr(),
            bytes.len(),
            stream.as_ptr(),
            stream.len(),
            std::ptr::null_mut(),
            LZMA,
        )
    };
    (written == length).then(|| {
        bytes.truncate(length);
        bytes
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 4096 times `dango\n` as the bundler packs it.
    const PACKED: &[u8] = include_bytes!("packed/sample.lzma");

    #[test]
    fn a_packed_file_reads_as_its_bytes_and_a_broken_one_as_an_error() {
        let dir = ide_core::testing::scratch("packed");
        let whole = "dango\n".repeat(4096).into_bytes();
        let path = dir.join("sample.lzma");
        std::fs::write(&path, PACKED).unwrap();
        assert_eq!(read(&path).unwrap(), whole);
        for broken in [&PACKED[..PACKED.len() / 2], &PACKED[..4], &[0xff; 40]] {
            std::fs::write(&path, broken).unwrap();
            assert_eq!(read(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn a_file_that_is_not_packed_reads_as_it_is() {
        let dir = ide_core::testing::scratch("packed-plain");
        let path = dir.join("ide-server");
        std::fs::write(&path, PACKED).unwrap();
        assert_eq!(read(&path).unwrap(), PACKED);
    }
}
