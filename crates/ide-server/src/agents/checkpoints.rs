//! The checkpoints each session took before its prompts (I6), as the signals of its feed tell them, so the iPhone can
//! list, diff and restore them while no client keeps them.

use ide_git::Checkpoint;
use ide_session::{SessionId, Signal};

use super::Book;

/// Notes the checkpoints `signals` of `session` report: one taken before a prompt, then the same with its turn's end.
pub(super) fn heard(book: &mut Book, session: SessionId, signals: &[Signal]) {
    let kept = book.checkpoints.entry(session).or_default();
    note(kept, signals);
}

fn note(kept: &mut Vec<Checkpoint>, signals: &[Signal]) {
    for signal in signals {
        match signal {
            Signal::Delivered {
                checkpoint: Some(taken),
                ..
            } => {
                kept.retain(|known| known.number != taken.number);
                kept.push(taken.clone());
            }
            Signal::CheckpointFinished { started, finished, .. } => {
                for known in kept.iter_mut().filter(|known| known.commit == *started) {
                    *known = finished.clone();
                }
            }
            _ => {}
        }
    }
}

/// `kept` newest first.
pub(super) fn newest_first(kept: Option<&Vec<Checkpoint>>) -> Vec<Checkpoint> {
    let mut all = kept.cloned().unwrap_or_default();
    all.sort_by_key(|checkpoint| std::cmp::Reverse(checkpoint.number));
    all
}

#[cfg(test)]
mod tests {
    use ide_session::TurnId;
    use serde_json::json;

    use super::*;

    fn checkpoint(number: u64, commit: &str, finished: bool) -> Checkpoint {
        serde_json::from_value(json!({
            "thread": "thread-1",
            "number": number,
            "commit": commit,
            "label": format!("prompt {number}"),
            "created": { "secs_since_epoch": 0, "nanos_since_epoch": 0 },
            "kind": "turn",
            "finished": finished,
            "base": null,
        }))
        .expect("a checkpoint")
    }

    fn turn(number: u64) -> TurnId {
        serde_json::from_value(json!(number)).expect("a turn")
    }

    #[test]
    fn a_checkpoint_taken_before_a_prompt_is_kept_and_takes_its_turn_s_end() {
        let first = checkpoint(1, &"a".repeat(40), false);
        let second = checkpoint(2, &"b".repeat(40), false);
        let mut kept = Vec::new();
        note(
            &mut kept,
            &[
                Signal::Delivered {
                    turn: turn(1),
                    sent: Ok(None),
                    checkpoint: Some(first.clone()),
                },
                Signal::Delivered {
                    turn: turn(2),
                    sent: Ok(None),
                    checkpoint: Some(second.clone()),
                },
            ],
        );
        let finished = checkpoint(1, &"c".repeat(40), true);
        note(
            &mut kept,
            &[Signal::CheckpointFinished {
                turn: turn(1),
                started: first.commit.clone(),
                finished: finished.clone(),
            }],
        );
        assert_eq!(newest_first(Some(&kept)), vec![second, finished]);
        assert!(newest_first(None).is_empty());
    }
}
