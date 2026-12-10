//! Workspaces, sessions and threads to show while no Mac publishes its own, so the app can be built and looked at.

mod details;

use crate::{
    AgentOffer, Choice, CiSummary, GitSummary, Kind, Line, Request, RequestKind, Role, Session, Setting, Source,
    Status, Step, Task, TaskKind, TaskState, ThreadView, Workspace,
};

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
        agents: [
            ("claude", "Claude"),
            ("codex-acp", "Codex"),
            ("opencode", "OpenCode"),
            ("antigravity-acp", "Antigravity"),
        ]
        .into_iter()
        .map(|(id, name)| AgentOffer {
            id: id.into(),
            name: name.into(),
        })
        .collect(),
        trusted: true,
        runs_untrusted: false,
        orders: true,
        git: Some(GitSummary {
            branch: Some(if id == "api" { "rate-limits" } else { "main" }.into()),
            changes: match id {
                "app" => 3,
                "site" => 1,
                _ => 0,
            },
            ahead: u32::from(id == "app") * 2,
            behind: 0,
            lines: Some(match id {
                "app" => (42, 7),
                "site" => (3, 1),
                _ => (0, 0),
            }),
        }),
        ci: match id {
            "app" => Some(CiSummary {
                status: Status::Running,
                text: "Build · 3 of 5 jobs done".into(),
            }),
            "api" => Some(CiSummary {
                status: Status::Failed,
                text: "test failed".into(),
            }),
            _ => None,
        },
    }
}

fn session(workspace: &str, n: usize, kind: Kind, (title, detail): (&str, &str), status: Status) -> Session {
    let agent = match kind {
        Kind::Terminal => None,
        Kind::Agent | Kind::Order => Some(["claude", "antigravity-acp", "codex"][n % 3].into()),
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

const ANSWER: &str = "The handler only checks that the **email** is present; `validate()` never looks at the \
password:

```rust
fn validate(form: &Login) -> Result<(), Error> {
    if form.email.is_empty() {
        return Err(Error::MissingEmail);
    }
    Ok(())
}
```

I'll add the check there, so the form and the API both get it, and cover it with tests:

- reject an empty password
- reject a password of only spaces
- keep the message the form already shows";

const TODOS: &str = "- [x] Find where the form is validated
- [~] Reject empty passwords in `validate()`
- [ ] Add tests for both cases
- [ ] Run cargo test";

fn line(id: u64, role: Role, text: &str, tool: Option<Step>) -> Line {
    Line {
        id,
        role,
        text: text.into(),
        tool,
        streaming: false,
    }
}

fn choice(id: &str, label: &str, allows: bool) -> Choice {
    Choice {
        id: id.into(),
        label: label.into(),
        allows,
        always: false,
    }
}

fn settings(pairs: &[(&str, &str)]) -> Vec<Setting> {
    pairs
        .iter()
        .map(|(id, label)| Setting {
            id: (*id).into(),
            label: (*label).into(),
        })
        .collect()
}

impl Demo {
    /// The thread of agent session `session`, `None` for sessions that are no agent thread.
    pub fn thread(&self, session: &str) -> Option<ThreadView> {
        let found = self
            .workspaces()
            .into_iter()
            .flat_map(|w| self.sessions(&w.id))
            .find(|s| s.id == session && s.kind == Kind::Agent)?;
        let mut lines = vec![
            line(
                1,
                Role::User,
                "The login form accepts an empty password. Fix it and add a test.",
                None,
            ),
            line(
                2,
                Role::Thought,
                "The form posts to /session. The check belongs in validate(), not in the handler, so the API gets it \
                 too. I'll read src/login.rs first.",
                None,
            ),
            line(3, Role::Tool, "Read src/login.rs", Some(Step::Done)),
            line(4, Role::Tool, "Search \"validate\" in src", Some(Step::Done)),
            line(5, Role::Agent, ANSWER, None),
            line(6, Role::Todos, TODOS, None),
            line(7, Role::Tool, "Edit src/login.rs", Some(Step::Running)),
            line(8, Role::Request, "Edit src/login.rs", None),
        ];
        let mut requests = vec![Request {
            entry: 8,
            kind: RequestKind::Permission,
            title: "Edit src/login.rs".into(),
            detail: "+ if form.password.trim().is_empty() {\n+     return Err(Error::MissingPassword);\n+ }".into(),
            choices: vec![
                choice("allow", "Allow", true),
                Choice {
                    always: true,
                    ..choice("always", "Always Allow", true)
                },
                choice("deny", "Deny", false),
            ],
        }];
        if found.status != Status::Waiting {
            lines.truncate(6);
            requests.clear();
        }
        let models = settings(&[("opus", "Opus 5.5"), ("sonnet", "Sonnet 5"), ("haiku", "Haiku 4.5")]);
        let efforts = settings(&[
            ("low", "Low"),
            ("medium", "Medium"),
            ("high", "High"),
            ("xhigh", "Extra high"),
            ("max", "Max"),
        ]);
        Some(ThreadView {
            model: models.first().cloned(),
            effort: efforts.get(1).cloned(),
            models,
            efforts,
            session: found.id,
            workspace: found.workspace,
            title: found.title,
            agent: found.agent.unwrap_or_default(),
            status: found.status,
            lines,
            requests,
            tasks: vec![
                Task {
                    id: "b1".into(),
                    kind: TaskKind::Shell,
                    label: "cargo test --workspace".into(),
                    state: TaskState::Running,
                    started: None,
                    ended: None,
                },
                Task {
                    id: "b0".into(),
                    kind: TaskKind::Shell,
                    label: "npm run build".into(),
                    state: TaskState::Completed,
                    started: Some(0),
                    ended: Some(83_000),
                },
            ],
        })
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
                (
                    Kind::Order,
                    ("Dark mode", "Review waits for acceptance"),
                    Status::Waiting,
                ),
            ],
            "site" => &[
                (Kind::Terminal, ("zsh", "~/Repos/site"), Status::Idle),
                (
                    Kind::Agent,
                    ("New pricing page", "Writing pricing.html"),
                    Status::Running,
                ),
                (
                    Kind::Order,
                    ("Newsletter signup", "Specification waits for approval"),
                    Status::Waiting,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_sessions_have_a_thread_and_the_waiting_one_a_request() {
        let waiting = Demo.thread("app-3").expect("an agent thread");
        assert_eq!(waiting.requests.len(), 1);
        assert!(waiting.lines.iter().any(|l| l.id == waiting.requests[0].entry));
        assert!(Demo.thread("app-4").is_some_and(|t| t.requests.is_empty()));
        assert!(Demo.thread("app-0").is_none());
        assert!(waiting.models.contains(waiting.model.as_ref().expect("a model")));
        assert!(waiting.efforts.contains(waiting.effort.as_ref().expect("an effort")));
    }
}
