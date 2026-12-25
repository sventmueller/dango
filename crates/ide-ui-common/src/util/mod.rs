//! Helpers every UI crate shares: AppKit shorthands, guards, the main thread's lanes, layout and threads.

mod appkit;
mod flipped;
mod guard;
mod layout;
pub mod live;
mod modal;
mod own_symbol;
pub mod stall;
mod thread;
mod undo;

pub use crate::observe::{Observation, observe, observe_window_visibility, post};
pub use appkit::{
    acknowledge, borderless_button, context_menu, four_colours, hide_from_voiceover, item, label, ns, section_label,
    separator, set_action, set_double_action, set_label, set_outline_source, set_shortcut, set_table_source,
    set_target, set_title_element, size_symbol, submenu, symbol, symbol_at, symbol_button, tagged, tinted,
};
pub use flipped::flipped;
pub(crate) use guard::UndoGroupGuard;
pub use guard::{FlagGuard, OnDrop, with_editing};
pub use ide_core::main_thread::{after_frame, after_tracking, guarded, main_after, main_on_run_loop, main_soon};
pub use layout::{
    activate, auto_layout, center_in, center_y, fixed_size, framed_field, pin_edges, pin_inset, pin_sides,
};
pub use modal::{later_in_modal_too, main_in_modal_too};
pub use own_symbol::{FACTORY_SYMBOL, GIT_SYMBOL, is_own_symbol, own_symbol_in};
pub use thread::{Joined, spawn, spawn_joined, spawn_with};
pub use undo::undo_step;

/// Whether `window` can show its contents. AppKit counts the tabs behind the selected tab as visible.
pub fn window_in_front(window: &objc2_app_kit::NSWindow) -> bool {
    window.isVisible()
        && !window.isMiniaturized()
        && window
            .tabGroup()
            .and_then(|group| group.selectedWindow())
            .is_none_or(|selected| std::ptr::eq(&*selected, window))
}
