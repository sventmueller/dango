//! The review of a commit, a branch or the working tree: what `review/start` takes and answers.

use serde_json::{Value, json};

/// What a review looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewTarget {
    /// The working tree: staged, unstaged and untracked files.
    Uncommitted,
    /// The changes against this base branch.
    BaseBranch(String),
    /// The changes of one commit.
    Commit {
        /// The commit.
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

/// A review that has started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewStarted {
    /// The thread it runs in, this one for an inline review.
    pub thread_id: String,
    /// Its turn.
    pub turn_id: Option<String>,
}

pub(crate) fn review_started(result: Value) -> Result<ReviewStarted, crate::SessionError> {
    let thread_id = crate::protocol::text(&result, "reviewThreadId")
        .ok_or_else(|| crate::SessionError::Malformed("review/start has no reviewThreadId".into()))?;
    Ok(ReviewStarted {
        thread_id: thread_id.to_string(),
        turn_id: result
            .get("turn")
            .and_then(|t| crate::protocol::text(t, "id"))
            .map(str::to_string),
    })
}
