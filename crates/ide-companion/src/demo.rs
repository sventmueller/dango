//! Workspaces and sessions to show while no Mac publishes its own, so the app can be built and looked at.

use crate::{Kind, Session, Source, Status, Workspace};

/// A fixed set of workspaces on two Macs, with terminals, agent threads and orders.
#[derive(Debug, Clone, Copy, Default)]
pub struct Demo;

fn workspace(id: &str, name: &str, path: &str, mac: &str, remote: Option<&str>) -> Workspace {
    Workspace {
        id: id.into(),
        name: name.into(),
        path: path.into(),
        mac: mac.into(),
        remote: remote.map(Into::into),
    }
}

fn session(workspace: &str, n: usize, kind: Kind, (title, detail): (&str, &str), status: Status) -> Session {
    let agent = match kind {
        Kind::Terminal => None,
        Kind::Agent | Kind::Order => Some(if n.is_multiple_of(2) { "claude" } else { "codex" }.into()),
    };
    Session {
        id: format!("{workspace}-{n}"),
        workspace: workspace.into(),
        kind,
        title: title.into(),
        detail: detail.into(),
        status,
        agent,
    }
}

impl Source for Demo {
    fn workspaces(&self) -> Vec<Workspace> {
        vec![
            workspace("app", "App", "~/Repos/app", "MacBook Pro", None),
            workspace("site", "Website", "~/Repos/site", "MacBook Pro", None),
            workspace("api", "API", "~/srv/api", "Mac Studio", Some("build-1")),
        ]
    }

    fn sessions(&self, workspace: &str) -> Vec<Session> {
        let rows: &[(Kind, (&str, &str), Status)] = match workspace {
            "app" => &[
                (Kind::Terminal, ("zsh", "cargo test"), Status::Running),
                (Kind::Terminal, ("server", "npm run dev"), Status::Running),
                (Kind::Terminal, ("git", "~/Repos/app"), Status::Idle),
                (
                    Kind::Agent,
                    ("Fix the login form", "Waits for approval: edit src/login.rs"),
                    Status::Waiting,
                ),
                (Kind::Agent, ("Release notes", "Done"), Status::Idle),
                (Kind::Order, ("Dark mode", "Review"), Status::Running),
            ],
            "site" => &[
                (Kind::Terminal, ("zsh", "~/Repos/site"), Status::Idle),
                (
                    Kind::Agent,
                    ("New pricing page", "Writing pricing.html"),
                    Status::Running,
                ),
            ],
            "api" => &[
                (Kind::Terminal, ("logs", "tail -f app.log"), Status::Running),
                (Kind::Order, ("Rate limits", "Tests failed"), Status::Failed),
            ],
            _ => &[],
        };
        rows.iter()
            .enumerate()
            .map(|(n, (kind, text, status))| session(workspace, n, *kind, *text, *status))
            .collect()
    }
}
