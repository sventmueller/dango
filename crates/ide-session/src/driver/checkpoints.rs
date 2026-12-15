//! The checkpoint before each prompt and the end recorded after its turn (I6, E34): the prompt waits for it, the
//! signals hand it on, and an order's turn fails without one.

use super::{Driver, Open, Phase, Prompt};
use crate::checkpoint::Report;
use crate::feed::Signal;
use crate::id::TurnId;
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

impl Driver {
    /// Takes the checkpoint before `prompt` of `turn`, which goes out once it is there; the prompt back where no
    /// checkpoints are taken.
    pub(super) fn checkpoint(&mut self, turn: TurnId, mut prompt: Prompt) -> Option<Prompt> {
        let Some(checkpointer) = self.checkpointer.clone() else {
            return Some(prompt);
        };
        let label = if self.for_user() {
            label(&prompt.message.text)
        } else {
            first_line(&prompt.message.text, LABEL)
        };
        let buffers = std::mem::take(&mut prompt.buffers);
        checkpointer.create(turn, label, buffers, self.inbox.clone());
        self.open = Some(Open::new(turn, Phase::Checkpointing(prompt)));
        None
    }

    /// Records the end of `open`'s turn in the checkpoint taken before it.
    pub(super) fn finish_checkpoint(&self, open: &Open) {
        if let (Some(checkpoint), Some(checkpointer)) = (&open.checkpoint, &self.checkpointer) {
            checkpointer.finish(open.turn, checkpoint.clone(), self.inbox.clone());
        }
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
        let prompt = match self.open.as_mut() {
            Some(open) if open.turn == turn && matches!(open.phase, Phase::Checkpointing(_)) => {
                match std::mem::replace(&mut open.phase, Phase::Running) {
                    Phase::Checkpointing(prompt) | Phase::Retrying(prompt) => prompt,
                    Phase::Running => return,
                }
            }
            _ => return,
        };
        match result {
            Ok(checkpoint) => {
                if let Some(open) = self.open.as_mut() {
                    open.checkpoint = Some(checkpoint);
                }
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
