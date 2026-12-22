//! The self-test's one way into remote workspaces: the sheets they ask with, the stand-ins they make and the steps of
//! the server on a host, without a look at the views behind them.

use std::rc::Rc;

pub use crate::remote::ServerStep;
use crate::{Remote, Remotes};

/// Answers the question of ssh a sheet asks now with `text`, as typing it and the first button would, or cancels with
/// `None`; its heading, if one asked.
pub fn answer_shown(remotes: &Remotes, text: Option<&str>) -> Option<String> {
    remotes.answer_shown(text)
}

/// Fills the sheet that asks for a machine with `values` for host, port, user, password and folder and presses its first
/// button, or with `None` its second; whether one asked.
pub fn fill_shown(remotes: &Remotes, values: Option<&[&str]>) -> bool {
    remotes.fill_shown(values)
}

/// The programs `remote` stands in for there, sorted.
pub fn stand_ins(remote: &Remote) -> Vec<String> {
    remote.stand_ins()
}

/// Runs `step` of the server on `remote`'s host.
pub fn server_step(remote: &Rc<Remote>, step: ServerStep) {
    remote.server_step(step);
}

/// Whether the user declined a server on `remote`'s host.
pub fn server_declined(remote: &Remote) -> bool {
    remote.server_declined()
}
