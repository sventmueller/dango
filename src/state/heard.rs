//! What the self-test reads of the notifications the terminals' programs asked for.

/// The answers the terminals' programs got about their notifications, by view.
#[derive(Default)]
pub(crate) struct Answers(std::cell::RefCell<Vec<(u64, String)>>);

impl Answers {
    pub(crate) fn note(&self, view: u64, reply: &str) {
        self.0.borrow_mut().push((view, reply.to_string()));
    }

    pub(crate) fn of(&self, view: u64) -> Vec<String> {
        let answers = self.0.borrow();
        let of_view = answers.iter().filter(|(of, _)| *of == view);
        of_view.map(|(_, reply)| reply.clone()).collect()
    }
}

/// A notification a terminal's program asked for while the terminal was not in front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heard {
    pub(crate) view: u64,
    pub(crate) message: ide_ui_common::notify::Message,
    /// Whether it went to macOS, as it does while the terminal has allowance left; the tab's red dot shows it either way.
    pub(crate) posted: bool,
}
