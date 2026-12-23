//! Where the app-wide conversation stands and what its button does.

use super::dictating::{Stage, Standing};

/// Where the conversation stands, as the buttons show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Phase {
    /// No conversation.
    #[default]
    Idle,
    /// The connection or the sound is being set up.
    Connecting,
    /// The microphone is open for the user.
    Listening,
    /// The model works on an answer or a function runs.
    Thinking,
    /// The answer plays.
    Speaking,
    /// The conversation ended, shown for a moment.
    Ended,
    /// The conversation failed; the reason is kept for the user.
    Failed,
}

impl From<Stage> for Phase {
    fn from(stage: Stage) -> Phase {
        match stage {
            Stage::Connecting => Phase::Connecting,
            Stage::Listening => Phase::Listening,
            Stage::Thinking => Phase::Thinking,
        }
    }
}

impl From<Standing> for Phase {
    fn from(standing: Standing) -> Phase {
        match standing {
            Standing::Rest => Phase::Idle,
            Standing::Runs(stage) => stage.into(),
            Standing::Failed => Phase::Failed,
        }
    }
}

/// What a tap on the app-wide button does.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Tapped {
    /// The running conversation ends.
    End,
    /// The user reads why the last one failed.
    Explain(String),
    /// The user enters their key first.
    AskKey,
    /// Nothing, as a dictation holds the microphone.
    Ignored,
    /// A conversation begins with this key.
    Begin(String),
}

/// What the app-wide button shows, with the reason of the last failure.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    phase: Phase,
    reason: String,
}

impl Shown {
    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    /// Moves on to `phase`; an empty `reason` leaves the last one.
    pub(crate) fn show(&mut self, phase: Phase, reason: &str) {
        self.phase = phase;
        if !reason.is_empty() {
            reason.clone_into(&mut self.reason);
        }
    }

    /// What a tap does while a conversation is `running` and the app is `dictating`; `key` reads the user's key.
    pub(crate) fn tapped(&self, running: bool, dictating: bool, key: impl FnOnce() -> Option<String>) -> Tapped {
        if running {
            return Tapped::End;
        }
        if self.phase == Phase::Failed {
            return Tapped::Explain(self.reason.clone());
        }
        match key() {
            None => Tapped::AskKey,
            Some(_) if dictating => Tapped::Ignored,
            Some(key) => Tapped::Begin(key),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> Option<String> {
        Some("sk".to_owned())
    }

    #[test]
    fn the_button_ends_a_conversation_and_explains_a_failed_one_before_it_starts_another() {
        let mut shown = Shown::default();
        assert_eq!(shown.tapped(false, false, key), Tapped::Begin("sk".to_owned()));
        assert_eq!(shown.tapped(true, false, key), Tapped::End);
        shown.show(Phase::Failed, "why");
        assert_eq!(shown.tapped(false, false, || None), Tapped::Explain("why".to_owned()));
        shown.show(Phase::Idle, "");
        assert_eq!(shown.phase(), Phase::Idle);
        assert_eq!(shown.tapped(false, false, || None), Tapped::AskKey);
    }

    #[test]
    fn a_dictation_keeps_the_microphone() {
        assert_eq!(Shown::default().tapped(false, true, key), Tapped::Ignored);
        assert_eq!(
            Shown::default().tapped(true, true, key),
            Tapped::End,
            "ending is always possible"
        );
    }

    #[test]
    fn a_dictation_shows_how_far_it_is() {
        let shown = [Stage::Connecting, Stage::Listening, Stage::Thinking].map(Phase::from);
        assert_eq!(shown, [Phase::Connecting, Phase::Listening, Phase::Thinking]);
        assert_eq!(Phase::from(Standing::Rest), Phase::Idle);
        assert_eq!(Phase::from(Standing::Runs(Stage::Listening)), Phase::Listening);
        assert_eq!(Phase::from(Standing::Failed), Phase::Failed);
    }
}
