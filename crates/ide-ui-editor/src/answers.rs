//! The way back from a worker thread to the editor it worked for.

use std::sync::Arc;

use dispatch2::MainThreadBound;
use objc2::MainThreadMarker;
use objc2::rc::Weak;

use crate::view::EditorTextView;

/// Runs `then` on the main thread with the editor `target`, if it is still there.
pub(crate) fn on_main(
    target: Arc<MainThreadBound<Weak<EditorTextView>>>,
    then: impl FnOnce(&EditorTextView) + Send + 'static,
) {
    crate::util::main_soon(move || {
        if let Some(view) = MainThreadMarker::new().and_then(|mtm| target.get(mtm).load()) {
            then(&view);
        }
    });
}
