//! What the self-test reads from and does with the parts of `lib.rs`, kept out of its production code.

use super::State;

pub use super::tabs::{
    Seen, address, address_command, discard_now, discarded, edit_address, fill_login, inspect, press, proceed,
    read_front_page, restore, web_content_pids,
};

pub use super::agent::selftest_probe::{NAME_OF_THIS_MAC, click_in_agents_tab};
pub use super::web::open_popups_unasked;

/// Fills the fields of the panel that asks with `texts` and closes it with its first button; whether one was asking.
pub fn answer_asking(state: &State, texts: &[&str]) -> bool {
    state.dialogs.answer(texts)
}
