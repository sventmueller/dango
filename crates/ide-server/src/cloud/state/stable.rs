//! The hash the iPhone's ids of workspaces, client tabs and this machine are made with (F24). It gives what
//! `DefaultHasher` gave for the same values when the ids were first made, but by its own code: the standard library
//! leaves `DefaultHasher` and the `Hash` of a path free to change between releases, which would rename every id.

use std::path::Path;

/// The hash of `folder` as `Path::hash` fed it to `DefaultHasher` (SipHash-1-3 under the key 0) in Rust 1.100.
pub(crate) fn of_path(folder: &Path) -> u64 {
    siphash13(&path_bytes(folder.as_os_str().as_encoded_bytes()))
}

/// The hash of `text` as `str::hash` fed it to `DefaultHasher` in Rust 1.100.
pub(crate) fn of_str(text: &str) -> u64 {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0xff);
    siphash13(&bytes)
}

/// What `Path::hash` writes for a path of `bytes` on Unix: each component without separators and `.` items, then
/// a count of the components' lengths that tells `foo/bar` from `foobar`.
fn path_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut written = Vec::with_capacity(bytes.len() + 8);
    let mut chunk_bits: usize = 0;
    let mut start = 0;
    let mut chunk = |part: &[u8], written: &mut Vec<u8>| {
        chunk_bits = chunk_bits.wrapping_add(part.len()).rotate_right(2);
        written.extend_from_slice(part);
    };
    for (at, byte) in bytes.iter().enumerate() {
        if *byte != b'/' {
            continue;
        }
        if at > start {
            chunk(bytes.get(start..at).unwrap_or_default(), &mut written);
        }
        start = at + 1;
        start += match bytes.get(start..).unwrap_or_default() {
            [b'.'] => 1,
            [b'.', b'/', ..] => 1,
            _ => 0,
        };
    }
    if start < bytes.len() {
        chunk(bytes.get(start..).unwrap_or_default(), &mut written);
    }
    written.extend_from_slice(&chunk_bits.to_le_bytes());
    written
}

/// SipHash-1-3 of `bytes` under the key 0.
fn siphash13(bytes: &[u8]) -> u64 {
    let mut v = [
        0x736f_6d65_7073_6575_u64,
        0x646f_7261_6e64_6f6d,
        0x6c79_6765_6e65_7261,
        0x7465_6462_7974_6573,
    ];
    let (words, rest) = bytes.as_chunks::<8>();
    for word in words {
        let m = u64::from_le_bytes(*word);
        v[3] ^= m;
        round(&mut v);
        v[0] ^= m;
    }
    let mut tail = [0_u8; 8];
    for (slot, byte) in tail.iter_mut().zip(rest) {
        *slot = *byte;
    }
    let length = u64::try_from(bytes.len() & 0xff).unwrap_or_default();
    let b = (length << 56) | u64::from_le_bytes(tail);
    v[3] ^= b;
    round(&mut v);
    v[0] ^= b;
    v[2] ^= 0xff;
    for _ in 0..3 {
        round(&mut v);
    }
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

fn round(v: &mut [u64; 4]) {
    v[0] = v[0].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(13) ^ v[0];
    v[0] = v[0].rotate_left(32);
    v[2] = v[2].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(16) ^ v[2];
    v[0] = v[0].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(21) ^ v[0];
    v[2] = v[2].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(17) ^ v[2];
    v[2] = v[2].rotate_left(32);
}

#[cfg(test)]
mod tests {
    use std::hash::{Hash, Hasher};

    use super::*;

    fn default_hash(value: impl Hash) -> u64 {
        let mut hasher = std::hash::DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }

    #[test]
    fn the_ids_stay_what_the_default_hasher_made_them() {
        let paths = [
            "/home/dev/app",
            "/",
            "",
            "/a",
            "/a//b/./c/",
            "relative/./x",
            "/Users/someone/Projekte/äöü with spaces/x.y",
            "/a/.",
            "/a/..",
            "/a/.hidden/b",
            "/a-long-folder-name-of-more-than-eight-bytes/and/another/one",
        ];
        for path in paths {
            assert_eq!(of_path(Path::new(path)), default_hash(Path::new(path)), "{path:?}");
        }
        for text in ["", "local-7.1-2", "a much longer client id of many bytes", "ümlaut"] {
            assert_eq!(of_str(text), default_hash(text), "{text:?}");
        }
    }
}
