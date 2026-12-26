//! What the self-test does with the iPhone companion: it carries out the iPhone's commands here.

use std::rc::Rc;

use ide_companion::Action;

use crate::State;
use crate::answer::Answer;

/// Carries out `action` as if this Mac's iPhone with ids starting `prefix` had sent it, and gives the answers.
pub fn carry_out_here(cx: &Rc<State>, prefix: &str, action: &Action) -> Vec<String> {
    crate::commands::execute(cx, prefix, action, Vec::new(), Answer::new(cx, "selftest"));
    crate::answering::take_heard()
}
