//! What waits for the user across every Mac, which the first screen lists above the workspaces (E256).

use crate::{Kind, Session, Source, Status, Workspace};

/// Something that needs the user: a session that waits or failed, or a workspace whose CI failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attention {
    pub workspace: Workspace,
    /// The session, `None` for the workspace's CI.
    pub session: Option<Session>,
}

impl Attention {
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

/// The agent threads and orders at work in `source`, in the order of the workspaces; terminals do not count, as in
/// [`activity`].
pub fn working(source: &dyn Source) -> Vec<Attention> {
    let mut working = Vec::new();
    for workspace in &source.workspaces() {
        for session in source.sessions(&workspace.id) {
            if session.status == Status::Running && session.kind != Kind::Terminal {
                working.push(Attention {
                    workspace: workspace.clone(),
                    session: Some(session.clone()),
                });
            }
        }
    }
    working
}

/// How many agent threads and orders of a workspace are at work and how many wait for the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    /// Those at work.
    pub working: usize,
    /// Those waiting for the user.
    pub waiting: usize,
}

/// The activity of workspace `id`; terminals do not count, since a dev server or a watcher runs for good.
pub fn activity(source: &dyn Source, id: &str) -> Activity {
    let mut activity = Activity::default();
    for session in source.sessions(id).iter().filter(|s| s.kind != Kind::Terminal) {
        match session.status {
            Status::Running => activity.working += 1,
            Status::Waiting => activity.waiting += 1,
            Status::Idle | Status::Failed => {}
        }
    }
    activity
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

    #[test]
    fn what_works_is_every_running_agent_and_order_but_no_terminal() {
        let items = working(&Demo);
        assert_eq!(items.len(), 1, "the demo's site has one agent at work");
        assert!(items.iter().all(|a| a.status() == Status::Running));
        assert!(
            items
                .iter()
                .all(|a| a.session.as_ref().is_some_and(|s| s.kind != Kind::Terminal))
        );
    }

    #[test]
    fn only_agents_and_orders_count() {
        let of = |working, waiting| Activity { working, waiting };
        assert_eq!(activity(&Demo, "app"), of(0, 2), "running terminals do not count");
        assert_eq!(activity(&Demo, "site"), of(1, 2));
        assert_eq!(
            activity(&Demo, "api"),
            of(0, 1),
            "a running terminal and a failed order do not count, its waiting agent does"
        );
        assert_eq!(activity(&Demo, "missing"), of(0, 0));
    }
}
