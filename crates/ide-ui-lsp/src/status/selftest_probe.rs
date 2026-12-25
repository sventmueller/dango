//! The self-test's hooks of `status.rs`.

use objc2_app_kit::NSControl;

use super::*;

/// The breadcrumbs the bar of `view` shows, for the self-test.
pub fn crumbs(view: &dyn Editor) -> String {
    let state = view.lsp().borrow();
    state
        .status
        .as_ref()
        .filter(|bar| !bar.crumbs.isHidden())
        .map(|bar| bar.crumbs.title().to_string())
        .unwrap_or_default()
}

/// What the bar of `view` shows, for the self-test: the problems and the server's line.
pub fn shown(view: &dyn Editor) -> (String, String) {
    let state = view.lsp().borrow();
    state.status.as_ref().map_or_else(Default::default, |bar| {
        (bar.problems.title().to_string(), bar.server.stringValue().to_string())
    })
}

/// The passing remark the status bar of `view` shows, for the self-test.
pub fn note_of(view: &dyn Editor) -> Option<String> {
    view.lsp().borrow().note.clone()
}

/// The sizes of the text of every entry in the bar of `view`, for the self-test.
pub fn text_points(view: &dyn Editor) -> Vec<f64> {
    let state = view.lsp().borrow();
    let Some(bar) = state.status.as_ref() else {
        return Vec::new();
    };
    // SAFETY: The bar's stack outlives this call, which runs on the main thread.
    let stack = unsafe { bar.problems.superview() };
    stack
        .into_iter()
        .flat_map(|stack| stack.subviews())
        .filter_map(|entry| entry.downcast::<NSControl>().ok()?.font())
        .map(|font| font.pointSize())
        .collect()
}
