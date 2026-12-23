//! An agent thread as the iPhone shows it, and the answers its requests offer, which come back as [`Reply`]s.

use std::time::{SystemTime, UNIX_EPOCH};

use ide_companion::{
    Asked, Choice, Line, Offered, Request, RequestKind, Role, Setting, Status, Step, Task, TaskKind, TaskState,
    ThreadView, request_token,
};
use ide_thread::{
    Activity, Attachment, BackgroundItem, BackgroundKind, Decision, Entry, EntryKind, HookOutcome, Lane, Notice,
    PermissionOption, PermissionRequest, QuestionItem, RequestState, TaskStatus, Thread, TodoStatus, ToolStatus,
    UserMessage,
};
use ide_ui_agent::{PlanReply, Reply};
use splat_i18n::{t, tf};

/// How much of a request's detail, such as a plan, the iPhone gets.
const DETAIL_CHARS: usize = 20_000;
/// How many background tasks the iPhone gets, running ones first.
const TASKS: usize = 30;

/// What a thread names and where it stands, beside its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Head {
    pub(super) session: String,
    pub(super) workspace: String,
    pub(super) title: String,
    pub(super) status: Status,
    /// The agent hears why the user refused a tool, so a permission takes a typed reason.
    pub(super) reasons: bool,
    /// The entries of the waiting requests the agent can decline without stopping its turn (E284).
    pub(super) declinable: Vec<u64>,
    /// The iPhone's command that sent each message of the user that came from it, by the message's id (E409).
    pub(super) commands: Vec<(String, String)>,
}

/// `thread` with every entry of its main lane and the requests that wait.
pub(super) fn view(head: Head, thread: &Thread) -> ThreadView {
    let reasons = head.reasons;
    let id = thread.id().to_string();
    ThreadView {
        session: head.session,
        workspace: head.workspace,
        title: head.title,
        agent: thread.agent().to_owned(),
        status: head.status,
        lines: thread
            .entries(&Lane::Main)
            .iter()
            .filter_map(|entry| {
                let mut line = line(entry.id.get(), &entry.kind)?;
                line.command = sent_by(&head.commands, &entry.kind);
                line.below = ide_agent_host::pictures::below(thread, &entry.kind);
                Some(line)
            })
            .collect(),
        requests: thread
            .pending_requests()
            .into_iter()
            .filter_map(|entry| {
                let mut asked = request(entry.id.get(), &entry.kind)?;
                asked.token = token(&id, entry)?;
                asked.declinable = head.declinable.contains(&asked.entry);
                asked.takes_text &= asked.kind != RequestKind::Permission || reasons;
                Some(asked)
            })
            .collect(),
        compacting: thread.activity() == Some(Activity::Compacting),
        tasks: thread
            .background()
            .iter()
            .filter(|item| !item.ambient)
            .take(TASKS)
            .map(task)
            .collect(),
        ..ThreadView::default()
    }
}

/// The iPhone's command among `commands` that sent `kind`, when it is a message of the user.
fn sent_by(commands: &[(String, String)], kind: &EntryKind) -> Option<String> {
    let EntryKind::UserMessage(UserMessage {
        message_id: Some(id), ..
    }) = kind
    else {
        return None;
    };
    (commands.iter().find(|(sent, _)| sent == id)).map(|(_, command)| command.clone())
}

/// The [`Request::token`] of request `entry` of the thread with id `thread`, `None` while the agent has not asked it.
pub(super) fn token(thread: &str, entry: &Entry) -> Option<String> {
    let request_id = match &entry.kind {
        EntryKind::PermissionRequest(asked) => Some(asked.request_id.as_str()),
        EntryKind::Question(asked) => asked.request_id.as_deref(),
        EntryKind::PlanApproval(plan) => plan.request_id.as_deref(),
        _ => None,
    }
    .filter(|id| !id.is_empty())?;
    let at = (entry.at.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default();
    Some(request_token(thread, entry.id.get(), request_id, at))
}

/// Background item `item` as the iPhone lists it, without its output, which changes too often for a record.
fn task(item: &BackgroundItem) -> Task {
    let millis = |at: Option<SystemTime>| {
        at.and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .and_then(|since| u64::try_from(since.as_millis()).ok())
    };
    Task {
        id: item.id.clone(),
        kind: match item.kind {
            BackgroundKind::Shell => TaskKind::Shell,
            BackgroundKind::Monitor => TaskKind::Monitor,
            BackgroundKind::Subagent => TaskKind::Subagent,
            BackgroundKind::Workflow => TaskKind::Workflow,
            BackgroundKind::Other(_) => TaskKind::Other,
        },
        label: item.label.clone(),
        state: match item.status {
            TaskStatus::Pending => TaskState::Pending,
            TaskStatus::Running => TaskState::Running,
            TaskStatus::Paused => TaskState::Paused,
            TaskStatus::Completed => TaskState::Completed,
            TaskStatus::Failed => TaskState::Failed,
            TaskStatus::Stopped => TaskState::Stopped,
        },
        started: millis(item.started),
        ended: millis(item.ended),
    }
}

/// `view` with the models and efforts the tab's picker offers.
pub(super) fn with_settings(view: &mut ThreadView, settings: ide_ui_agent::Settings) {
    let setting = |s: ide_ui_agent::Setting| Setting {
        id: s.id,
        label: s.label,
    };
    view.model = settings.model.map(setting);
    view.effort = settings.effort.map(setting);
    view.models = settings.models.into_iter().map(setting).collect();
    view.efforts = settings.efforts.into_iter().map(setting).collect();
    view.modes = settings.modes.into_iter().map(mode_choice).collect();
}

/// A mode of the pill as the iPhone gets it.
pub(super) fn mode_choice(mode: ide_session::modes::Mode) -> ide_companion::ModeChoice {
    ide_companion::ModeChoice {
        id: mode.id,
        label: mode.label,
        symbol: mode.symbol.map(str::to_owned),
        section: mode.section,
        checked: mode.checked,
        enabled: mode.enabled,
    }
}

/// Entry `id` of kind `kind` as a line, `None` for a thought the agent kept to itself and for a hook that runs or ran
/// fine, which the Mac's timeline leaves out too (E200).
pub(super) fn line(id: u64, kind: &EntryKind) -> Option<Line> {
    let (role, text, tool, streaming) = match kind {
        EntryKind::UserMessage(message) => (Role::User, user_text(message), None, false),
        // The iPhone draws headings, emphasis, code and lists, but no links.
        EntryKind::AgentMessage(message) => (Role::Agent, unlink(&message.markdown), None, message.streaming),
        EntryKind::Thought(thought) if thought.text.trim().is_empty() => return None,
        EntryKind::Notice(Notice::Hook {
            outcome: HookOutcome::Success | HookOutcome::Running,
            ..
        }) => return None,
        EntryKind::Thought(thought) => (Role::Thought, plain(&thought.text), None, thought.streaming),
        EntryKind::ToolCall(call) => (Role::Tool, call.title.clone(), Some(step(&call.status)), false),
        EntryKind::Todos(todos) => {
            // The iPhone draws these lines as a checklist.
            let text = todos
                .iter()
                .map(|todo| match todo.status {
                    TodoStatus::Completed => format!("- [x] {}", todo.content),
                    TodoStatus::InProgress => {
                        format!("- [~] {}", todo.active_form.as_deref().unwrap_or(&todo.content))
                    }
                    _ => format!("- [ ] {}", todo.content),
                })
                .collect::<Vec<_>>()
                .join("\n");
            (Role::Todos, text, None, false)
        }
        // Nobody can answer a question or plan the agent has not asked yet, so the iPhone waits for it (E282).
        kind if kind.is_preview() => return None,
        EntryKind::PermissionRequest(_) | EntryKind::Question(_) | EntryKind::PlanApproval(_) => (
            Role::Request,
            decided(kind).unwrap_or_else(|| request_title(kind)),
            None,
            false,
        ),
        EntryKind::Notice(notice) => (Role::Notice, ide_ui_agent::notice_text(notice), None, false),
        EntryKind::Unknown(unknown) => {
            let text = ide_ui_agent::notice_text(&Notice::Unknown(unknown.clone()));
            (Role::Notice, text, None, false)
        }
    };
    Some(Line {
        id,
        role,
        text,
        tool,
        streaming,
        command: None,
        pictures: kind.images().len(),
        below: Vec::new(),
    })
}

/// What the user wrote, with a last line that counts the images, so a message of images alone shows too, and one for
/// what this version cannot read.
fn user_text(message: &UserMessage) -> String {
    let images = message
        .attachments
        .iter()
        .filter(|a| matches!(a, Attachment::Image { .. }))
        .count();
    let mut text = match images {
        0 => message.text.clone(),
        1 => ide_companion::with_images(&message.text, t("1 Bild")),
        n => ide_companion::with_images(&message.text, &tf("{} Bilder", &[&n.to_string()])),
    };
    if (message.attachments.iter()).any(|a| matches!(a, Attachment::Unknown(_))) {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(t("Dieser Eintrag braucht eine neuere Version der App."));
    }
    text
}

fn step(status: &ToolStatus) -> Step {
    match status {
        ToolStatus::Pending => Step::Pending,
        ToolStatus::InProgress | ToolStatus::Unknown(_) => Step::Running,
        ToolStatus::Completed => Step::Done,
        ToolStatus::Failed => Step::Failed,
    }
}

/// How the user decided a request, in the words of the Mac's thread; `None` while it waits or for a plan.
fn decided(kind: &EntryKind) -> Option<String> {
    match kind {
        EntryKind::PermissionRequest(asked) => match &asked.state {
            RequestState::Decided(Decision::Allowed { .. }) => Some(tf("{} erlaubt", &[&asked.tool_name])),
            RequestState::Decided(Decision::Denied { message }) => {
                let mut text = tf("{} abgelehnt", &[&asked.tool_name]);
                if let Some(message) = message.as_ref().filter(|m| !m.is_empty()) {
                    text.push_str(&format!(" · {message}"));
                }
                Some(text)
            }
            _ => None,
        },
        EntryKind::Question(asked) => match &asked.state {
            RequestState::Decided(Decision::Answered(answers)) if !answers.is_empty() => {
                let chosen: Vec<&str> = answers.iter().map(|a| a.answer.as_str()).collect();
                Some(format!("{} · {}", request_title(kind), chosen.join(", ")))
            }
            _ => None,
        },
        _ => None,
    }
}

/// What a request asks, in one line.
fn request_title(kind: &EntryKind) -> String {
    match kind {
        EntryKind::PermissionRequest(asked) => asked
            .title
            .clone()
            .unwrap_or_else(|| tf("Freigabe für {}", &[&asked.tool_name])),
        EntryKind::Question(asked) => match asked.items.as_slice() {
            [one] => one.question.clone(),
            items => tf(
                "Rückfrage: {}",
                &[&items.first().map(|item| item.question.clone()).unwrap_or_default()],
            ),
        },
        EntryKind::PlanApproval(_) => t("Plan zur Freigabe").to_string(),
        _ => String::new(),
    }
}

/// Entry `entry` of kind `kind` as a request with its answers, `None` for an entry that does not wait for an answer.
pub(super) fn request(entry: u64, kind: &EntryKind) -> Option<Request> {
    if !kind.waits_for_answer() {
        return None;
    }
    let (kind_of, detail, choices) = match kind {
        EntryKind::PermissionRequest(asked) => (
            RequestKind::Permission,
            permission_detail(asked),
            permission_choices(asked),
        ),
        EntryKind::Question(asked) => {
            let several = asked.items.len() > 1;
            // A single question is the card's title already.
            let detail = if several {
                asked
                    .items
                    .iter()
                    .map(|item| item.question.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                String::new()
            };
            let choices = asked
                .items
                .iter()
                .enumerate()
                .flat_map(|(q, item)| {
                    item.options.iter().enumerate().map(move |(o, option)| Choice {
                        id: format!("q{q}.{o}"),
                        label: match (several, &item.header) {
                            (true, Some(header)) => format!("{header}: {}", option.label),
                            (true, None) => format!("{}: {}", item.question, option.label),
                            (false, _) => option.label.clone(),
                        },
                        allows: true,
                        always: false,
                    })
                })
                .collect();
            (RequestKind::Question, detail, choices)
        }
        EntryKind::PlanApproval(plan) => (
            RequestKind::Plan,
            plan.plan.clone(),
            vec![
                choice("approve", t("Plan annehmen"), true),
                choice("revise", t("Überarbeiten lassen"), true),
                choice("reject", t("Plan ablehnen"), false),
            ],
        ),
        _ => return None,
    };
    Some(Request {
        entry,
        kind: kind_of,
        title: request_title(kind),
        detail: detail.chars().take(DETAIL_CHARS).collect(),
        choices,
        takes_text: true,
        questions: match kind {
            EntryKind::Question(asked) => asked.items.iter().map(asked_of).collect(),
            _ => Vec::new(),
        },
        token: String::new(),
        declinable: false,
    })
}

fn asked_of(item: &QuestionItem) -> Asked {
    Asked {
        question: item.question.clone(),
        header: item.header.clone(),
        options: (item.options.iter())
            .map(|option| Offered {
                label: option.label.clone(),
                description: option.description.clone(),
            })
            .collect(),
        multi: item.multi_select,
    }
}

fn choice(id: &str, label: &str, allows: bool) -> Choice {
    Choice {
        id: id.to_owned(),
        label: label.to_owned(),
        allows,
        always: false,
    }
}

/// What a permission is about: the command, else what the agent says, else the path, else the tool's input.
fn permission_detail(asked: &PermissionRequest) -> String {
    let command = asked.input.get("command").and_then(|c| c.as_str()).map(str::to_owned);
    command
        .or_else(|| asked.description.clone())
        .or_else(|| asked.blocked_path.clone())
        .unwrap_or_else(|| match &asked.input {
            serde_json::Value::Null => String::new(),
            input => input.to_string(),
        })
}

fn permission_choices(asked: &PermissionRequest) -> Vec<Choice> {
    asked
        .options
        .iter()
        .enumerate()
        .filter_map(|(n, option)| {
            let (label, allows, always) = match option {
                PermissionOption::AllowOnce => (t("Einmal erlauben").to_string(), true, false),
                PermissionOption::AllowAlways { rule, .. } => (tf("Immer erlauben: {}", &[rule]), true, true),
                PermissionOption::Deny => (t("Ablehnen").to_string(), false, false),
                PermissionOption::DenyAlways => (t("Immer ablehnen").to_string(), false, true),
                PermissionOption::Unknown(_) => return None,
            };
            Some(Choice {
                id: format!("p{n}"),
                label,
                allows,
                always,
            })
        })
        .collect()
}

/// The answer a choice's id stands for, as [`request`] made it.
pub(super) fn reply_of(choice: &str) -> Option<Reply> {
    match choice {
        "approve" => return Some(Reply::Plan(PlanReply::Approve)),
        "revise" => return Some(Reply::Plan(PlanReply::Revise)),
        "reject" => return Some(Reply::Plan(PlanReply::Reject)),
        _ => {}
    }
    if let Some(index) = choice.strip_prefix('p') {
        return index.parse().ok().map(Reply::Permission);
    }
    let (question, option) = choice.strip_prefix('q')?.split_once('.')?;
    Some(Reply::Question {
        question: question.parse().ok()?,
        option: option.parse().ok()?,
    })
}

/// `markdown` without its marks: headings, emphasis, code spans and fences, and links as their text.
pub(super) fn plain(markdown: &str) -> String {
    let mut out = Vec::new();
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            continue;
        }
        let line = trimmed
            .strip_prefix('#')
            .map_or(line, |_| trimmed.trim_start_matches('#').trim_start());
        out.push(unlink(&line.replace("**", "").replace("__", "").replace('`', "")));
    }
    out.join("\n")
}

/// `text` with every `[label](target)` as its label.
fn unlink(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find("](") else { break };
        let Some(end) = after[close + 2..].find(')') else { break };
        out.push_str(&rest[..open]);
        out.push_str(&after[..close]);
        rest = &after[close + 2 + end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use ide_companion::{ANSWERS_CHOICE, CANCEL_CHOICE, TEXT_CHOICE};
    use ide_thread::{
        AgentMessage, PlanApproval, Question, QuestionItem, QuestionOption, RequestState, RuleScope, Thought, Todo,
        Update,
    };

    use super::*;

    fn permission(options: Vec<PermissionOption>) -> EntryKind {
        EntryKind::PermissionRequest(PermissionRequest {
            request_id: "r".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::json!({"command": "cargo test"}),
            options,
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        })
    }

    #[test]
    fn entries_become_lines_of_their_role() {
        let user = EntryKind::UserMessage(UserMessage {
            text: "fix it".into(),
            attachments: Vec::new(),
            message_id: None,
            actor: None,
        });
        assert_eq!(
            line(1, &user).map(|l| (l.role, l.text)),
            Some((Role::User, "fix it".into()))
        );
        let agent = EntryKind::AgentMessage(AgentMessage {
            markdown: "## Done\nSee **[the file](a.rs)** and `x`.".into(),
            streaming: true,
        });
        let agent = line(2, &agent).expect("a line");
        assert_eq!(
            (agent.role, agent.text.as_str(), agent.streaming),
            (Role::Agent, "## Done\nSee **the file** and `x`.", true)
        );
        assert!(line(3, &EntryKind::Thought(Thought::default())).is_none());
        let hook = |outcome| {
            EntryKind::Notice(Notice::Hook {
                id: "h".into(),
                name: "Stop".into(),
                event: "Stop".into(),
                output: String::new(),
                exit_code: None,
                outcome,
            })
        };
        assert!(line(3, &hook(HookOutcome::Success)).is_none());
        assert!(line(3, &hook(HookOutcome::Running)).is_none());
        assert_eq!(line(3, &hook(HookOutcome::Error)).map(|l| l.role), Some(Role::Notice));
        let todos = EntryKind::Todos(vec![
            Todo {
                content: "a".into(),
                active_form: None,
                status: TodoStatus::Completed,
            },
            Todo {
                content: "b".into(),
                active_form: Some("Doing b".into()),
                status: TodoStatus::InProgress,
            },
        ]);
        let todos = line(4, &todos).expect("a line");
        assert_eq!(todos.role, Role::Todos);
        assert_eq!(todos.text, "- [x] a\n- [~] Doing b");
        let asked = line(5, &permission(vec![PermissionOption::AllowOnce])).expect("a line");
        assert_eq!((asked.role, asked.id), (Role::Request, 5));
        assert_eq!(
            [step(&ToolStatus::InProgress), step(&ToolStatus::Completed)],
            [Step::Running, Step::Done]
        );
    }

    #[test]
    fn a_message_with_images_counts_them_in_its_last_line() {
        let image = || Attachment::Image {
            name: None,
            media_type: "image/png".into(),
            data: std::sync::Arc::from(&b"png"[..]),
        };
        let message = |text: &str, images: usize| {
            EntryKind::UserMessage(UserMessage {
                text: text.into(),
                attachments: (0..images).map(|_| image()).collect(),
                message_id: None,
                actor: None,
            })
        };
        let text = |kind| line(1, &kind).map(|l| l.text).unwrap_or_default();
        assert_eq!(text(message("", 2)), "📷 2 Bilder");
        assert_eq!(text(message("look", 1)), "look\n📷 1 Bild");
        assert_eq!(text(message("look", 0)), "look");
    }

    #[test]
    fn a_permission_offers_its_options_by_index_and_says_its_command() {
        let kind = permission(vec![
            PermissionOption::AllowOnce,
            PermissionOption::AllowAlways {
                suggestion: 3,
                rule: "Bash(cargo:*)".into(),
                scope: RuleScope::Project,
            },
            PermissionOption::Deny,
        ]);
        let asked = request(9, &kind).expect("a request");
        assert_eq!(
            (asked.entry, asked.kind, asked.detail.as_str()),
            (9, RequestKind::Permission, "cargo test")
        );
        let ids: Vec<_> = asked.choices.iter().map(|c| (c.id.as_str(), c.allows)).collect();
        assert_eq!(ids, [("p0", true), ("p1", true), ("p2", false)]);
        assert!(asked.choices[1].label.contains("Bash(cargo:*)"));
        assert_eq!(reply_of("p2"), Some(Reply::Permission(2)));
    }

    #[test]
    fn questions_and_plans_answer_with_what_their_ids_stand_for() {
        let item = |question: &str| QuestionItem {
            header: None,
            question: question.into(),
            options: vec![
                QuestionOption {
                    label: "yes".into(),
                    description: None,
                },
                QuestionOption {
                    label: "no".into(),
                    description: None,
                },
            ],
            multi_select: false,
        };
        let kind = EntryKind::Question(Question {
            request_id: Some("r".into()),
            tool_call: "t".into(),
            items: vec![item("Tabs?"), item("Tests?")],
            state: RequestState::Pending,
            answered_by: None,
        });
        let asked = request(4, &kind).expect("a request");
        assert_eq!(asked.choices.len(), 4);
        assert_eq!(
            (asked.choices[3].id.as_str(), asked.choices[3].label.as_str()),
            ("q1.1", "Tests?: no")
        );
        assert_eq!(reply_of("q1.1"), Some(Reply::Question { question: 1, option: 1 }));
        assert!(asked.takes_text);
        let questions: Vec<_> = (asked.questions.iter())
            .map(|q| (q.question.as_str(), q.options.len(), q.multi))
            .collect();
        assert_eq!(questions, [("Tabs?", 2, false), ("Tests?", 2, false)]);
        for typed in [TEXT_CHOICE, ANSWERS_CHOICE, CANCEL_CHOICE] {
            assert_eq!(reply_of(typed), None, "{typed} is no button of the card");
        }
        let plan = EntryKind::PlanApproval(PlanApproval {
            request_id: Some("r".into()),
            tool_call: "t".into(),
            plan: "1. do it".into(),
            state: RequestState::Pending,
            answered_by: None,
        });
        let asked = request(5, &plan).expect("a request");
        assert!(asked.questions.is_empty());
        let ids: Vec<_> = asked.choices.iter().map(|c| reply_of(&c.id)).collect();
        assert_eq!(
            ids,
            [
                Some(Reply::Plan(PlanReply::Approve)),
                Some(Reply::Plan(PlanReply::Revise)),
                Some(Reply::Plan(PlanReply::Reject))
            ]
        );
        assert_eq!(reply_of("q1"), None);
        assert_eq!(reply_of("px"), None);
        assert!(request(6, &EntryKind::Todos(Vec::new())).is_none());
    }

    #[test]
    fn a_preview_is_no_card_and_no_line_and_a_request_carries_its_token() {
        let question = |request_id: Option<&str>| {
            EntryKind::Question(Question {
                request_id: request_id.map(Into::into),
                tool_call: "call".into(),
                items: Vec::new(),
                state: RequestState::Pending,
                answered_by: None,
            })
        };
        let plan = EntryKind::PlanApproval(PlanApproval {
            request_id: None,
            tool_call: "plan".into(),
            plan: "1. do it".into(),
            state: RequestState::Pending,
            answered_by: None,
        });
        for preview in [question(None), question(Some("")), plan] {
            assert!(request(1, &preview).is_none(), "{preview:?} is no card");
            assert!(line(1, &preview).is_none(), "{preview:?} is no line");
        }
        let mut thread = Thread::new(ide_thread::ThreadId::from("t1"), "claude", "/work");
        let put = |key: &str, entry| Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: UNIX_EPOCH + std::time::Duration::from_millis(5_000),
            entry,
        };
        thread.apply(put("a", question(None)));
        thread.apply(put("b", question(Some("r1"))));
        thread.apply(put("c", permission(vec![PermissionOption::Deny])));
        thread.apply(Update::Activity(Some(Activity::Compacting)));
        let head = Head {
            session: "s".into(),
            workspace: "w".into(),
            title: "title".into(),
            status: Status::Running,
            reasons: false,
            declinable: vec![2],
            commands: Vec::new(),
        };
        let shown = view(head, &thread);
        let requests: Vec<_> = (shown.requests.iter())
            .map(|r| (r.entry, r.token.clone(), r.declinable))
            .collect();
        assert_eq!(
            requests,
            [
                (2, request_token("t1", 2, "r1", 5_000), true),
                (3, request_token("t1", 3, "r", 5_000), false)
            ]
        );
        assert!(shown.lines.iter().all(|l| l.id != 1), "the preview has no line");
        assert!(shown.compacting);
        thread.apply(Update::Activity(None));
        assert!(!view(shown_head(), &thread).compacting);
    }

    #[test]
    fn a_message_from_the_iphone_names_its_command() {
        let mut thread = Thread::new(ide_thread::ThreadId::from("t1"), "claude", "/work");
        for (key, id) in [("a", "m1"), ("b", "m2")] {
            thread.apply(Update::Put {
                lane: Lane::Main,
                key: Some(key.into()),
                at: UNIX_EPOCH,
                entry: EntryKind::UserMessage(UserMessage {
                    text: "same".into(),
                    attachments: Vec::new(),
                    message_id: Some(id.into()),
                    actor: None,
                }),
            });
        }
        let head = Head {
            commands: vec![("m2".into(), "cmd-7".into())],
            ..shown_head()
        };
        let commands: Vec<_> = (view(head, &thread).lines.into_iter())
            .map(|line| line.command)
            .collect();
        assert_eq!(commands, [None, Some("cmd-7".to_owned())]);
    }

    fn shown_head() -> Head {
        Head {
            session: "s".into(),
            workspace: "w".into(),
            title: String::new(),
            status: Status::Idle,
            reasons: false,
            declinable: Vec::new(),
            commands: Vec::new(),
        }
    }

    #[test]
    fn refusing_for_good_is_its_own_choice() {
        let asked = request(
            1,
            &permission(vec![PermissionOption::Deny, PermissionOption::DenyAlways]),
        )
        .expect("a request");
        let choices: Vec<_> = asked.choices.iter().map(|c| (c.allows, c.always)).collect();
        assert_eq!(choices, [(false, false), (false, true)]);
    }

    #[test]
    fn a_single_question_is_the_title_alone_and_its_answer_follows_it_once_given() {
        let item = QuestionItem {
            header: None,
            question: "Red or blue?".into(),
            options: vec![QuestionOption {
                label: "Blue".into(),
                description: None,
            }],
            multi_select: false,
        };
        let asked = |state| {
            EntryKind::Question(Question {
                request_id: Some("r".into()),
                tool_call: "t".into(),
                items: vec![item.clone()],
                state,
                answered_by: None,
            })
        };
        let pending = request(1, &asked(RequestState::Pending)).expect("a request");
        assert_eq!((pending.title.as_str(), pending.detail.as_str()), ("Red or blue?", ""));
        let answers = vec![ide_thread::Answer {
            question: "Red or blue?".into(),
            answer: "Blue".into(),
        }];
        let answered = asked(RequestState::Decided(Decision::Answered(answers)));
        assert_eq!(line(1, &answered).map(|l| l.text), Some("Red or blue? · Blue".into()));
    }

    #[test]
    fn a_decided_permission_says_how() {
        let decided = |decision| match permission(Vec::new()) {
            EntryKind::PermissionRequest(asked) => EntryKind::PermissionRequest(PermissionRequest {
                state: RequestState::Decided(decision),
                ..asked
            }),
            _ => panic!(),
        };
        let text = |kind| line(1, &kind).map(|l| l.text).unwrap_or_default();
        assert_eq!(
            text(decided(Decision::Allowed {
                always: false,
                edited: false
            })),
            tf("{} erlaubt", &["Bash"])
        );
        assert_eq!(
            text(decided(Decision::Denied {
                message: Some("use b.txt".into())
            })),
            format!("{} · use b.txt", tf("{} abgelehnt", &["Bash"]))
        );
    }
}
