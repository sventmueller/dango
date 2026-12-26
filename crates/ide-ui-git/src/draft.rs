//! The commit message a model writes, from the request to the user's first own change, decided without AppKit: one run
//! at a time, what a run that is over leaves in the field, and what the panel says about it.

use ide_core::explain::Explained;
use ide_git::RequestScan;
use ide_writer::{Answer, Ended, Failure, secrets};
use splat_i18n::{t, tf};

#[derive(Default)]
pub(crate) struct Draft {
    /// The checked request that went out last, and to whom.
    sent: Option<(String, String)>,
    /// The message the model wrote, until the user changes it.
    written: Option<String>,
    running: Option<Running>,
    /// Why the last attempt sent nothing, which the button says until the next one.
    blocked: Option<String>,
    /// The panel sets the text itself, which is no change of the user's.
    pub(crate) applying: bool,
}

/// A request on its way.
struct Running {
    id: u64,
    /// The message before, which undo brings back.
    before: String,
    cancel: ide_agent::Cancel,
    received: String,
}

/// What a run that is over leaves in the field.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    /// The model's message in place of `before`, as one step to undo.
    Written { before: String, text: String },
    /// The message before again, and why, unless the user stopped the run.
    Back { before: String, problem: Option<String> },
}

impl Draft {
    /// Starts the run `id`, which replaces the message `before`.
    pub(crate) fn begin(&mut self, id: u64, before: String) {
        self.blocked = None;
        self.running = Some(Running {
            id,
            before,
            cancel: ide_agent::Cancel::new(),
            received: String::new(),
        });
    }

    pub(crate) fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// How the run `id` is stopped, while it is the one that runs.
    pub(crate) fn cancel_of(&self, id: u64) -> Option<ide_agent::Cancel> {
        self.running.as_ref().filter(|r| r.id == id).map(|r| r.cancel.clone())
    }

    pub(crate) fn cancel(&self) {
        if let Some(running) = &self.running {
            running.cancel.cancel();
        }
    }

    /// Notes that nothing is sent, as `why` says.
    pub(crate) fn block(&mut self, why: String) {
        self.blocked = Some(why);
    }

    /// Notes that the checked `request` goes to the model named `to`.
    pub(crate) fn send(&mut self, request: String, to: String) {
        self.sent = Some((request, to));
    }

    /// Takes a piece of the answer of the run `id`; what came so far, unless that run is over.
    pub(crate) fn piece(&mut self, id: u64, piece: &str) -> Option<String> {
        let running = self.running.as_mut().filter(|r| r.id == id)?;
        running.received.push_str(piece);
        Some(running.received.clone())
    }

    /// Ends the run `id` with `result`; `None` when it is over already.
    pub(crate) fn finish(&mut self, id: u64, result: Result<Answer, Failure>) -> Option<Ending> {
        let Running { before, .. } = self.running.take_if(|r| r.id == id)?;
        let failed = |why: &str| tf("Die Commit-Nachricht ließ sich nicht erzeugen: {}", &[why]);
        let problem = match result {
            Ok(Answer { ended: Ended::Cut, .. }) => Some(failed(t("Die Antwort war zu lang und kam nicht ganz an."))),
            Ok(Answer {
                ended: Ended::Refused, ..
            }) => Some(failed(t("Das Modell hat die Anfrage abgelehnt."))),
            Ok(Answer {
                text,
                ended: Ended::Done,
            }) => match cleaned(&text) {
                text if !text.is_empty() => return Some(Ending::Written { before, text }),
                _ => Some(t("Das Modell hat keine Nachricht geschrieben.").to_string()),
            },
            Err(Failure::Cancelled) => None,
            Err(Failure::Failed(why)) if self.blocked.is_some() => Some(why),
            Err(Failure::Failed(why)) => Some(failed(&why)),
        };
        Some(Ending::Back { before, problem })
    }

    /// The field holds `text`, which the model wrote.
    pub(crate) fn note_written(&mut self, text: String) {
        self.written = Some(text);
    }

    pub(crate) fn is_written(&self) -> bool {
        self.written.is_some()
    }

    /// The text changed; whether that was the user's first own change of a message the model wrote.
    pub(crate) fn edited(&mut self) -> bool {
        !self.applying && self.written.take().is_some()
    }

    pub(crate) fn sent(&self) -> Option<&(String, String)> {
        self.sent.as_ref()
    }

    pub(crate) fn blocked(&self) -> Option<&String> {
        self.blocked.as_ref()
    }
}

/// Why nothing is sent after the check found `scan`; the checked request when it may go out.
pub(crate) fn checked(scan: Option<ide_git::Result<RequestScan>>) -> Result<ide_git::CheckedRequest, Explained> {
    Err(Explained(match scan {
        Some(Ok(RequestScan::Clean(checked))) if checked.files() > 0 => return Ok(checked),
        Some(Ok(RequestScan::Clean(_))) => {
            t("Es gibt keine Änderungen, aus denen eine Nachricht entstehen könnte.").to_string()
        }
        Some(Ok(RequestScan::NotInstalled)) => secrets::missing(),
        Some(Ok(RequestScan::Found(findings))) => secrets::found(&findings),
        Some(Err(error)) => secrets::failed(&error),
        None => t("Git ist unerwartet abgebrochen.").to_string(),
    }))
}

/// The message without the fences or quotes a model may wrap it in.
fn cleaned(text: &str) -> String {
    let mut text = text.trim();
    if let Some(inner) = text.strip_prefix("```") {
        let inner = inner.split_once('\n').map_or("", |(_, rest)| rest);
        text = inner.strip_suffix("```").unwrap_or(inner).trim();
    }
    for quote in ['"', '“', '„'] {
        if let Some(inner) = text.strip_prefix(quote)
            && let Some(inner) = inner.strip_suffix(['"', '”', '“'])
            && !inner.contains(['"', '”', '“'])
        {
            text = inner.trim();
        }
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(text: &str, ended: Ended) -> Result<Answer, Failure> {
        Ok(Answer {
            text: text.into(),
            ended,
        })
    }

    #[test]
    fn fences_and_quotes_around_a_message_go() {
        assert_eq!(cleaned("  Fix the parser\n\nBody.\n"), "Fix the parser\n\nBody.");
        assert_eq!(cleaned("```text\nFix it\n```"), "Fix it");
        assert_eq!(cleaned("```\nFix it\n```\n"), "Fix it");
        assert_eq!(cleaned("\"Fix it\""), "Fix it");
        assert_eq!(cleaned("\"Fix\" the \"thing\""), "\"Fix\" the \"thing\"");
    }

    #[test]
    fn a_run_shows_what_came_and_only_the_run_that_runs_counts() {
        let mut draft = Draft::default();
        draft.begin(1, "mine".into());
        assert_eq!(draft.piece(1, "Fix "), Some("Fix ".into()));
        assert_eq!(draft.piece(1, "it"), Some("Fix it".into()));
        assert_eq!(draft.piece(2, "late"), None);
        assert!(draft.finish(2, answer("late", Ended::Done)).is_none() && draft.is_running());
        assert_eq!(
            draft.finish(1, answer("Fix it\n", Ended::Done)),
            Some(Ending::Written {
                before: "mine".into(),
                text: "Fix it".into()
            })
        );
        assert!(!draft.is_running() && draft.finish(1, answer("again", Ended::Done)).is_none());
    }

    #[test]
    fn a_run_that_failed_brings_the_message_back_and_says_why_unless_the_user_stopped_it() {
        let ending = |blocked: Option<&str>, result| {
            let mut draft = Draft::default();
            draft.begin(1, "mine".into());
            if let Some(why) = blocked {
                draft.block(why.into());
            }
            match draft.finish(1, result) {
                Some(Ending::Back { before, problem }) if before == "mine" => problem,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(ending(None, Err(Failure::Cancelled)), None);
        assert_eq!(
            ending(None, answer(" ", Ended::Done)),
            Some(t("Das Modell hat keine Nachricht geschrieben.").into())
        );
        let refused = ending(None, answer("I can't help with that.", Ended::Refused)).unwrap();
        assert!(
            refused.contains(t("Das Modell hat die Anfrage abgelehnt.")),
            "{refused}"
        );
        let cut = ending(None, answer("Fix the", Ended::Cut)).unwrap();
        assert!(
            cut.contains(t("Die Antwort war zu lang und kam nicht ganz an.")),
            "{cut}"
        );
        assert_eq!(
            ending(Some("a secret"), Err(Failure::Failed("a secret".into()))),
            Some("a secret".into())
        );
        assert_eq!(
            ending(None, Err(Failure::Failed("offline".into()))),
            Some(tf("Die Commit-Nachricht ließ sich nicht erzeugen: {}", &["offline"]))
        );
    }

    #[test]
    fn the_note_that_ai_wrote_it_goes_with_the_users_first_change_not_the_panels() {
        let mut draft = Draft::default();
        draft.note_written("Fix it".into());
        draft.applying = true;
        assert!(!draft.edited() && draft.is_written());
        draft.applying = false;
        assert!(draft.edited() && !draft.is_written());
        assert!(!draft.edited());
    }

    #[test]
    fn a_new_run_forgets_why_the_last_one_sent_nothing() {
        let mut draft = Draft::default();
        draft.begin(1, String::new());
        draft.block("no gitleaks".into());
        assert!(draft.blocked().is_some());
        draft.begin(2, String::new());
        assert!(draft.blocked().is_none());
    }
}
