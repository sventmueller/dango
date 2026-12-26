//! The self-test's hooks of `palette.rs`.

use objc2_foundation::NSPoint;

use super::*;

/// Whether a click on the middle of the open palette reaches it, so that nothing of its window covers it.
pub fn in_front() -> bool {
    let state = crate::host::host().state();
    with_open(&state, |palette| {
        let root = &palette.root;
        let Some(content) = root.window().and_then(|window| window.contentView()) else {
            return false;
        };
        content.layoutSubtreeIfNeeded();
        let size = root.bounds().size;
        // The content view hit-tests points in its superview's coordinates, which are the window's.
        let middle = root.convertPoint_toView(NSPoint::new(size.width / 2.0, size.height / 2.0), None);
        content.hitTest(middle).is_some_and(|hit| hit.isDescendantOf(root))
    })
    .unwrap_or(false)
}

/// Where the open palette sits, for the detail of a failed check.
pub fn whereabouts() -> String {
    let state = crate::host::host().state();
    with_open(&state, |palette| {
        let root = &palette.root;
        let window = root.window();
        let typing = window
            .as_ref()
            .and_then(|window| window.firstResponder())
            .and_then(|responder| responder.downcast::<NSView>().ok())
            .is_some_and(|view| view.isDescendantOf(root));
        format!(
            "window {:?}, key {}, hidden {}, frame {:?}, keyboard in it {typing}",
            window.as_ref().map(|window| window.windowNumber()),
            window.as_ref().is_some_and(|window| window.isKeyWindow()),
            root.isHiddenOrHasHiddenAncestor(),
            root.convertRect_toView(root.bounds(), None),
        )
    })
    .unwrap_or_else(|| "closed".into())
}

/// Types `query` into the open palette, as the keyboard would, and runs the entry it selects with `run`; the titles
/// it found, the best first.
pub fn drive(query: &str, run: bool) -> Vec<String> {
    let state = crate::host::host().state();
    with_open(&state, |palette| palette.field.setStringValue(&ns(query)));
    filter(&state);
    let titles = with_open(&state, |palette| {
        palette
            .found
            .iter()
            .map(|index| palette.entries[*index].title.clone())
            .collect()
    })
    .unwrap_or_default();
    if run {
        confirm_selection(&state);
    }
    titles
}
