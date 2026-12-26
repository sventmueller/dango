//! Pictures from outside, decoded by the sandboxed service before a view shows them.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSImageView};

/// The most the decoded pictures of one conversation take.
const KEPT_BYTES: usize = 32 << 20;

/// The decoded pictures shown last, by a hash of their bytes; its clones share them.
#[derive(Clone, Default)]
pub struct Pictures(Rc<RefCell<Recent<Retained<NSImage>>>>);

impl Pictures {
    /// Lets go of every picture; a view that shows one keeps it.
    pub fn clear(&self) {
        self.0.take();
    }

    fn get(&self, key: u64) -> Option<Retained<NSImage>> {
        self.0.borrow_mut().get(key)
    }

    fn keep(&self, key: u64, image: Retained<NSImage>, bytes: usize) {
        self.0.borrow_mut().keep(key, image, bytes, KEPT_BYTES);
    }
}

/// What was used last, up to a number of bytes.
struct Recent<T> {
    /// Each with its key and bytes, the one used longest ago first.
    kept: VecDeque<(u64, usize, T)>,
    bytes: usize,
}

impl<T> Default for Recent<T> {
    fn default() -> Recent<T> {
        Recent {
            kept: VecDeque::new(),
            bytes: 0,
        }
    }
}

impl<T: Clone> Recent<T> {
    fn get(&mut self, key: u64) -> Option<T> {
        let used = self.take(key)?;
        let value = used.2.clone();
        self.bytes += used.1;
        self.kept.push_back(used);
        Some(value)
    }

    /// Keeps `value` of `bytes`, letting go of the ones used longest ago beyond `most` bytes; one larger than that is
    /// not kept.
    fn keep(&mut self, key: u64, value: T, bytes: usize, most: usize) {
        self.take(key);
        if bytes > most {
            return;
        }
        self.bytes += bytes;
        self.kept.push_back((key, bytes, value));
        while self.bytes > most
            && let Some((_, gone, _)) = self.kept.pop_front()
        {
            self.bytes -= gone;
        }
    }

    fn take(&mut self, key: u64) -> Option<(u64, usize, T)> {
        let at = self.kept.iter().position(|(kept, ..)| *kept == key)?;
        let taken = self.kept.remove(at)?;
        self.bytes -= taken.1;
        Some(taken)
    }
}

/// Puts the picture `data` into `view` with the pixels `fit` asks for once the sandboxed decoding service has
/// turned it into pixels, as the previews do, so the app decodes no picture an agent or a pasteboard handed it.
pub fn show_decoded(
    mtm: MainThreadMarker,
    view: &NSImageView,
    data: &Arc<[u8]>,
    fit: splat_decoder::Fit,
    pictures: Option<&Pictures>,
) {
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        data.hash(&mut hasher);
        hasher.finish()
    };
    if let Some(image) = pictures.and_then(|pictures| pictures.get(key)) {
        view.setImage(Some(&image));
        return;
    }
    let view = dispatch2::MainThreadBound::new(objc2::rc::Weak::new(view), mtm);
    let pictures = dispatch2::MainThreadBound::new(pictures.cloned(), mtm);
    let started = ide_ui_common::util::spawn_with(
        "agent-picture",
        (view, pictures, Arc::clone(data)),
        move |(view, pictures, data)| {
            let decoded = splat_decoder::decode_to(&data, fit);
            ide_ui_common::util::main_soon(move || {
                let Some(mtm) = ide_core::main_thread::marker() else {
                    return;
                };
                let Some(decoded) = decoded else { return };
                let bytes = decoded.bytes();
                let Some(image) = splat_decoder::image(decoded) else {
                    return;
                };
                if let Some(pictures) = pictures.into_inner(mtm) {
                    pictures.keep(key, image.clone(), bytes);
                }
                if let Some(view) = view.into_inner(mtm).load() {
                    view.setImage(Some(&image));
                }
            });
        },
    );
    if let Err((_, why)) = started {
        ide_core::diag::report("showing a picture", why.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys<T>(recent: &Recent<T>) -> Vec<u64> {
        recent.kept.iter().map(|(key, ..)| *key).collect()
    }

    #[test]
    fn a_long_conversation_keeps_its_pictures_within_the_bound() {
        let mut recent = Recent::default();
        for key in 0..1_000 {
            recent.keep(key, key, 500, 32_000);
            assert!(recent.bytes <= 32_000, "{} bytes after {key}", recent.bytes);
        }
        assert_eq!(keys(&recent), (936..1_000).collect::<Vec<_>>());
    }

    #[test]
    fn the_picture_used_longest_ago_goes_first() {
        let mut recent = Recent::default();
        for key in [1, 2, 3] {
            recent.keep(key, key, 10, 30);
        }
        assert_eq!(recent.get(1), Some(1));
        recent.keep(4, 4, 10, 30);
        assert_eq!(keys(&recent), [3, 1, 4]);
        assert_eq!(recent.get(2), None);
    }

    #[test]
    fn a_picture_decoded_twice_counts_once_and_one_beyond_the_bound_pushes_none_out() {
        let mut recent = Recent::default();
        recent.keep(1, "a", 10, 30);
        recent.keep(1, "b", 12, 30);
        assert_eq!((keys(&recent), recent.bytes), (vec![1], 12));
        recent.keep(2, "c", 31, 30);
        assert_eq!((keys(&recent), recent.bytes), (vec![1], 12));
        assert_eq!(recent.get(1), Some("b"));
    }
}
