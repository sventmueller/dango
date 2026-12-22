//! What the self-test reads from and does with the parts of `lib.rs`, kept out of its production code.

#[expect(
    unused_imports,
    reason = "the parts moved here use only some of their module's names"
)]
use super::*;

pub use super::dialogs::answer_asking;

pub use super::tabs::{
    Seen, address, address_command, discard_now, discarded, edit_address, fill_login, inspect, press, proceed,
    read_front_page, restore, web_content_pids,
};

pub use super::web::open_popups_unasked;
