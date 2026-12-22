//! The checkpoint before each prompt and its end after the turn (I6, E34), taken on worker threads; the result comes
//! back through the driver's inbox with the turn's id. Only with the feature `checkpoints` (phase 15 G5).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;
use ide_git::{Checkpoint, CheckpointThread, Checkpoints, CommitId, Git};

use crate::id::TurnId;
use crate::inbox::{Inbound, Inbox};

#[derive(Debug)]
pub(crate) enum Report {
    /// The checkpoint before the prompt of `turn` was taken, or not.
    Taken {
        turn: TurnId,
        /// The checkpoint, or why there is none.
        result: ide_git::Result<Checkpoint>,
    },
    /// Recording the end of `turn` in its checkpoint failed.
    FinishFailed { turn: TurnId, message: String },
    /// The end of `turn` is recorded in its checkpoint.
    Finished {
        turn: TurnId,
        /// The commit of the checkpoint taken before the turn.
        started: CommitId,
        /// The checkpoint with the end recorded.
        finished: Checkpoint,
    },
}

/// The checkpoints of one session's folder under one checkpoint thread, opened on first use.
#[derive(Clone)]
pub(crate) struct Checkpointer {
    git: Git,
    folder: PathBuf,
    thread: String,
    open: Arc<Mutex<Option<Checkpoints>>>,
}

impl Checkpointer {
    pub(crate) fn new(git: Git, folder: PathBuf, thread: String) -> Checkpointer {
        Checkpointer {
            git,
            folder,
            thread,
            open: Arc::new(Mutex::new(None)),
        }
    }

    fn with<R>(&self, f: impl FnOnce(&Checkpoints, &CheckpointThread) -> ide_git::Result<R>) -> ide_git::Result<R> {
        let thread = CheckpointThread::new(self.thread.clone())?;
        let mut open = self.open.lock_or_reset("checkpoints");
        let checkpoints = match open.take() {
            Some(checkpoints) => checkpoints,
            None => Checkpoints::open(&self.git, &self.folder)?,
        };
        f(open.insert(checkpoints), &thread)
    }

    /// Takes the checkpoint before the prompt of `turn`, with the unsaved `buffers`.
    pub(crate) fn create(&self, turn: TurnId, label: String, buffers: Vec<(PathBuf, Vec<u8>)>, inbox: Arc<Inbox>) {
        let this = self.clone();
        let reporting = inbox.clone();
        let spawned = std::thread::Builder::new()
            .name("session-checkpoint".into())
            .spawn(move || {
                let result = this.with(|c, thread| c.create(thread, &label, &buffers).map(|made| made.checkpoint));
                inbox.push(Inbound::Checkpoint(Report::Taken { turn, result }));
            });
        if let Err(error) = spawned {
            reporting.push(Inbound::Checkpoint(Report::Taken {
                turn,
                result: Err(error.into()),
            }));
        }
    }

    /// Records the state the turn `turn`, which `checkpoint` started, ended in.
    pub(crate) fn finish(&self, turn: TurnId, checkpoint: Checkpoint, inbox: Arc<Inbox>) {
        let this = self.clone();
        let reporting = inbox.clone();
        let spawned = std::thread::Builder::new()
            .name("session-checkpoint".into())
            .spawn(move || match this.with(|c, _| c.finish(&checkpoint)) {
                Ok(finished) => inbox.push(Inbound::Checkpoint(Report::Finished {
                    turn,
                    started: checkpoint.commit.clone(),
                    finished,
                })),
                Err(error) => inbox.push(Inbound::Checkpoint(Report::FinishFailed {
                    turn,
                    message: error.to_string(),
                })),
            });
        if let Err(error) = spawned {
            reporting.push(Inbound::Checkpoint(Report::FinishFailed {
                turn,
                message: error.to_string(),
            }));
        }
    }
}
