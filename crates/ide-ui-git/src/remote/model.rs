//! What follows fetch, pull and push, decided without AppKit.

use ide_git::Error;

use crate::model::Task;

/// What follows a fetch, pull or push that is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// The server lacks credentials: ask whether to try again with this Mac's ssh agent (E212).
    AskAgent,
    /// A pull could not fast-forward: ask how to join the branches.
    AskMode,
    /// Show the result and read git again, or push after a pull a commit asked for.
    Done,
}

/// What follows `task` that ended with `result`.
pub(crate) fn next(task: Task, result: Option<&ide_git::Result<()>>) -> Next {
    match result {
        Some(Err(Error::NoCredentialsThere { .. })) => Next::AskAgent,
        Some(Err(Error::NotFastForward { .. })) if task == Task::Pull => Next::AskMode,
        _ => Next::Done,
    }
}

/// Whether the push a commit asked for follows a pull that ended with `result`.
pub(crate) fn push_follows(push_after_pull: bool, result: Option<&ide_git::Result<()>>) -> bool {
    push_after_pull && matches!(result, Some(Ok(())))
}

/// The remote a branch without an upstream is pushed to: `origin`, or else the first one.
pub(crate) fn push_remote<'a>(names: &[&'a str]) -> Option<&'a str> {
    names
        .iter()
        .find(|name| **name == "origin")
        .or_else(|| names.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(error: Error) -> Option<ide_git::Result<()>> {
        Some(Err(error))
    }

    #[test]
    fn missing_credentials_on_the_server_offer_the_agent_for_any_task() {
        for task in [Task::Fetch, Task::Pull, Task::Push] {
            let result = failed(Error::NoCredentialsThere { output: String::new() });
            assert_eq!(next(task, result.as_ref()), Next::AskAgent, "{task:?}");
        }
    }

    #[test]
    fn only_a_pull_that_cannot_fast_forward_asks_how_to_join() {
        let result = failed(Error::NotFastForward { output: String::new() });
        assert_eq!(next(Task::Pull, result.as_ref()), Next::AskMode);
        assert_eq!(next(Task::Push, result.as_ref()), Next::Done);
    }

    #[test]
    fn success_cancel_and_other_errors_are_done() {
        assert_eq!(next(Task::Pull, Some(&Ok(()))), Next::Done);
        assert_eq!(next(Task::Pull, failed(Error::Cancelled).as_ref()), Next::Done);
        assert_eq!(next(Task::Fetch, None), Next::Done);
    }

    #[test]
    fn the_push_a_commit_asked_for_follows_only_a_pull_that_worked() {
        assert!(push_follows(true, Some(&Ok(()))));
        assert!(!push_follows(false, Some(&Ok(()))));
        assert!(!push_follows(true, failed(Error::Cancelled).as_ref()));
        assert!(!push_follows(true, None));
    }

    #[test]
    fn a_push_without_upstream_prefers_origin_then_the_first_remote() {
        assert_eq!(push_remote(&["fork", "origin"]), Some("origin"));
        assert_eq!(push_remote(&["fork", "upstream"]), Some("fork"));
        assert_eq!(push_remote(&[]), None);
    }
}
