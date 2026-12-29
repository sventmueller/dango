//! Workspaces, sessions and threads to show while no Mac publishes its own, so the app can be built and looked at.

mod details;

use crate::{
    AgentOffer, Asked, Choice, CiEnd, CiSummary, GitSummary, Kind, Line, ModeChoice, Offered, Pictured, Request,
    RequestKind, Role, Session, Setting, Source, Status, Step, Task, TaskKind, TaskState, ThreadView, Workspace,
    with_images,
};

/// A fixed set of workspaces on two Macs, with terminals, agent threads and orders.
#[derive(Debug, Clone, Copy, Default)]
pub struct Demo;

fn workspace(id: &str, name: &str, path: &str, mac: &str, remote: Option<&str>) -> Workspace {
    Workspace {
        served: None,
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
                end: CiEnd::Success,
                text: "Build · 3 of 5 jobs done".into(),
            }),
            "api" => Some(CiSummary {
                status: Status::Failed,
                end: CiEnd::Success,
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
        thread: agent.as_ref().map(|_| format!("thread-{workspace}-{n}")),
        status,
        agent,
        finished: 0,
        command: None,
        tab: None,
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
        command: None,
        pictures: 0,
        below: Vec::new(),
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

/// The demo's Claude modes, running in Auto.
fn demo_modes() -> Vec<ModeChoice> {
    [
        ("default", "Manual", "hand.raised"),
        ("acceptEdits", "Accept edits", "pencil.and.outline"),
        ("plan", "Plan", "list.bullet.clipboard"),
        ("planPlus", "Plan+", "list.bullet.clipboard.fill"),
        ("auto", "Auto", "wand.and.stars"),
        ("bypassPermissions", "Bypass", "exclamationmark.shield"),
    ]
    .into_iter()
    .map(|(id, label, symbol)| ModeChoice {
        id: id.into(),
        label: label.into(),
        symbol: Some(symbol.into()),
        section: 0,
        checked: id == "auto",
        enabled: true,
    })
    .collect()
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

const FONT_QUESTION: &str = "The pricing page needs a font for its headings. The rest of the site uses the system font. Which one should I use?";

fn offered(label: &str, description: &str) -> Offered {
    Offered {
        label: label.into(),
        description: Some(description.into()),
    }
}

/// The request that waits in agent session `session`: a permission, one question or two.
fn requests(session: &str) -> Vec<Request> {
    let question = |title: &str, questions: Vec<Asked>| Request {
        entry: 8,
        kind: RequestKind::Question,
        title: title.into(),
        detail: if questions.len() > 1 {
            questions
                .iter()
                .map(|q| q.question.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            String::new()
        },
        choices: Vec::new(),
        takes_text: true,
        questions,
        token: format!("{session}-8"),
        declinable: true,
        reads: false,
    };
    match session {
        "app-3" => vec![Request {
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
            takes_text: false,
            token: format!("{session}-8"),
            declinable: true,
            questions: Vec::new(),
            reads: false,
        }],
        "site-3" => vec![question(
            FONT_QUESTION,
            vec![Asked {
                question: FONT_QUESTION.into(),
                header: None,
                options: vec![
                    offered(
                        "System font (Recommended)",
                        "Matches the rest of the site and loads nothing extra.",
                    ),
                    offered(
                        "Inter",
                        "A webfont of about 90 KB; headings look the same on every platform.",
                    ),
                    offered("Georgia", "A serif for a calmer, more editorial look."),
                ],
                multi: false,
            }],
        )],
        "api-2" => vec![question(
            "Question: Where should the rate limits be stored?",
            vec![
                Asked {
                    question: "Where should the rate limits be stored?".into(),
                    header: Some("Storage".into()),
                    options: vec![
                        offered(
                            "Redis",
                            "Shared by every instance; needs the Redis the cache already uses.",
                        ),
                        offered("In memory", "No new dependency, but each instance counts on its own."),
                    ],
                    multi: false,
                },
                Asked {
                    question: "Which routes should be limited?".into(),
                    header: Some("Routes".into()),
                    options: vec![
                        offered("Login", "POST /session, the target of password guessing."),
                        offered("Search", "GET /search, the most expensive query."),
                        offered("Uploads", "POST /files, which fills the disk."),
                    ],
                    multi: true,
                },
            ],
        )],
        _ => Vec::new(),
    }
}

impl Demo {
    /// The demo's workspaces as the snapshots of the servers they are on, each of which makes workspaces, and a Linux
    /// server that has none yet.
    pub fn snapshots(&self) -> crate::Snapshots {
        let can: Vec<String> = crate::SERVER_CAN.map(str::to_owned).to_vec();
        let mut snapshots: Vec<crate::Snapshot> = Vec::new();
        for workspace in self.workspaces() {
            let at = match snapshots.iter().position(|s| s.mac == workspace.mac) {
                Some(at) => at,
                None => {
                    snapshots.push(crate::Snapshot {
                        mac: workspace.mac.clone(),
                        prefix: format!("demo{}", snapshots.len() + 1),
                        can: can.clone(),
                        ..crate::Snapshot::default()
                    });
                    snapshots.len() - 1
                }
            };
            snapshots[at].sessions.extend(self.sessions(&workspace.id));
            snapshots[at].workspaces.push(workspace);
        }
        snapshots.push(crate::Snapshot {
            mac: "build-2".into(),
            device: crate::Device::Linux,
            prefix: format!("demo{}", snapshots.len() + 1),
            can,
            ..crate::Snapshot::default()
        });
        crate::Snapshots::of(snapshots)
    }

    /// The thread of agent session `session`, `None` for sessions that are no agent thread.
    pub fn thread(&self, session: &str) -> Option<ThreadView> {
        let found = self
            .workspaces()
            .into_iter()
            .flat_map(|w| self.sessions(&w.id))
            .find(|s| s.id == session && s.kind == Kind::Agent)?;
        let asked = with_images(
            "The login form accepts an empty password. Fix it and add a test.",
            "1 image",
        );
        let mut lines = vec![
            Line {
                pictures: 1,
                ..line(1, Role::User, &asked, None)
            },
            line(
                2,
                Role::Thought,
                "The form posts to /session. The check belongs in validate(), not in the handler, so the API gets it \
                 too. I'll read src/login.rs first.",
                None,
            ),
            line(3, Role::Tool, "Read src/login.rs", Some(Step::Done)),
            Line {
                pictures: details::PICTURES.len(),
                below: vec![Pictured { entry: 9, pictures: 1 }],
                ..line(4, Role::Tool, "Screenshots of the login page", Some(Step::Done))
            },
            line(5, Role::Agent, ANSWER, None),
            line(6, Role::Todos, TODOS, None),
            line(7, Role::Tool, "Edit src/login.rs", Some(Step::Running)),
        ];
        let mut requests = requests(&found.id);
        if found.status != Status::Waiting || requests.is_empty() {
            lines.truncate(6);
            requests.clear();
        }
        if requests.first().is_some_and(|r| r.kind != RequestKind::Permission) {
            lines.truncate(6);
        }
        if let Some(request) = requests.first() {
            lines.push(line(request.entry, Role::Request, &request.title, None));
        }
        let mut models = settings(&[("opus", "Opus 5.5"), ("sonnet", "Sonnet 5"), ("haiku", "Haiku 4.5")]);
        let mut efforts = settings(&[
            ("low", "Low"),
            ("medium", "Medium"),
            ("high", "High"),
            ("xhigh", "Extra high"),
            ("max", "Max"),
        ]);
        let (model, effort) = (models.first().cloned(), efforts.get(1).cloned());
        // A parked thread with a long history: older entries left out, a model it runs but offers no choice of.
        let parked = found.title == "Release notes";
        if parked {
            lines[0].text = format!("… {}", lines[0].text);
            models.clear();
            efforts.clear();
        }
        Some(ThreadView {
            model,
            effort,
            models,
            efforts,
            trimmed: parked,
            modes: demo_modes(),
            session: found.id,
            workspace: found.workspace,
            title: found.title,
            agent: found.agent.unwrap_or_default(),
            status: found.status,
            lines,
            requests,
            compacting: false,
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
                (Kind::Agent, ("Heading font", "Asks which font to use"), Status::Waiting),
            ],
            "api" => &[
                (Kind::Terminal, ("logs", "tail -f app.log"), Status::Running),
                (Kind::Order, ("Rate limits", "Tests failed"), Status::Failed),
                (
                    Kind::Agent,
                    ("Rate limit storage", "Asks two questions"),
                    Status::Waiting,
                ),
            ],
            _ => &[],
        };
        let mut sessions: Vec<Session> = (rows.iter().enumerate())
            .map(|(n, (kind, text, status))| session(workspace, n, *kind, *text, *status))
            .collect();
        if workspace == "site" {
            // A tab its server keeps with nothing running behind it, as after a restart.
            let stopped = session(workspace, rows.len(), Kind::Agent, ("Contact form", ""), Status::Idle);
            sessions.push(Session {
                id: "site-x1".into(),
                thread: None,
                tab: Some("1".into()),
                ..stopped
            });
        }
        sessions
    }
}

impl Demo {
    /// Agent accounts of the MacBook Pro, with a second Claude subscription and an API key for Codex.
    pub fn accounts(&self) -> Vec<(String, crate::Accounts)> {
        use crate::{AccountShown, Accounts, AgentAccounts, UsageShown};
        let usage = |five, week| {
            vec![
                UsageShown {
                    window: "five_hour".into(),
                    percent: five,
                },
                UsageShown {
                    window: "seven_day".into(),
                    percent: week,
                },
            ]
        };
        let account = |id: &str, name: &str, active, key, usage| AccountShown {
            id: id.into(),
            name: name.into(),
            active,
            key,
            usage,
        };
        let accounts = Accounts {
            target: Accounts::target_of("demo"),
            agents: vec![
                AgentAccounts {
                    agent: "claude".into(),
                    name: "Claude".into(),
                    accounts: vec![
                        account("own", "Private", false, false, usage(92, 61)),
                        account("a1", "Work", true, false, usage(18, 34)),
                    ],
                },
                AgentAccounts {
                    agent: "codex".into(),
                    name: "Codex".into(),
                    accounts: vec![
                        account("own", "ChatGPT Plus", true, false, usage(7, 22)),
                        account("a2", "API", false, true, Vec::new()),
                    ],
                },
            ],
        };
        vec![("MacBook Pro".into(), accounts)]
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
        for (session, questions) in [("site-3", 1), ("api-2", 2)] {
            let asking = Demo.thread(session).expect("an agent thread");
            assert!(asking.requests[0].takes_text);
            assert_eq!(asking.requests[0].questions.len(), questions);
        }
        assert!(Demo.thread("app-0").is_none());
        assert!(waiting.models.contains(waiting.model.as_ref().expect("a model")));
        assert!(waiting.efforts.contains(waiting.effort.as_ref().expect("an effort")));
    }
}
