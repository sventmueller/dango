//! The review of a commit, a branch or the working tree: what `review/start` takes and answers.

use serde_json::{Value, json};

use crate::CodexError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewTarget {
    /// The working tree: staged, unstaged and untracked files.
    Uncommitted,
    /// The changes against this base branch.
    BaseBranch(String),
    /// The changes of one commit.
    Commit {
        sha: String,
        /// Its subject, for the display.
        title: Option<String>,
    },
    /// Free instructions.
    Custom(String),
}

impl ReviewTarget {
    pub(crate) fn json(&self) -> Value {
        match self {
            ReviewTarget::Uncommitted => json!({"type": "uncommittedChanges"}),
            ReviewTarget::BaseBranch(branch) => json!({"type": "baseBranch", "branch": branch}),
            ReviewTarget::Commit { sha, title } => json!({"type": "commit", "sha": sha, "title": title}),
            ReviewTarget::Custom(instructions) => json!({"type": "custom", "instructions": instructions}),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewStarted {
    /// The thread it runs in, this one for an inline review.
    pub thread_id: String,
    pub turn_id: Option<String>,
}

pub(crate) fn review_started(result: Value) -> Result<ReviewStarted, crate::SessionError> {
    let answer: crate::protocol::TurnAnswer = ide_agent_core::json::read(&result);
    let thread_id = answer
        .review_thread_id
        .ok_or_else(|| crate::SessionError::Own(CodexError::Malformed("review/start has no reviewThreadId".into())))?;
    Ok(ReviewStarted {
        thread_id,
        turn_id: answer.turn.id,
    })
}
