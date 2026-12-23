//! The checkpoints each session took before its prompts (I6), as the signals of its feed tell them, so the iPhone can
//! list, diff and restore them while no client keeps them.

use std::collections::HashSet;
use std::time::Duration;

use ide_git::Checkpoint;
use ide_session::{Driver, SessionId, Signal, SubscriberId, TurnId};

use super::Book;
use super::sessions::Session;

/// How long the checkpoints of an ended session may take their turns' ends in before they no longer count as work.
const FINISHING: Duration = Duration::from_secs(60);

/// An ended session whose checkpoints still take the ends of its turns in.
pub(super) struct Closing {
    driver: Driver,
    keeper: SubscriberId,
    finishing: HashSet<TurnId>,
}

impl Closing {
    /// What the session is called.
    pub(super) fn name(&self) -> String {
        crate::naming::name_of(self.driver.thread())
    }

    /// Takes in what its workers reported; whether one still runs.
    fn goes_on(&mut self) -> bool {
        self.driver.flush();
        if let Some(batch) = self.driver.take(self.keeper) {
            note_finishing(&mut self.finishing, &batch.signals);
        }
        !self.finishing.is_empty()
    }
}

/// Lets go of `driver`, which ended `session`, once its checkpoints took the ends of its turns in, also that of the
/// turn its end cut off.
pub(super) fn close(book: &mut Book, session: SessionId, driver: Driver) {
    let running = book.sessions.get_mut(session).and_then(Session::running_mut);
    let kept = running.and_then(|running| Some((running.keeper?, std::mem::take(&mut running.finishing))));
    let closing = kept.and_then(|(keeper, finishing)| {
        let mut closing = Closing {
            driver,
            keeper,
            finishing,
        };
        closing.goes_on().then_some(closing)
    });
    let Some(closing) = closing else {
        book.sessions.remove(session);
        return;
    };
    book.sessions.close(session, closing);
    let jobs = book.jobs.clone();
    ide_core::timer::after(FINISHING, move || {
        jobs.send_of(session, Box::new(move |book| give_up(book, session)));
    });
}

/// Takes in that a worker of `session` reported, where it ended already.
pub(super) fn closes(book: &mut Book, session: SessionId) {
    if (book.sessions.closing_mut(session)).is_some_and(|closing| !closing.goes_on()) {
        book.sessions.remove(session);
    }
}

fn give_up(book: &mut Book, session: SessionId) {
    if book.sessions.closing_mut(session).is_some() {
        book.sessions.remove(session);
        ide_core::diag::report("server", "a checkpoint of an ended session did not finish in time");
    }
}

/// Notes the checkpoints `signals` of `session` report: one taken before a prompt, then the same with its turn's end.
pub(super) fn heard(book: &mut Book, session: SessionId, signals: &[Signal]) {
    let Some(record) = book.sessions.get_mut(session) else {
        return;
    };
    note(&mut record.checkpoints, signals);
    if let Some(running) = record.running_mut() {
        note_finishing(&mut running.finishing, signals);
    }
}

/// Keeps in `finishing` the turns that ended while their checkpoint still takes their end in.
fn note_finishing(finishing: &mut HashSet<TurnId>, signals: &[Signal]) {
    for signal in signals {
        match signal {
            Signal::TurnEnded(end) if end.checkpoint.is_some() => {
                finishing.insert(end.turn);
            }
            Signal::CheckpointFinished { turn, .. } | Signal::CheckpointFailed { turn, .. } => {
                finishing.remove(turn);
            }
            _ => {}
        }
    }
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
pub(super) fn newest_first(kept: &[Checkpoint]) -> Vec<Checkpoint> {
    let mut all = kept.to_vec();
    all.sort_by_key(|checkpoint| std::cmp::Reverse(checkpoint.number));
    all
}

#[cfg(test)]
mod tests {
    use ide_core::testing::eventually;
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
        assert_eq!(newest_first(&kept), vec![second, finished]);
        assert!(newest_first(&[]).is_empty());
    }

    #[test]
    fn a_turn_s_checkpoint_is_under_way_until_it_took_the_end_or_failed() {
        let started = checkpoint(1, &"a".repeat(40), false);
        let ended = |number, checkpoint| {
            Signal::TurnEnded(ide_session::TurnEnd {
                turn: turn(number),
                outcome: ide_session::Outcome::Succeeded,
                checkpoint,
                running_work: 0,
            })
        };
        let mut finishing = HashSet::new();
        note_finishing(
            &mut finishing,
            &[
                ended(1, Some(started.clone())),
                ended(2, Some(started.clone())),
                ended(3, None),
            ],
        );
        assert_eq!(finishing.len(), 2, "a turn without a checkpoint has nothing to finish");
        note_finishing(
            &mut finishing,
            &[Signal::CheckpointFinished {
                turn: turn(1),
                started: started.commit.clone(),
                finished: started,
            }],
        );
        assert_eq!(finishing, HashSet::from([turn(2)]));
        let failed = Signal::CheckpointFailed {
            turn: turn(2),
            message: "git".into(),
        };
        note_finishing(&mut finishing, &[failed]);
        assert!(finishing.is_empty());
    }

    /// The sessions of `hub` that work.
    fn working(hub: &crate::Hub) -> Vec<String> {
        let (tell, heard) = std::sync::mpsc::channel();
        hub.agents().working(Box::new(move |names| {
            let _ = tell.send(names);
        }));
        heard.recv_timeout(WAIT).expect("an answer")
    }

    const WAIT: Duration = Duration::from_secs(30);

    /// A session in a repository in `dir` that works on a prompt, whose git stands still while the returned file lies
    /// there.
    fn with_a_turn(hub: &crate::Hub, dir: &std::path::Path) -> (u64, std::path::PathBuf) {
        let (bin, hold) = (dir.join("bin"), dir.join("hold"));
        std::fs::create_dir(&bin).expect("a folder for git");
        let script = format!(
            "#!/bin/sh\nwhile [ -e '{}' ]; do sleep 0.05; done\nPATH=/usr/bin:/bin exec git \"$@\"\n",
            hold.display()
        );
        let git = bin.join("git");
        std::fs::write(&git, script).expect("a git");
        std::fs::set_permissions(&git, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
        let work = dir.join("work");
        std::fs::create_dir(&work).expect("a folder");
        let made = (std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&work))
        .status();
        assert!(made.is_ok_and(|status| status.success()));
        let mut launch = crate::cloud::snapshot::tests::claude_stand_in(&work);
        launch.checkpoints = true;
        launch.env = vec![("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()))];
        let session = crate::cloud::snapshot::tests::start_launch(hub, &launch);
        let prompt = ide_session::Command::Send(ide_session::Prompt::new("go"));
        let _ = crate::sessions::command(hub.agents(), session, prompt);
        eventually(
            Duration::from_secs(30),
            "the prompt goes out after its checkpoint",
            || {
                let thread = crate::sessions::command(hub.agents(), session, ide_session::Command::Thread);
                matches!(thread, Some(ide_session::Reply::Thread(thread))
                if super::super::count_prints(&thread, "go") == 1)
            },
        );
        (session, hold)
    }

    fn end(hub: &crate::Hub, session: u64) {
        let (tell, ended) = std::sync::mpsc::channel();
        let answer = move |reply| {
            let _ = tell.send(reply);
        };
        hub.agents().end(session, Box::new(answer));
        assert_eq!(ended.recv_timeout(WAIT), Ok(Ok(())));
    }

    #[test]
    fn a_checkpoint_counts_as_work_after_its_session_ended_until_it_took_the_end() {
        let dir = ide_core::testing::Scratch::new("server-checkpoint-closing");
        let hub = crate::Hub::new("9.9.9", |_| {});
        let (session, hold) = with_a_turn(&hub, dir.path());
        std::fs::write(&hold, "").expect("held");
        end(&hub, session);
        assert_eq!(working(&hub).len(), 1, "its checkpoint takes the cut-off turn's end in");
        std::fs::remove_file(&hold).expect("let go");
        eventually(Duration::from_secs(30), "nothing works once it did", || {
            working(&hub).is_empty()
        });
    }

    #[test]
    fn a_checkpoint_that_hangs_after_its_session_ended_counts_no_longer_than_its_bound() {
        let dir = ide_core::testing::Scratch::new("server-checkpoint-hangs");
        let hub = crate::Hub::new("9.9.9", |_| {});
        let (session, hold) = with_a_turn(&hub, dir.path());
        std::fs::write(&hold, "").expect("held");
        end(&hub, session);
        assert_eq!(working(&hub).len(), 1);
        hub.agents().post(super::super::Queued::plain(
            super::super::Kind::Internal,
            Box::new(move |book| give_up(book, SessionId::new(session))),
        ));
        assert!(working(&hub).is_empty());
        std::fs::remove_file(&hold).expect("let go");
    }
}
