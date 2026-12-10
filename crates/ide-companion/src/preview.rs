//! Files the iPhone shows as the Mac's Quick Look would rather than as text (E264): pictures, PDF, sound, films, fonts
//! and office documents up to [`MAX_PREVIEW_BYTES`]. The detail goes in [`crate::DETAIL_FIELD`] and the file itself in
//! [`crate::DETAIL_ASSET`], which other details use only when they are too large to go inline, so the record type
//! needs no new field in the production schema.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// How large a file a [`crate::Want::Preview`] hands over, in bytes.
pub const MAX_PREVIEW_BYTES: u64 = 20 * 1024 * 1024;

/// The extensions of the files Dango's previews on the Mac show, in lower case.
const PREVIEWED: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "heif", "avif", "ico", "icns", "psd", "pdf",
    "mp3", "wav", "m4a", "aac", "aif", "aiff", "flac", "mp4", "mov", "m4v", "ttf", "otf", "ttc", "doc", "docx", "xls",
    "xlsx", "ppt", "pptx", "pages", "numbers", "key", "rtf",
];

/// Whether the file named `name` is one the iPhone previews rather than reads as text.
pub fn previewable(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty() && PREVIEWED.contains(&extension.to_ascii_lowercase().as_str())
    })
}

/// A file to preview.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePreview {
    /// Its path in the project.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// Why it comes without its content, such as its size or its secrets.
    pub reason: Option<String>,
    /// Where the iPhone keeps the content it received; the Mac sends it in [`crate::DETAIL_ASSET`], not here.
    #[serde(skip)]
    pub local: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_documents_and_films_are_previewed_text_is_not() {
        assert!(previewable("shot.PNG"));
        assert!(previewable("docs/manual.pdf"));
        assert!(previewable("demo.mov"));
        assert!(!previewable("main.rs"));
        assert!(!previewable("README.md"));
        assert!(!previewable(".png"));
        assert!(!previewable("png"));
    }
}
