//! What the self-test reads from and does with the parts of `lib.rs`, kept out of its production code.

use ide_ui_common::workspace_host::AsWorkspace;

use super::*;

/// An answer's markdown as its card sets it, for the self-test.
pub fn answer_text(
    mtm: objc2::MainThreadMarker,
    markdown: &str,
) -> objc2::rc::Retained<objc2_foundation::NSAttributedString> {
    markdown::render_with_figures(
        mtm,
        &crate::host::state().kit.figures(),
        markdown,
        style::BODY,
        markdown::Tone::Primary,
        500.0,
    )
}

/// The height an answer's markdown takes in its card at `width`.
pub fn answer_height(mtm: objc2::MainThreadMarker, markdown: &str, width: f64) -> f64 {
    use objc2_app_kit::NSView;
    let rendered = markdown::render_with_figures(
        mtm,
        &crate::host::state().kit.figures(),
        markdown,
        style::BODY,
        markdown::Tone::Primary,
        width,
    );
    let text = text::CardText::new(mtm, &rendered, width, true);
    let view: &NSView = &text;
    view.intrinsicContentSize().height
}

/// Whether `@terminal` finds a terminal's output in `controller`'s window.
pub fn terminal_context(controller: &(impl AsWorkspace + ?Sized)) -> bool {
    let controller = &controller.as_workspace();
    context::terminal(controller)
        .is_some_and(|a| matches!(a, ide_thread::Attachment::External { text, .. } if !text.is_empty()))
}

/// What `@browser` hands over from `controller`'s window, as outside text, given to `done`.
pub fn browser_context(controller: &(impl AsWorkspace + ?Sized), done: impl FnOnce(Option<String>) + 'static) {
    let controller = &controller.as_workspace();
    context::browser(&crate::host::state(), controller, move |page| {
        done(page.and_then(|a| match a {
            ide_thread::Attachment::External { text, .. } => Some(text),
            _ => None,
        }));
    });
}

/// How many notifications sessions posted, or would have where posting is not allowed.
pub fn notifications_posted() -> usize {
    notify::posted()
}

/// How long a session must stay idle before its "finished" notification goes out.
pub fn finished_notice_delay() -> std::time::Duration {
    crate::attention::FINISHED_SETTLE
}

/// How often [`agents`] looked for the programs since the start.
pub fn agent_searches() -> u64 {
    agent_search::SEARCHES.load(std::sync::atomic::Ordering::Relaxed)
}
