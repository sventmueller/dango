//! How far the session is between its start and its end, which decides what calls it takes.

/// A session opens once, also again after its agent was ended alone, and never comes back from its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Life {
    /// The agent has not opened the conversation, or not again since it was ended alone.
    #[default]
    Starting,
    Open,
    /// The agent is gone for good without anybody stopping the session.
    Ended,
    /// The session is being stopped.
    Stopping {
        /// Whether the agent is gone, before the stop or by it.
        gone: bool,
    },
}

impl Life {
    /// Whether the agent has yet to open the conversation.
    pub(super) fn is_starting(self) -> bool {
        matches!(self, Life::Starting)
    }

    pub(super) fn is_open(self) -> bool {
        matches!(self, Life::Open)
    }

    /// Whether the session ended on its own or is being stopped.
    pub(super) fn is_over(self) -> bool {
        match self {
            Life::Starting | Life::Open => false,
            Life::Ended | Life::Stopping { .. } => true,
        }
    }

    /// Whether the agent is gone for good.
    pub(super) fn is_gone(self) -> bool {
        match self {
            Life::Starting | Life::Open => false,
            Life::Ended => true,
            Life::Stopping { gone } => gone,
        }
    }

    pub(super) fn is_stopping(self) -> bool {
        matches!(self, Life::Stopping { .. })
    }

    /// The agent takes prompts; whether it opened the conversation just now.
    pub(super) fn open(&mut self) -> bool {
        let opens = self.is_starting();
        if opens {
            *self = Life::Open;
        }
        opens
    }

    /// The agent alone was ended; the next one opens the conversation again.
    pub(super) fn agent_ended(&mut self) {
        match self {
            Life::Starting | Life::Open => *self = Life::Starting,
            Life::Ended | Life::Stopping { .. } => {}
        }
    }

    /// The agent is gone for good.
    pub(super) fn end(&mut self) {
        *self = match self {
            Life::Starting | Life::Open | Life::Ended => Life::Ended,
            Life::Stopping { .. } => Life::Stopping { gone: true },
        };
    }

    /// The session is being stopped, also one that ended on its own; false where it is already.
    pub(super) fn stop(&mut self) -> bool {
        if self.is_stopping() {
            return false;
        }
        *self = Life::Stopping { gone: self.is_gone() };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_opens_once_and_again_only_after_its_agent_was_ended_alone() {
        let mut life = Life::default();
        assert!(life.is_starting() && !life.is_open());
        assert!(life.open() && !life.open());
        assert!(life.is_open());
        life.agent_ended();
        assert!(life.is_starting() && !life.is_over());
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
        assert!(!stopped.is_open() && !stopped.is_starting() && !stopped.is_gone());
        for mut over in [ended, stopped] {
            over.agent_ended();
            assert!(over.is_over() && !over.open(), "the end of its agent brings none back");
        }
    }

    #[test]
    fn an_end_and_a_stop_are_both_known_in_either_order() {
        let mut ended = Life::Open;
        ended.end();
        assert!(ended.stop(), "what the session still holds ends with the stop");
        let mut stopped = Life::Open;
        stopped.stop();
        stopped.end();
        assert_eq!(ended, Life::Stopping { gone: true });
        assert_eq!(stopped, ended);
    }
}
