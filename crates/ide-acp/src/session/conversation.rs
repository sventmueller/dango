//! Which conversation the session holds with the agent: none, one the agent is still opening, or one that takes
//! prompts. What the agent sends for any other session stays out of the thread.

use std::collections::VecDeque;

use agent_client_protocol::v1::schema as acp;

/// How many sessions that are over stay known, so that what comes late for them is told from a stranger's.
const RETIRED: usize = 16;

#[derive(Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Closed,
    /// The agent opens it and may tell of it already, as it replays one it loads; a new one has no id yet.
    Opening(Option<acp::SessionId>),
    Open(acp::SessionId),
}

/// Whose session the agent names in an update or a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Whose {
    /// The conversation's.
    Ours,
    /// One this session is done with, such as the fork of an earlier question.
    Retired,
    Unknown,
}

/// The conversation and the sessions that came before it or beside it.
#[derive(Debug, Default)]
pub(super) struct Conversation {
    stage: Stage,
    retired: VecDeque<acp::SessionId>,
}

impl Conversation {
    /// The agent opens a conversation from now on, the one `id` names where it loads one; false while it opens one
    /// already.
    pub(super) fn begin(&mut self, id: Option<acp::SessionId>) -> bool {
        if self.is_opening() {
            return false;
        }
        self.close();
        if let Some(id) = &id {
            self.retired.retain(|retired| retired != id);
        }
        self.stage = Stage::Opening(id);
        true
    }

    /// The agent opened `id`, which takes prompts now.
    pub(super) fn opened(&mut self, id: acp::SessionId) {
        self.stage = Stage::Open(id);
    }

    /// The conversation is over or did not open.
    pub(super) fn close(&mut self) {
        if let Stage::Opening(Some(id)) | Stage::Open(id) = std::mem::take(&mut self.stage) {
            self.retire(id);
        }
    }

    /// Notes that `session` is over.
    pub(super) fn retire(&mut self, session: acp::SessionId) {
        if self.retired.len() >= RETIRED {
            self.retired.pop_front();
        }
        self.retired.push_back(session);
    }

    /// The conversation that takes prompts.
    pub(super) fn id(&self) -> Option<&acp::SessionId> {
        match &self.stage {
            Stage::Open(id) => Some(id),
            Stage::Closed | Stage::Opening(_) => None,
        }
    }

    pub(super) fn is_opening(&self) -> bool {
        matches!(self.stage, Stage::Opening(_))
    }

    /// Whose session `session` is. While a new conversation opens the agent may name it before its answer does, so
    /// any session not known otherwise counts as the conversation then.
    pub(super) fn whose(&self, session: &acp::SessionId) -> Whose {
        let ours = match &self.stage {
            Stage::Opening(Some(id)) | Stage::Open(id) => id == session,
            Stage::Opening(None) => !self.retired.contains(session),
            Stage::Closed => false,
        };
        match ours {
            true => Whose::Ours,
            false if self.retired.contains(session) => Whose::Retired,
            false => Whose::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> acp::SessionId {
        acp::SessionId::new(name.to_string())
    }

    #[test]
    fn a_conversation_being_loaded_is_ours_but_takes_no_prompt() {
        let mut conversation = Conversation::default();
        assert_eq!(conversation.whose(&id("s")), Whose::Unknown);
        assert!(conversation.begin(Some(id("s"))));
        assert!(!conversation.begin(None), "one opens at a time");
        assert_eq!(conversation.whose(&id("s")), Whose::Ours);
        assert_eq!(conversation.whose(&id("other")), Whose::Unknown);
        assert_eq!(conversation.id(), None);
        conversation.opened(id("s"));
        assert_eq!(conversation.id(), Some(&id("s")));
    }

    #[test]
    fn a_new_conversation_is_ours_before_its_id_is_known_unless_it_is_one_that_is_over() {
        let mut conversation = Conversation::default();
        conversation.begin(Some(id("old")));
        conversation.close();
        conversation.begin(None);
        assert_eq!(conversation.whose(&id("new")), Whose::Ours);
        assert_eq!(conversation.whose(&id("old")), Whose::Retired);
        conversation.opened(id("new"));
        assert_eq!(conversation.whose(&id("stranger")), Whose::Unknown);
    }

    #[test]
    fn one_opened_again_is_no_longer_retired() {
        let mut conversation = Conversation::default();
        conversation.opened(id("s"));
        assert!(conversation.begin(Some(id("s"))));
        assert_eq!(conversation.whose(&id("s")), Whose::Ours);
    }

    #[test]
    fn only_the_newest_retired_sessions_stay_known() {
        let mut conversation = Conversation::default();
        for n in 0..=RETIRED {
            conversation.retire(id(&format!("f{n}")));
        }
        assert_eq!(conversation.whose(&id("f0")), Whose::Unknown);
        assert_eq!(conversation.whose(&id("f1")), Whose::Retired);
    }
}
