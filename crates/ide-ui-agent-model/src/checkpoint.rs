//! The checkpoint of the folder a tab works in, taken before a prompt (I6); only Dango takes them (phase 15 G5).

/// A checkpoint taken before a prompt.
#[cfg(feature = "checkpoints")]
pub type Checkpoint = ide_git::Checkpoint;

/// A checkpoint taken before a prompt, of which there are none without the feature.
#[cfg(not(feature = "checkpoints"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checkpoint {}
