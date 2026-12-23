//! How far the session is between its start and its end, which decides what calls it takes.

/// A session opens once, also again after its agent was ended alone, and never comes back from its end.
#[derive(Debug, Default)]
pub(super) struct Life {
    ready: bool,
    ended: bool,
    stopping: bool,
}

impl Life {
    /// Whether the agent opened the conversation, also where the session is over by now.
    pub(super) fn has_opened(&self) -> bool {
        self.ready
    }

    pub(super) fn is_open(&self) -> bool {
        self.ready && !self.is_over()
    }

    /// Whether the session ended on its own or is being stopped.
    pub(super) fn is_over(&self) -> bool {
        self.ended || self.stopping
    }

    /// Whether the session ended on its own.
    pub(super) fn has_ended(&self) -> bool {
        self.ended
    }

    pub(super) fn is_stopping(&self) -> bool {
        self.stopping
    }

    /// The agent takes prompts; whether it opened the conversation just now.
    pub(super) fn open(&mut self) -> bool {
        let opens = !self.ready && !self.is_over();
        self.ready |= opens;
        opens
    }

    /// The agent alone was ended; the next one opens the conversation again.
    pub(super) fn agent_ended(&mut self) {
        self.ready = false;
    }

    /// The agent is gone for good.
    pub(super) fn end(&mut self) {
        self.ended = true;
    }

    /// The session is being stopped; false where it is already.
    pub(super) fn stop(&mut self) -> bool {
        !std::mem::replace(&mut self.stopping, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_opens_once_and_again_only_after_its_agent_was_ended_alone() {
        let mut life = Life::default();
        assert!(!life.is_open());
        assert!(life.open() && !life.open());
        assert!(life.is_open());
        life.agent_ended();
        assert!(!life.is_open() && !life.is_over());
        assert!(life.open());
    }

    #[test]
    fn a_session_that_is_over_never_opens() {
        let mut ended = Life::default();
        ended.end();
        assert!(!ended.open() && ended.is_over() && !ended.is_stopping());
        let mut stopped = Life::default();
        stopped.open();
        assert!(stopped.stop() && !stopped.stop());
        assert!(stopped.has_opened() && !stopped.is_open() && !stopped.has_ended());
    }
}
