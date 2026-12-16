//! What the self-test reads from and does with the parts of `lib.rs`, kept out of its production code.

use super::*;

pub use ide_session::stand_in::{
    set_test_codex, set_test_launch, set_test_opencode, set_test_program as set_test_claude, set_test_register,
};

pub use super::rewind_actions::{alerts_seen, answer_alerts};

#[cfg(feature = "checkpoints")]
pub use super::checkpoint::review::{
    close_turn_review, open_turn_review, reject_turn_parts, toggle_turn_part, turn_bar_text, turn_rejection_undoable,
    turn_review_parts, turn_review_window, undo_turn_rejection,
};
#[cfg(feature = "checkpoints")]
pub use super::checkpoint::{checkpoint_folder, finish_folder_checkpoint, forget_folder_checkpoints, rewind_folder};

pub use super::context_view::{
    click as click_context, close as close_context, cost_text, seen as context_seen, token_text,
};

pub use super::figures::{asked_for as asked_for_figure, is_dark};

pub use super::tab::{INPUT_INSET, INPUT_WIDTH, SIDE_MARGIN};

pub use super::tab_probe::TabMenu;

pub use super::usage::inject as inject_usage;

/// An answer's markdown as its card sets it, for the self-test.
pub fn answer_text(
    mtm: objc2::MainThreadMarker,
    markdown: &str,
) -> objc2::rc::Retained<objc2_foundation::NSAttributedString> {
    markdown::render_with_figures(mtm, markdown, style::BODY, markdown::Tone::Primary, 500.0)
}

/// The height an answer's markdown takes in its card at `width`.
pub fn answer_height(mtm: objc2::MainThreadMarker, markdown: &str, width: f64) -> f64 {
    use objc2_app_kit::NSView;
    let rendered = markdown::render_with_figures(mtm, markdown, style::BODY, markdown::Tone::Primary, width);
    let text = text::CardText::new(mtm, &rendered, width, true);
    let view: &NSView = &text;
    view.intrinsicContentSize().height
}

pub use super::cards::Part;

pub use super::cards::request::{ALLOW_ALWAYS, ALLOW_ONCE, DENY};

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

/// Opens an AI tab in `cwd` titled `title` that plays recordings instead of running `claude`, for the self-test.
pub fn open_replay_in(controller: &(impl AsWorkspace + ?Sized), cwd: std::path::PathBuf, title: &str) -> Rc<AgentTab> {
    let controller = &controller.as_workspace();
    let state = crate::host::state();
    let tab = super::tab_probe::open_replay_in(controller, &state, cwd);
    tab.set_custom_title(&state, title);
    state.agent_tabs.tabs.borrow_mut().push(tab.clone());
    changed(&state, controller);
    tab
}

/// Opens an agent tab that plays recordings instead of running `claude`, for the self-test.
pub fn open_replay(controller: &(impl AsWorkspace + ?Sized)) -> Option<Rc<AgentTab>> {
    let controller = &controller.as_workspace();
    let state = crate::host::state();
    let tab = super::tab_probe::open_replay(controller, &state)?;
    state.agent_tabs.tabs.borrow_mut().push(tab.clone());
    changed(&state, controller);
    Some(tab)
}
