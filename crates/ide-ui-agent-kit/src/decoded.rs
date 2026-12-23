//! Pictures from outside, decoded by the sandboxed service before a view shows them.

use std::sync::Arc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSImageView};

/// Decoded pictures by a hash of their bytes.
pub type Pictures = std::rc::Rc<std::cell::RefCell<std::collections::HashMap<u64, Retained<NSImage>>>>;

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
    if let Some(image) = pictures.and_then(|p| p.borrow().get(&key).cloned()) {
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
                let Some(image) = decoded.and_then(splat_decoder::image) else {
                    return;
                };
                if let Some(pictures) = pictures.into_inner(mtm) {
                    pictures.borrow_mut().insert(key, image.clone());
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
