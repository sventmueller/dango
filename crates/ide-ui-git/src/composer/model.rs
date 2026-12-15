//! Whether a commit may start, decided without AppKit.

/// Why a commit does not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The message is empty and the commit does not amend, which would keep the last one's.
    NoMessage,
    /// Nothing is staged and the commit does not amend.
    NothingStaged,
}

/// Why a commit with `message`, amending or not, with or without staged changes, does not start; `None` when it does.
pub(crate) fn refusal(message: &str, amend: bool, staged: bool) -> Option<Refusal> {
    if amend {
        None
    } else if message.trim().is_empty() {
        Some(Refusal::NoMessage)
    } else if !staged {
        Some(Refusal::NothingStaged)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_needs_a_message_and_staged_changes() {
        assert_eq!(refusal("Fix it", false, true), None);
        assert_eq!(refusal("  \n", false, true), Some(Refusal::NoMessage));
        assert_eq!(refusal("Fix it", false, false), Some(Refusal::NothingStaged));
    }

    #[test]
    fn a_missing_message_is_named_before_missing_changes() {
        assert_eq!(refusal("", false, false), Some(Refusal::NoMessage));
    }

    #[test]
    fn amending_needs_neither_a_message_nor_staged_changes() {
        assert_eq!(refusal("", true, false), None);
        assert_eq!(refusal("New words", true, false), None);
    }
}
