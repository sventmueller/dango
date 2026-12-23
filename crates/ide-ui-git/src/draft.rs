//! The commit message a model writes, from the request to the user's first own change, decided without AppKit: one run
//! at a time, what a run that is over leaves in the field, and what the panel says about it.

use ide_core::explain::Explained;
use ide_git::{Place, RequestFinding, RequestScan};
use splat_i18n::{t, tf};

/// The installation command the button names when gitleaks is missing.
pub const INSTALL_GITLEAKS: &str = "brew install gitleaks";

/// Why a request ends without a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    Cancelled,
    /// What went wrong, in the user's words.
    Failed(String),
}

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
    pub(crate) fn finish(&mut self, id: u64, result: Result<String, Failure>) -> Option<Ending> {
        let Running { before, .. } = self.running.take_if(|r| r.id == id)?;
        let problem = match result.map(|text| cleaned(&text)) {
            Ok(text) if !text.is_empty() => return Some(Ending::Written { before, text }),
            Ok(_) => Some(t("Das Modell hat keine Nachricht geschrieben.").to_string()),
            Err(Failure::Cancelled) => None,
            Err(Failure::Failed(why)) if self.blocked.is_some() => Some(why),
            Err(Failure::Failed(why)) => Some(tf("Die Commit-Nachricht ließ sich nicht erzeugen: {}", &[&why])),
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
        Some(Ok(RequestScan::NotInstalled)) => tf(
            "Nichts gesendet: Ohne gitleaks lässt sich der Text nicht auf Secrets prüfen. Installiere es mit „{}“.",
            &[INSTALL_GITLEAKS],
        ),
        Some(Ok(RequestScan::Found(findings))) => found(&findings),
        Some(Err(error)) => tf(
            "Nichts gesendet: Die Secrets-Prüfung ist fehlgeschlagen ({}). Prüf gitleaks oder installiere es neu mit „{}“.",
            &[&crate::text::problem(&error).message, INSTALL_GITLEAKS],
        ),
        None => t("Git ist unerwartet abgebrochen.").to_string(),
    }))
}

/// What the message says about possible secrets in the request: file and line of each, up to three.
fn found(findings: &[RequestFinding]) -> String {
    let places: Vec<String> = findings
        .iter()
        .take(3)
        .map(|f| match &f.place {
            Place::File { path, line } => format!("{}:{line}", path.display()),
            Place::Request { line } => tf("Zeile {} der Anfrage", &[&line.to_string()]),
        })
        .collect();
    let mut list = places.join(", ");
    if findings.len() > 3 {
        list.push_str(", …");
    }
    match findings.len() {
        1 => tf(
            "Nichts gesendet: Möglicherweise ein Secret in {} ({}).",
            &[&list, &findings[0].rule],
        ),
        _ => tf("Nichts gesendet: Möglicherweise Secrets in {}.", &[&list]),
    }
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

    #[test]
    fn fences_and_quotes_around_a_message_go() {
        assert_eq!(cleaned("  Fix the parser\n\nBody.\n"), "Fix the parser\n\nBody.");
        assert_eq!(cleaned("```text\nFix it\n```"), "Fix it");
        assert_eq!(cleaned("```\nFix it\n```\n"), "Fix it");
        assert_eq!(cleaned("\"Fix it\""), "Fix it");
        assert_eq!(cleaned("\"Fix\" the \"thing\""), "\"Fix\" the \"thing\"");
    }

    #[test]
    fn findings_name_file_and_line() {
        let finding = |place: Place| RequestFinding {
            rule: "aws-access-token".into(),
            description: String::new(),
            place,
        };
        let one = found(&[finding(Place::File {
            path: "config.env".into(),
            line: 3,
        })]);
        assert!(
            one.contains("config.env:3") && one.contains("aws-access-token"),
            "{one}"
        );
        let many = found(&[
            finding(Place::File {
                path: "a".into(),
                line: 1,
            }),
            finding(Place::Request { line: 7 }),
        ]);
        assert!(many.contains("a:1") && many.contains('7'), "{many}");
    }

    #[test]
    fn a_run_shows_what_came_and_only_the_run_that_runs_counts() {
        let mut draft = Draft::default();
        draft.begin(1, "mine".into());
        assert_eq!(draft.piece(1, "Fix "), Some("Fix ".into()));
        assert_eq!(draft.piece(1, "it"), Some("Fix it".into()));
        assert_eq!(draft.piece(2, "late"), None);
        assert!(draft.finish(2, Ok("late".into())).is_none() && draft.is_running());
        assert_eq!(
            draft.finish(1, Ok("Fix it\n".into())),
            Some(Ending::Written {
                before: "mine".into(),
                text: "Fix it".into()
            })
        );
        assert!(!draft.is_running() && draft.finish(1, Ok("again".into())).is_none());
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
            ending(None, Ok(" ".into())),
            Some(t("Das Modell hat keine Nachricht geschrieben.").into())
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
