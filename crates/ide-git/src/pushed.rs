//! What a push did with each ref.

/// One ref of a push, from `git push --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushedRef {
    pub flag: PushFlag,
    /// The local ref.
    pub(crate) from: String,
    /// The remote ref.
    pub to: String,
    /// git's summary, such as `[new branch]` or `[rejected] (fetch first)`.
    pub(crate) summary: String,
}

/// What a push did with a ref.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushFlag {
    FastForward,
    Forced,
    Deleted,
    /// Created.
    New,
    /// Rejected, or the remote failed to update it.
    Rejected,
    UpToDate,
}
