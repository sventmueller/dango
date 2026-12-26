//! The pictures a tool call returned, such as a screenshot or an image file the agent read.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// How large one picture may be, in bytes; agents hand their models none that are larger.
const PICTURE_BYTES: usize = 8 << 20;
/// How many pictures of one tool call stay.
const CALL_PICTURES: usize = 12;

/// A picture a tool call returned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    media_type: String,
    #[serde(with = "ide_base::image_text")]
    data: Arc<[u8]>,
}

impl Picture {
    /// The picture in `data`, by its first bytes rather than by what the agent calls it; `None` for anything but a
    /// PNG, JPEG, GIF or WebP file, and for one that is too large.
    pub fn of(data: impl Into<Arc<[u8]>>) -> Option<Picture> {
        let data = data.into();
        let media_type = match &*data {
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            [0xff, 0xd8, 0xff, ..] => "image/jpeg",
            [b'G', b'I', b'F', b'8', ..] => "image/gif",
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
            _ => return None,
        };
        (data.len() <= PICTURE_BYTES).then(|| Picture {
            media_type: media_type.to_owned(),
            data,
        })
    }

    /// The picture in base64 text, as the agents' protocols carry it.
    pub fn decoded(text: &str) -> Option<Picture> {
        if text.len() / 4 * 3 > PICTURE_BYTES + 2 {
            return None;
        }
        Picture::of(ide_base::image_text::decode(text)?)
    }

    /// The picture in the file at `path`, which an agent named instead of sending it; blocks.
    pub fn read(path: &std::path::Path) -> Option<Picture> {
        let bytes = std::fs::metadata(path).and_then(|meta| {
            let fits = usize::try_from(meta.len()).is_ok_and(|len| len <= PICTURE_BYTES);
            (meta.is_file() && fits).then(|| std::fs::read(path)).transpose()
        });
        ide_core::diag::unless_missing("reading a picture an agent named", path, bytes)?.and_then(Picture::of)
    }

    /// Its type, such as `image/png`.
    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    /// The bytes of its file.
    pub fn data(&self) -> &Arc<[u8]> {
        &self.data
    }

    /// The ending of a file that holds it.
    pub fn extension(&self) -> &'static str {
        match self.media_type.as_str() {
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            _ => "png",
        }
    }
}

/// The first of `pictures`, as many as a tool call keeps.
pub(crate) fn kept(mut pictures: Vec<Picture>) -> Arc<[Picture]> {
    pictures.truncate(CALL_PICTURES);
    pictures.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_picture_files_become_pictures_whatever_the_agent_calls_them() {
        let kind = |data: &[u8]| Picture::of(data).map(|picture| (picture.media_type.clone(), picture.extension()));
        assert_eq!(kind(b"\x89PNG\r\n"), Some(("image/png".to_owned(), "png")));
        assert_eq!(kind(b"\xff\xd8\xff\xe0"), Some(("image/jpeg".to_owned(), "jpg")));
        assert_eq!(kind(b"GIF89a"), Some(("image/gif".to_owned(), "gif")));
        assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8 "), Some(("image/webp".to_owned(), "webp")));
        for other in [&b"<svg/>"[..], b"SECRET=1", b"", b"RIFF\0\0\0\0WAVE"] {
            assert_eq!(kind(other), None);
        }
        let mut large = vec![0u8; PICTURE_BYTES + 1];
        large[..4].copy_from_slice(b"\x89PNG");
        assert_eq!(Picture::of(large), None);
    }

    #[test]
    fn a_picture_is_read_from_base64_and_from_a_file_that_is_one() {
        assert_eq!(Picture::decoded("iVBORw0K").unwrap().media_type, "image/png");
        assert_eq!(Picture::decoded("not base64"), None);
        let folder = std::env::temp_dir().join(format!("ide-thread-picture-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.png"), b"\x89PNG\r\n").unwrap();
        std::fs::write(folder.join("b.png"), b"text").unwrap();
        assert!(Picture::read(&folder.join("a.png")).is_some());
        for none in ["b.png", "c.png", ""] {
            assert_eq!(Picture::read(&folder.join(none)), None, "{none}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
