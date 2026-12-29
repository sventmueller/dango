//! What becomes of a new thread that did not open, or of a prompt whose tab was closed elsewhere: why, and what the user
//! may do with it, so that no prompt is lost.

use std::path::PathBuf;

use ide_companion::Action;
use ide_companion::outbox::{Entry, Hold, Note, UNCLEAR_TRIES};
use splat_i18n::{t, tf};

/// Why the new thread of `entry` was not opened, or its prompt not sent, at `now`, once that is known.
pub(crate) fn why_not(entry: &Entry, now: f64) -> Option<String> {
    match (&entry.note, entry.hold(now)) {
        (Some(Note::Closed(why)), _) => Some(why.clone()),
        (Some(Note::Refused(why)), _) => Some(tf("Abgelehnt: {}", &[why])),
        (_, Some(Hold::Expired)) => Some(t("Nicht gesendet: abgelaufen").to_owned()),
        (_, Some(Hold::ImageGone)) => Some(t("Nicht gesendet: Bild fehlt").to_owned()),
        (Some(Note::Unclear), None) if entry.unclear >= UNCLEAR_TRIES => Some(t("Unklar, ob angekommen").to_owned()),
        _ => None,
    }
}

/// The workspace and agent of the new thread of `entry`, or of the thread its prompt went to before its tab was
/// closed elsewhere; the agent is empty where it is not known.
pub(crate) fn place(entry: &Entry) -> Option<(&str, &str)> {
    match &entry.command.action {
        Action::NewThread { workspace, agent, .. } => Some((workspace, agent)),
        Action::Prompt { .. } if matches!(entry.note, Some(Note::Closed(_))) => {
            Some((entry.workspace.as_deref()?, entry.agent.as_deref().unwrap_or_default()))
        }
        _ => None,
    }
}

/// What the user may do with the prompt of a thread that did not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    /// It goes again under its id.
    Again,
    /// It becomes the draft of another new thread.
    Edit,
    Discard,
}

/// The choices for the prompt of `entry` at `now`, the preferred one last. One whose arrival is unclear goes again under
/// its id, as the server opens one tab per command; one whose agent is unknown cannot open another thread.
pub(crate) fn choices(entry: &Entry, now: f64) -> Vec<Choice> {
    if entry.note == Some(Note::Unclear) && entry.hold(now).is_none() {
        return vec![Choice::Again];
    }
    match place(entry) {
        Some((_, agent)) if !agent.is_empty() => vec![Choice::Discard, Choice::Edit],
        _ => vec![Choice::Discard],
    }
}

/// What the alert about `entry` is titled.
pub(crate) fn title(entry: &Entry) -> &'static str {
    match entry.command.action {
        Action::NewThread { .. } => t("Thread nicht geöffnet"),
        _ => t("Nicht gesendet"),
    }
}

/// The first message a new thread's dialog starts from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Draft {
    pub(crate) text: String,
    pub(crate) images: Vec<(PathBuf, Option<String>)>,
    /// The command in the outbox whose prompt this is, and its row; both stay until the new one is kept in its place.
    pub(crate) replaces: Option<(String, String)>,
}

impl Draft {
    /// The prompt of `entry` on row `row`, for a new thread on a server that `takes` images with it or not.
    pub(crate) fn of(entry: &Entry, row: &str, takes: bool) -> Draft {
        let (images, replaces) = entry.for_new_thread(takes);
        Draft {
            text: entry.text().to_owned(),
            images,
            replaces: replaces.then(|| (entry.command.id.clone(), row.to_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::outbox::HELD_FOR_MS;
    use ide_companion::{Command, jpegs};

    use super::*;

    fn entry(action: Action) -> Entry {
        let command = Command {
            id: "c-1".into(),
            sent: 0.0,
            action,
            spoken: false,
        };
        Entry::new(command, Vec::new())
    }

    fn new_thread(agent: &str) -> Entry {
        entry(Action::NewThread {
            workspace: "app".into(),
            agent: agent.into(),
            images: Vec::new(),
            prompt: Some("Fix it".into()),
        })
    }

    fn closed(agent: Option<&str>) -> Entry {
        Entry {
            note: Some(Note::Closed("gone".into())),
            workspace: Some("app".into()),
            agent: agent.map(str::to_owned),
            ..entry(Action::Prompt {
                session: "a-1".into(),
                text: "Go on".into(),
                images: Vec::new(),
            })
        }
    }

    #[test]
    fn a_waiting_thread_has_no_reason_until_it_is_refused_expires_or_stays_unclear() {
        let mut waiting = new_thread("claude");
        assert_eq!(why_not(&waiting, 1.0), None);
        waiting.note = Some(Note::Unclear);
        assert_eq!(why_not(&waiting, 1.0), None, "it is asked about again by itself");
        waiting.unclear = UNCLEAR_TRIES;
        assert_eq!(why_not(&waiting, 1.0).as_deref(), Some(t("Unklar, ob angekommen")));
        assert_eq!(
            why_not(&waiting, HELD_FOR_MS).as_deref(),
            Some(t("Nicht gesendet: abgelaufen"))
        );
        waiting.note = Some(Note::Refused("no agent".into()));
        assert_eq!(why_not(&waiting, 1.0), Some(tf("Abgelehnt: {}", &["no agent"])));
        assert_eq!(why_not(&closed(None), 1.0).as_deref(), Some("gone"));
    }

    #[test]
    fn an_unclear_thread_goes_again_only_under_its_id_while_it_can() {
        let mut unclear = new_thread("claude");
        unclear.note = Some(Note::Unclear);
        assert_eq!(choices(&unclear, 1.0), [Choice::Again]);
        assert_eq!(
            choices(&unclear, HELD_FOR_MS),
            [Choice::Discard, Choice::Edit],
            "it expired"
        );
    }

    #[test]
    fn a_prompt_becomes_a_draft_only_where_its_agent_is_known() {
        assert_eq!(choices(&closed(Some("codex")), 1.0), [Choice::Discard, Choice::Edit]);
        assert_eq!(place(&closed(Some("codex"))), Some(("app", "codex")));
        assert_eq!(choices(&closed(None), 1.0), [Choice::Discard]);
        let open = entry(Action::Prompt {
            session: "a-1".into(),
            text: "Go on".into(),
            images: Vec::new(),
        });
        assert_eq!(place(&open), None, "its thread shows it");
        assert_ne!(title(&open), title(&new_thread("claude")));
    }

    #[test]
    fn a_draft_replaces_its_prompt_unless_the_server_would_drop_its_images() {
        let file = std::env::temp_dir().join(format!("unopened-{}", std::process::id()));
        std::fs::write(&file, "image").unwrap();
        let mut entry = new_thread("claude");
        assert_eq!(
            Draft::of(&entry, "row", false).replaces,
            Some(("c-1".into(), "row".into()))
        );
        if let Action::NewThread { images, .. } = &mut entry.command.action {
            *images = jpegs([Some("a.jpg".to_owned())]);
        }
        entry.images = vec![file.clone()];
        let whole = Draft::of(&entry, "row", true);
        assert_eq!(whole.images, [(file.clone(), Some("a.jpg".into()))]);
        assert!(whole.replaces.is_some());
        let text = Draft::of(&entry, "row", false);
        assert_eq!(
            (text.text.as_str(), text.images.len(), text.replaces),
            ("Fix it", 0, None)
        );
        let _ = std::fs::remove_file(file);
    }
}
