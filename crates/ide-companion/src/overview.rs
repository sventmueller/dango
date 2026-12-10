//! What waits for the user across every Mac, which the first screen lists above the workspaces (E256).

use crate::{Session, Source, Status, Workspace};

/// Something that needs the user: a session that waits or failed, or a workspace whose CI failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attention {
    /// The workspace it is in.
    pub workspace: Workspace,
    /// The session, `None` for the workspace's CI.
    pub session: Option<Session>,
}

impl Attention {
    /// Where it stands.
    pub fn status(&self) -> Status {
        match (&self.session, &self.workspace.ci) {
            (Some(session), _) => session.status,
            (None, Some(ci)) => ci.status,
            (None, None) => Status::Failed,
        }
    }
}

/// What needs the user in `source`: first what waits, then what failed, each in the order of the workspaces.
pub fn attention(source: &dyn Source) -> Vec<Attention> {
    let workspaces = source.workspaces();
    let mut waiting = Vec::new();
    let mut failed = Vec::new();
    for workspace in &workspaces {
        for session in source.sessions(&workspace.id) {
            let item = Attention {
                workspace: workspace.clone(),
                session: Some(session.clone()),
            };
            match session.status {
                Status::Waiting => waiting.push(item),
                Status::Failed => failed.push(item),
                Status::Running | Status::Idle => {}
            }
        }
        if workspace.ci.as_ref().is_some_and(|ci| ci.status == Status::Failed) {
            failed.push(Attention {
                workspace: workspace.clone(),
                session: None,
            });
        }
    }
    waiting.extend(failed);
    waiting
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Demo;

    #[test]
    fn what_waits_comes_before_what_failed() {
        let items = attention(&Demo);
        assert!(!items.is_empty());
        let first_failed = items.iter().position(|a| a.status() == Status::Failed);
        let last_waiting = items.iter().rposition(|a| a.status() == Status::Waiting);
        if let (Some(failed), Some(waiting)) = (first_failed, last_waiting) {
            assert!(waiting < failed);
        }
        assert!(
            items
                .iter()
                .all(|a| matches!(a.status(), Status::Waiting | Status::Failed))
        );
        assert!(
            items.iter().any(|a| a.session.is_none()),
            "the demo has a failed pipeline"
        );
    }
}
