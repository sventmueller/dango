//! What an agent showed of the prompts handed to it (E474): handing one over only fills the agent's input, so a prompt
//! counts as taken once the agent says so in its path's own way.

use std::collections::VecDeque;

/// Where a prompt stands that was handed to an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acceptance {
    /// The agent has shown nothing of it yet.
    Open,
    Taken,
    /// The agent refused it, which the thread shows.
    Refused,
    /// No sign of it will come, so whether the agent took it stays unknown.
    Unclear,
    /// The agent provably did not take it, and the session sends it no more, so it may go again.
    Absent,
}

/// That nobody can tell whether the agent took a prompt, so the user decides whether it goes again (E474).
pub fn unclear_words() -> &'static str {
    splat_i18n::t(
        "Ob der Agent die Nachricht annahm, ist unklar. Sieh im Verlauf nach, bevor du sie noch einmal sendest.",
    )
}

/// How many prompts a session remembers.
const REMEMBERED: usize = 256;

/// The prompts a session handed to its agent, by their keys.
#[derive(Debug, Default)]
pub struct Prompts {
    known: VecDeque<(String, Acceptance)>,
    newest: Option<String>,
}

impl Prompts {
    /// Notes that the prompt `key` goes to the agent now; one that went before and comes again is open again.
    pub fn hand(&mut self, key: &str) {
        self.known.retain(|(known, _)| known != key);
        if self.known.len() >= REMEMBERED {
            self.known.pop_front();
        }
        self.known.push_back((key.to_owned(), Acceptance::Open));
        self.newest = Some(key.to_owned());
    }

    /// Settles the prompt `key` as `found`, unless an earlier sign settled it; whether it changed.
    pub fn settle(&mut self, key: &str, found: Acceptance) -> bool {
        match self.known.iter_mut().find(|(known, _)| known == key) {
            Some((_, at @ Acceptance::Open)) => {
                *at = found;
                found != Acceptance::Open
            }
            _ => false,
        }
    }

    /// The key of the prompt handed over last.
    pub fn newest(&self) -> Option<&str> {
        self.newest.as_deref()
    }

    /// Whether the session remembers the prompt `key`.
    pub fn knows(&self, key: &str) -> bool {
        self.known.iter().any(|(known, _)| known == key)
    }

    /// Where the prompt `key` stands; one the session does not remember showed nothing.
    pub fn get(&self, key: &str) -> Acceptance {
        (self.known.iter())
            .find(|(known, _)| known == key)
            .map_or(Acceptance::Open, |(_, at)| *at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_sign_of_a_prompt_settles_it_until_it_goes_again() {
        let mut prompts = Prompts::default();
        prompts.hand("a");
        prompts.hand("b");
        assert_eq!(prompts.newest(), Some("b"));
        assert!(prompts.settle("a", Acceptance::Taken));
        assert!(
            !prompts.settle("a", Acceptance::Unclear),
            "a late timeout changes nothing"
        );
        assert_eq!(prompts.get("a"), Acceptance::Taken);
        assert_eq!(prompts.get("b"), Acceptance::Open);
        assert_eq!(prompts.get("other"), Acceptance::Open);
        assert!(prompts.knows("a") && !prompts.knows("other"));
        assert!(!prompts.settle("other", Acceptance::Taken));
        prompts.hand("a");
        assert_eq!(prompts.get("a"), Acceptance::Open);
    }
}
