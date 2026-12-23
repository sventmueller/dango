//! The images a command carries, and the mark for a message's images in a thread's text, which can show none.

use super::{Action, Image, MAX_IMAGES, image_field};

impl Action {
    /// The images it attaches to a message, at most [`MAX_IMAGES`]; none for an action without a message.
    pub fn images(&self) -> &[Image] {
        match self {
            Action::Prompt { images, .. } | Action::NewThread { images, .. } => {
                images.get(..MAX_IMAGES).unwrap_or(images)
            }
            _ => &[],
        }
    }

    /// The images of [`Self::images`], to put their bytes in.
    pub fn images_mut(&mut self) -> &mut [Image] {
        match self {
            Action::Prompt { images, .. } | Action::NewThread { images, .. } => images,
            _ => &mut [],
        }
    }
}

/// JPEG images called `names`, as a command names those whose files come beside it.
pub fn jpegs(names: impl IntoIterator<Item = Option<String>>) -> Vec<Image> {
    (names.into_iter().enumerate())
        .map(|(at, name)| Image {
            name,
            media_type: "image/jpeg".into(),
            field: image_field(at),
            data: None,
        })
        .collect()
}

/// What starts the last line of a user's message that names its images, such as `📷 2 images`.
pub const IMAGES_MARK: &str = "📷 ";

/// `text` with `note`, which names its images, as the last line of the user's message.
pub fn with_images(text: &str, note: &str) -> String {
    let text = text.trim_end();
    let sep = if text.is_empty() { "" } else { "\n" };
    format!("{text}{sep}{IMAGES_MARK}{note}")
}

/// The text of a user's message without the line [`with_images`] added.
pub fn without_images(text: &str) -> &str {
    match text.rsplit_once('\n') {
        Some((before, last)) if last.starts_with(IMAGES_MARK) => before,
        None if text.starts_with(IMAGES_MARK) => "",
        _ => text,
    }
}
