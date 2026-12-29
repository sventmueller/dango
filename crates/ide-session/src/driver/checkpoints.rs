//! The checkpoint before each prompt and the end recorded after its turn (I6, E34): the prompt waits for it, the
//! signals hand it on, and an order's turn fails without one.

use std::sync::Arc;

use super::{Driver, Prompt};
use crate::checkpoint::Checkpointer;
use crate::feed::Signal;
use crate::id::TurnId;
use crate::inbox::Inbox;
use crate::inbox::Report;
use crate::turn::Outcome;

/// How long a checkpoint's label of the user's message gets, in characters.
const LABEL: usize = 80;

/// The label of the checkpoint before the user's message `text`, as the AI tab names it: its first line that is not
/// blank, cut to `LABEL` characters, with an ellipsis when it is cut or more lines follow.
pub(super) fn label(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
    let mut out: String = line.chars().take(LABEL).collect();
    if line.chars().count() > LABEL || text.trim().lines().count() > 1 {
        out.push('…');
    }
    out
}

/// The first line of `text`, cut to `most` characters, as a checkpoint's label.
fn first_line(text: &str, most: usize) -> String {
    let line = text.lines().next().unwrap_or_default();
    line.chars().take(most).collect()
}

/// The checkpoints of the session's folder; none without git, or once the folder is trusted no more.
pub(super) struct Checkpoints {
    checkpointer: Option<Checkpointer>,
    /// Hears of each checkpoint.
    inbox: Arc<Inbox>,
}

impl Checkpoints {
    pub(super) fn new(checkpointer: Option<Checkpointer>, inbox: Arc<Inbox>) -> Checkpoints {
        Checkpoints { checkpointer, inbox }
    }

    /// Takes the checkpoint before `prompt` of `turn`, with the unsaved editor contents it carries; false where none
    /// are taken. `for_user` labels it as an AI tab names the user's message.
    fn take_before(&self, turn: TurnId, prompt: &mut Prompt, for_user: bool) -> bool {
        let Some(checkpointer) = &self.checkpointer else {
            return false;
        };
        let text = &prompt.message.text;
        let label = if for_user { label(text) } else { first_line(text, LABEL) };
        let buffers = std::mem::take(&mut prompt.buffers);
        checkpointer.create(turn, label, buffers, self.inbox.clone());
        true
    }

    /// Records the end of `turn` in the checkpoint taken before it.
    pub(super) fn finish(&self, turn: TurnId, checkpoint: Option<&ide_git::Checkpoint>) {
        if let (Some(checkpoint), Some(checkpointer)) = (checkpoint, &self.checkpointer) {
            checkpointer.finish(turn, checkpoint.clone(), self.inbox.clone());
        }
    }

    pub(super) fn are_taken(&self) -> bool {
        self.checkpointer.is_some()
    }

    /// Takes no more of them.
    pub(super) fn give_up(&mut self) {
        self.checkpointer = None;
    }
}

impl Driver {
    /// Takes the checkpoint before `prompt` of `turn`, which goes out once it is there; the prompt back where no
    /// checkpoints are taken.
    pub(super) fn checkpoint(&mut self, turn: TurnId, mut prompt: Prompt) -> Option<Prompt> {
        if !self.checkpoints.take_before(turn, &mut prompt, self.for_user()) {
            return Some(prompt);
        }
        self.running.begin_checkpointing(turn, prompt);
        None
    }

    pub(super) fn checkpoint_report(&mut self, report: Report, signals: &mut Vec<Signal>) {
        match report {
            Report::Taken { turn, result } => self.checkpointed(turn, result, signals),
            Report::FinishFailed { turn, message } => signals.push(Signal::CheckpointFailed { turn, message }),
            Report::Finished {
                turn,
                started,
                finished,
            } => signals.push(Signal::CheckpointFinished {
                turn,
                started,
                finished,
            }),
        }
    }

    fn checkpointed(&mut self, turn: TurnId, result: ide_git::Result<ide_git::Checkpoint>, signals: &mut Vec<Signal>) {
        let Some(prompt) = self.running.take_checkpointed(turn) else {
            // The prompt was stopped or withdrawn meanwhile, so what changes from now on is the user's, unless the next
            // turn already runs.
            if let Ok(checkpoint) = &result
                && self.running.is_idle()
            {
                self.checkpoints.finish(turn, Some(checkpoint));
            }
            return;
        };
        match result {
            Ok(checkpoint) => {
                self.running.keep_checkpoint(checkpoint);
                self.deliver(prompt, signals);
            }
            Err(error) if !self.for_user() => {
                let why = format!("no checkpoint before the prompt: {error}");
                self.end_turn(Outcome::Failed(why), signals);
            }
            Err(error) => {
                signals.push(Signal::CheckpointFailed {
                    turn,
                    message: error.to_string(),
                });
                self.deliver(prompt, signals);
            }
        }
    }
}
