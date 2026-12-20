//! The signs by which an ACP agent shows that it took a prompt (E474): the protocol answers `session/prompt` only at the
//! turn's end, so the first update or permission request of the turn says so before.

use agent_client_protocol::v1::schema as acp;
use ide_agent_core::Acceptance;

use super::State;

impl State {
    /// Takes in that the agent works on the prompt handed over last, whose request only answers at the turn's end;
    /// whether that was not known yet.
    pub(super) fn works_on_prompt(&mut self) -> bool {
        let newest = self.prompts.newest().map(str::to_owned);
        newest.is_some_and(|key| self.prompts.settle(&key, Acceptance::Taken))
    }
}

/// Whether the agent sends `update` only for a prompt it works on.
pub(super) fn is_of_turn(update: &acp::SessionUpdate) -> bool {
    matches!(
        update,
        acp::SessionUpdate::AgentMessageChunk(_)
            | acp::SessionUpdate::AgentThoughtChunk(_)
            | acp::SessionUpdate::UserMessageChunk(_)
            | acp::SessionUpdate::ToolCall(_)
            | acp::SessionUpdate::ToolCallUpdate(_)
            | acp::SessionUpdate::Plan(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_update_of_the_turn_shows_that_the_agent_took_the_prompt() {
        let chunk = || acp::ContentChunk::new(acp::ContentBlock::from("hi"));
        assert!(is_of_turn(&acp::SessionUpdate::AgentMessageChunk(chunk())));
        assert!(
            is_of_turn(&acp::SessionUpdate::UserMessageChunk(chunk())),
            "the prompt's echo"
        );
        let commands = acp::AvailableCommandsUpdate::new(Vec::new());
        assert!(!is_of_turn(&acp::SessionUpdate::AvailableCommandsUpdate(commands)));
        let mode = acp::CurrentModeUpdate::new("plan");
        assert!(!is_of_turn(&acp::SessionUpdate::CurrentModeUpdate(mode)));
    }
}
