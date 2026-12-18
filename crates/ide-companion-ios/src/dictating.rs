//! The dictation into a thread's input field (E247) as far as it needs no iPhone: which thread it belongs to, how far
//! it is, and what the send button makes of it.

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
pub(crate) struct Dictation<R> {
    pub(crate) session: String,
    #[cfg_attr(
        not(target_os = "ios"),
        expect(dead_code, reason = "the voice that reads it builds for iOS only")
    )]
    pub(crate) key: String,
    pub(crate) stage: Stage,
    #[cfg_attr(
        not(target_os = "ios"),
        expect(dead_code, reason = "the voice that reads it builds for iOS only")
    )]
    pub(crate) recording: Option<R>,
    /// The text goes out as soon as it arrives.
    pub(crate) send: bool,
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

/// The send button of thread `session` was tapped while `running` dictates.
pub(crate) fn send<R>(running: &mut Option<Dictation<R>>, session: &str) -> Tap {
    let Some(dictation) = running.as_mut().filter(|d| d.session == session) else {
        return Tap::Typed;
    };
    match dictation.stage {
        Stage::Connecting => Tap::Drop,
        Stage::Listening => Tap::Finish,
        Stage::Thinking => {
            dictation.send = true;
            Tap::Waits
        }
    }
}

/// The thread of session `old` goes on under the id `new`, and so does its dictation, running or `failed` with why.
pub(crate) fn rebind<R>(
    running: &mut Option<Dictation<R>>,
    failed: &mut Option<(String, String)>,
    old: &str,
    new: &str,
) {
    let running = running.as_mut().map(|dictation| &mut dictation.session);
    let failed = failed.as_mut().map(|(session, _)| session);
    for session in running.into_iter().chain(failed).filter(|session| *session == old) {
        new.clone_into(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(stage: Stage) -> Option<Dictation<()>> {
        Some(Dictation {
            session: "old".into(),
            key: String::new(),
            stage,
            recording: Some(()),
            send: false,
        })
    }

    #[test]
    fn the_send_button_still_ends_a_dictation_whose_thread_got_a_new_id() {
        let mut dictation = running(Stage::Listening);
        rebind(&mut dictation, &mut None, "old", "new");
        assert_eq!(send(&mut dictation, "new"), Tap::Finish);
        assert_eq!(send(&mut dictation, "old"), Tap::Typed);
    }

    #[test]
    fn the_failure_of_a_dictation_stays_with_its_thread() {
        let mut failed = Some(("old".to_owned(), "why".to_owned()));
        rebind(&mut None::<Dictation<()>>, &mut failed, "other", "new");
        assert_eq!(failed.as_ref().unwrap().0, "old", "another thread's");
        rebind(&mut None::<Dictation<()>>, &mut failed, "old", "new");
        assert_eq!(failed.unwrap().0, "new");
    }

    #[test]
    fn the_send_button_follows_how_far_the_dictation_is() {
        assert_eq!(send(&mut None::<Dictation<()>>, "old"), Tap::Typed);
        assert_eq!(send(&mut running(Stage::Connecting), "old"), Tap::Drop);
        let mut written = running(Stage::Thinking);
        assert_eq!(send(&mut written, "old"), Tap::Waits);
        assert!(written.unwrap().send, "the text goes out as it arrives");
    }
}
