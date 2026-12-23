//! The dictation into a thread's input field (E247) as far as it needs no iPhone: which thread it belongs to, how far
//! it is, what a tap on its button and on the send button make of it, and what becomes of its text.

use std::time::Duration;

/// A shorter press is a slip, not a dictation.
const SHORTEST: Duration = Duration::from_millis(300);
/// OpenAI refuses less than a tenth of a second as a corrupted file.
const FEWEST_SAMPLES: usize = SAMPLES_PER_SECOND / 10;
/// Five minutes of sound, well under the 25 MB the transcription takes.
pub(crate) const MOST_SAMPLES: usize = 5 * 60 * SAMPLES_PER_SECOND;
/// [`super::realtime::RATE_HZ`] as a count of samples.
const SAMPLES_PER_SECOND: usize = 24_000;
const _: () = assert!(SAMPLES_PER_SECOND as u64 == super::realtime::RATE_HZ);

/// How far a dictation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The microphone is being opened.
    Connecting,
    Listening,
    /// The recording is being transcribed.
    Thinking,
}

/// A dictation from the first tap on a thread's button until its text arrives, recorded by `R`.
struct Dictation<R> {
    session: String,
    key: String,
    stage: Stage,
    recording: Option<R>,
    /// The text goes out as soon as it arrives.
    send: bool,
}

/// What a recording that ended is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Worth {
    /// A slip of the finger, dropped without a word.
    Slip,
    /// The microphone picked nothing up.
    Nothing,
    Speech,
}

/// What a recording of `samples` samples that ran for `ran` is worth.
pub(crate) fn worth(ran: Duration, samples: usize) -> Worth {
    if ran < SHORTEST {
        Worth::Slip
    } else if samples < FEWEST_SAMPLES {
        Worth::Nothing
    } else {
        Worth::Speech
    }
}

/// What a tap on a thread's dictation button does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tapped {
    /// The recording ends and its text goes into the field.
    Finish,
    /// The dictation, which heard nothing yet, is dropped.
    Cancel,
    /// Nothing: the text is on its way, or another thread dictates.
    Ignored,
    /// The user reads why the thread's last dictation failed.
    Explain(String),
    /// A dictation begins.
    Begin,
}

/// What the send button of a thread does while the app dictates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tap {
    /// The thread has no dictation, so the button sends what is typed.
    Typed,
    /// The microphone heard nothing yet: the dictation is dropped and the button sends what is typed.
    Drop,
    /// The recording ends and its text goes out.
    Finish,
    /// The text goes out once it is there.
    Waits,
}

/// A dictated text on its way into the field of its thread.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Dictated {
    pub(crate) session: String,
    pub(crate) text: String,
    /// It goes out at once.
    pub(crate) send: bool,
}

/// What a thread's dictation button shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    Rest,
    Runs(Stage),
    Failed,
}

/// The one dictation of the app and the last one that failed, recorded by `R`.
pub(crate) struct Dictations<R> {
    running: Option<Dictation<R>>,
    /// The thread whose last dictation failed, and why.
    failed: Option<(String, String)>,
}

impl<R> Default for Dictations<R> {
    fn default() -> Self {
        Dictations {
            running: None,
            failed: None,
        }
    }
}

impl<R> Dictations<R> {
    pub(crate) fn runs(&self) -> bool {
        self.running.is_some()
    }

    pub(crate) fn standing(&self, session: &str) -> Standing {
        if let Some(running) = self.running.as_ref().filter(|d| d.session == session) {
            return Standing::Runs(running.stage);
        }
        match &self.failed {
            Some((failed, _)) if failed == session => Standing::Failed,
            _ => Standing::Rest,
        }
    }

    /// The button of thread `session` was tapped; a failure is explained once.
    pub(crate) fn tapped(&mut self, session: &str) -> Tapped {
        if let Some(running) = &self.running {
            return match running.stage {
                Stage::Listening if running.session == session => Tapped::Finish,
                Stage::Connecting if running.session == session => Tapped::Cancel,
                _ => Tapped::Ignored,
            };
        }
        match self.failed.take_if(|(failed, _)| failed == session) {
            Some((_, why)) => Tapped::Explain(why),
            None => Tapped::Begin,
        }
    }

    /// A dictation into thread `session` begins, transcribed with `key`.
    pub(crate) fn begin(&mut self, session: &str, key: String) {
        self.running = Some(Dictation {
            session: session.to_owned(),
            key,
            stage: Stage::Connecting,
            recording: None,
            send: false,
        });
    }

    /// The microphone is open.
    pub(crate) fn listens(&mut self, recording: R) {
        if let Some(running) = &mut self.running {
            running.recording = Some(recording);
            running.stage = Stage::Listening;
        }
    }

    pub(crate) fn recording(&self) -> Option<&R> {
        self.running.as_ref()?.recording.as_ref()
    }

    /// The send button of thread `session` was tapped.
    pub(crate) fn send(&mut self, session: &str) -> Tap {
        let Some(running) = self.running.as_mut().filter(|d| d.session == session) else {
            return Tap::Typed;
        };
        match running.stage {
            Stage::Connecting => Tap::Drop,
            Stage::Listening => Tap::Finish,
            Stage::Thinking => {
                running.send = true;
                Tap::Waits
            }
        }
    }

    /// The app gives the microphone up: what to do as a tap of the running dictation's own button would, and its
    /// thread.
    pub(crate) fn stopped(&self) -> Option<(String, Tapped)> {
        let running = self.running.as_ref()?;
        let tapped = match running.stage {
            Stage::Listening => Tapped::Finish,
            Stage::Connecting => Tapped::Cancel,
            Stage::Thinking => Tapped::Ignored,
        };
        Some((running.session.clone(), tapped))
    }

    /// The recording to end, whose text goes out when `send`; `None` where none runs.
    pub(crate) fn finish(&mut self, send: bool) -> Option<R> {
        let running = self.running.as_mut()?;
        running.send = send;
        running.recording.take()
    }

    /// The recording is being transcribed from now on; the key for it.
    pub(crate) fn thinks(&mut self) -> Option<String> {
        let running = self.running.as_mut()?;
        running.stage = Stage::Thinking;
        Some(running.key.clone())
    }

    /// Thread `session` went away, and its dictation with it; the recording to close.
    pub(crate) fn cancel(&mut self, session: &str) -> Option<R> {
        self.running.take_if(|d| d.session == session)?.recording
    }

    /// The dictation ended with `text`; where it goes, unless there is nothing to put in or to send.
    pub(crate) fn transcribed(&mut self, text: String) -> Option<Dictated> {
        let running = self.running.take()?;
        (!text.is_empty() || running.send).then_some(Dictated {
            session: running.session,
            text,
            send: running.send,
        })
    }

    /// The dictation failed because of `why`.
    pub(crate) fn fail(&mut self, why: &str) {
        if let Some(running) = self.running.take() {
            self.failed = Some((running.session, why.to_owned()));
        }
    }

    /// The thread of session `old` goes on under the id `new`, and so does its dictation, running or failed.
    pub(crate) fn rebind(&mut self, old: &str, new: &str) {
        let running = self.running.as_mut().map(|dictation| &mut dictation.session);
        let failed = self.failed.as_mut().map(|(session, _)| session);
        for session in running.into_iter().chain(failed).filter(|session| *session == old) {
            new.clone_into(session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(stage: Stage) -> Dictations<()> {
        let mut dictations = Dictations::default();
        dictations.begin("old", "sk".to_owned());
        if stage != Stage::Connecting {
            dictations.listens(());
        }
        if stage == Stage::Thinking {
            assert_eq!(dictations.finish(false), Some(()));
            assert_eq!(dictations.thinks().as_deref(), Some("sk"));
        }
        dictations
    }

    #[test]
    fn the_send_button_still_ends_a_dictation_whose_thread_got_a_new_id() {
        let mut dictations = running(Stage::Listening);
        dictations.rebind("old", "new");
        assert_eq!(dictations.send("new"), Tap::Finish);
        assert_eq!(dictations.send("old"), Tap::Typed);
    }

    #[test]
    fn the_failure_of_a_dictation_stays_with_its_thread() {
        let mut dictations = running(Stage::Listening);
        dictations.fail("why");
        dictations.rebind("other", "new");
        assert_eq!(dictations.standing("old"), Standing::Failed, "another thread's");
        dictations.rebind("old", "new");
        assert_eq!(dictations.standing("old"), Standing::Rest);
        assert_eq!(dictations.standing("new"), Standing::Failed);
        assert_eq!(dictations.tapped("other"), Tapped::Begin);
        assert_eq!(dictations.tapped("new"), Tapped::Explain("why".to_owned()));
        assert_eq!(dictations.tapped("new"), Tapped::Begin, "it was explained");
    }

    #[test]
    fn the_send_button_follows_how_far_the_dictation_is() {
        assert_eq!(Dictations::<()>::default().send("old"), Tap::Typed);
        assert_eq!(running(Stage::Connecting).send("old"), Tap::Drop);
        let mut written = running(Stage::Thinking);
        assert_eq!(written.send("old"), Tap::Waits);
        let dictated = written.transcribed("text".to_owned()).unwrap();
        assert!(dictated.send, "the text goes out as it arrives");
    }

    #[test]
    fn the_threads_own_button_ends_its_dictation_and_no_others() {
        assert_eq!(running(Stage::Listening).tapped("old"), Tapped::Finish);
        assert_eq!(running(Stage::Connecting).tapped("old"), Tapped::Cancel);
        assert_eq!(running(Stage::Thinking).tapped("old"), Tapped::Ignored);
        assert_eq!(running(Stage::Listening).tapped("other"), Tapped::Ignored);
    }

    #[test]
    fn the_app_leaving_the_front_keeps_what_was_said() {
        assert_eq!(Dictations::<()>::default().stopped(), None);
        let stopped = |stage| running(stage).stopped().unwrap().1;
        assert_eq!(stopped(Stage::Listening), Tapped::Finish);
        assert_eq!(stopped(Stage::Connecting), Tapped::Cancel);
        assert_eq!(stopped(Stage::Thinking), Tapped::Ignored);
    }

    #[test]
    fn an_empty_text_goes_nowhere_unless_the_field_is_to_be_sent() {
        assert_eq!(running(Stage::Thinking).transcribed(String::new()), None);
        let mut sending = running(Stage::Listening);
        assert_eq!(sending.finish(true), Some(()));
        assert_eq!(sending.finish(true), None, "a second tap finds nothing to end");
        assert!(sending.transcribed(String::new()).unwrap().send);
        assert!(!sending.runs());
    }

    #[test]
    fn a_thread_that_closed_takes_no_text() {
        let mut dictations = running(Stage::Listening);
        assert_eq!(dictations.cancel("other"), None);
        assert_eq!(dictations.cancel("old"), Some(()));
        assert_eq!(dictations.transcribed("late".to_owned()), None);
        dictations.fail("late");
        assert_eq!(dictations.standing("old"), Standing::Rest);
    }

    #[test]
    fn a_slip_is_no_dictation_and_silence_is_a_failure() {
        assert_eq!(worth(Duration::from_millis(200), 0), Worth::Slip);
        assert_eq!(worth(Duration::from_millis(400), FEWEST_SAMPLES - 1), Worth::Nothing);
        assert_eq!(worth(Duration::from_millis(400), FEWEST_SAMPLES), Worth::Speech);
    }
}
