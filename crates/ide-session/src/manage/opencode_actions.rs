//! OpenCode's action commands over its v2 HTTP API (E203): compacting, forking, renaming, archiving and deleting the
//! session.

use super::Done;
use super::actions::Actions;
use super::opencode::answer;
use crate::agents::OPENCODE_PRESET;
use crate::history::Resume;

pub(super) struct OpenCodeActions {
    session: ide_opencode::Session,
}

impl OpenCodeActions {
    pub(super) fn new(session: ide_opencode::Session) -> OpenCodeActions {
        OpenCodeActions { session }
    }
}

/// The fork `summary` as a session to continue, as `/resume` opens one.
fn resumed(summary: ide_opencode::SessionSummary) -> Resume {
    Resume {
        session: summary.id,
        thread: None,
        title: summary.title.filter(|title| !title.is_empty()),
        transcript: None,
        agent: Some(OPENCODE_PRESET.to_string()),
    }
}

impl Actions for OpenCodeActions {
    fn compact(&self, done: Done<()>) {
        answer(self.session.compact(), done, |()| ());
    }

    fn fork(&self, done: Done<Resume>) {
        answer(self.session.fork(None), done, resumed);
    }

    fn rename(&self, name: &str, done: Done<()>) {
        answer(self.session.rename(name), done, |()| ());
    }

    fn archive(&self, done: Done<()>) {
        answer(self.session.archive(), done, |()| ());
    }

    fn delete(&self, done: Done<()>) {
        answer(self.session.remove(), done, |()| ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(title: Option<&str>) -> ide_opencode::SessionSummary {
        ide_opencode::SessionSummary {
            id: "ses_fork".into(),
            title: title.map(str::to_string),
            parent: Some("ses_main".into()),
            directory: "/p".into(),
            created: None,
            updated: None,
            agent: None,
            model: None,
            cost: 0.0,
        }
    }

    #[test]
    fn a_fork_opens_as_an_opencode_session_to_resume() {
        let resume = resumed(summary(Some("Fix the build")));
        assert_eq!(resume.session, "ses_fork");
        assert_eq!(resume.title.as_deref(), Some("Fix the build"));
        assert_eq!(resume.agent.as_deref(), Some(OPENCODE_PRESET));
        assert!(resume.thread.is_none() && resume.transcript.is_none());
        assert_eq!(resumed(summary(Some(""))).title, None);
    }
}
