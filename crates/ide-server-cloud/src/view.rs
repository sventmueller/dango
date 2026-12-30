//! An agent thread of the server as the iPhone reads it, and the iPhone's answers to its requests as session commands;
//! a plainer copy of what `ide-ui-companion` does on the Mac, as the server has no AppKit.

use std::time::{SystemTime, UNIX_EPOCH};

use ide_companion::{
    ANSWERS_CHOICE, Asked, CANCEL_CHOICE, Choice, Line, Offered, Request, RequestKind, Role, Status, Step, TEXT_CHOICE,
    Task, TaskKind, TaskState, ThreadView, request_token,
};
use ide_session::{Command, PermissionReply, PlanAnswer};
use ide_thread::{
    Activity, Answer, Attachment, BackgroundItem, BackgroundKind, DECLINED_ANSWER, Entry, EntryKind, InfoLevel, Lane,
    Notice, PermissionOption, TaskStatus, Thread, TodoStatus, ToolStatus, UserMessage,
};
use splat_i18n::t;

pub use ide_server_agents::shown_user_text;

/// How much of a request's detail, such as a plan, the iPhone gets.
const DETAIL_CHARS: usize = 20_000;
/// How many background tasks the iPhone gets, running ones first.
const TASKS: usize = 30;

/// Where `thread` stands, as the iPhone shows it.
pub fn status(thread: &Thread) -> Status {
    match thread.status() {
        ide_thread::Status::RequiresAction => Status::Waiting,
        ide_thread::Status::Running => Status::Running,
        ide_thread::Status::Idle if thread.busy() || ide_agent_host::finish::delegates(thread) => Status::Running,
        ide_thread::Status::Idle => Status::Idle,
    }
}

/// `thread` as session `session` of workspace `workspace`, with its main lane and the requests that wait.
pub fn view(session: &str, workspace: &str, thread: &Thread) -> ThreadView {
    let id = thread.id().to_string();
    ThreadView {
        session: session.to_owned(),
        workspace: workspace.to_owned(),
        title: thread.title().to_owned(),
        agent: thread.agent().to_owned(),
        status: status(thread),
        lines: (thread.entries(&Lane::Main).iter())
            .filter_map(|entry| {
                let below = ide_agent_host::pictures::below(thread, &entry.kind);
                line(entry.id.get(), &entry.kind).map(|line| Line { below, ..line })
            })
            .collect(),
        requests: (thread.pending_requests().into_iter())
            .filter_map(|entry| {
                let mut asked = request(entry)?;
                asked.token = token(&id, entry)?;
                asked.declinable = declinable(&entry.kind, thread.agent());
                asked.reads = ide_agent_host::spoken::only_reads(thread, &entry.kind);
                Some(asked)
            })
            .collect(),
        compacting: thread.activity() == Some(Activity::Compacting),
        tasks: (thread.background().iter())
            .filter(|item| !item.ambient)
            .take(TASKS)
            .map(task)
            .collect(),
        ..ThreadView::default()
    }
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

/// What the user wrote, with a last line that counts the images, so a message of images alone shows too, and one for
/// what this version cannot read.
fn user_text(message: &UserMessage) -> String {
    let images = (message.attachments.iter())
        .filter(|attachment| matches!(attachment, Attachment::Image { .. }))
        .count();
    let text = shown_user_text(&message.text, images);
    if (message.attachments.iter()).any(|attachment| matches!(attachment, Attachment::Unknown(_))) {
        let note = t("Dieser Eintrag braucht eine neuere Version der App.");
        [text.as_str(), note]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        text
    }
}

/// A to-do list as the iPhone draws it, a checklist.
fn todos(todos: &[ide_thread::Todo]) -> String {
    (todos.iter())
        .map(|todo| match todo.status {
            TodoStatus::Completed => format!("- [x] {}", todo.content),
            TodoStatus::InProgress => format!("- [~] {}", todo.active_form.as_deref().unwrap_or(&todo.content)),
            _ => format!("- [ ] {}", todo.content),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The token of request `entry` of the thread with id `thread`, as the Mac computes it, so answers stay bound.
pub fn token(thread: &str, entry: &Entry) -> Option<String> {
    let request_id = request_id(&entry.kind).filter(|id| !id.is_empty())?;
    let at = (entry.at.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default();
    Some(request_token(thread, entry.id.get(), request_id, at))
}

fn request_id(kind: &EntryKind) -> Option<&str> {
    match kind {
        EntryKind::PermissionRequest(asked) => Some(asked.request_id.as_str()),
        EntryKind::Question(asked) => asked.request_id.as_deref(),
        EntryKind::PlanApproval(plan) => plan.request_id.as_deref(),
        _ => None,
    }
}

fn line(id: u64, kind: &EntryKind) -> Option<Line> {
    let (role, text, tool, streaming) = match kind {
        EntryKind::UserMessage(message) => (Role::User, user_text(message), None, false),
        EntryKind::AgentMessage(message) => (Role::Agent, message.markdown.to_string(), None, message.streaming),
        EntryKind::Thought(thought) if thought.text.trim().is_empty() => return None,
        EntryKind::Thought(thought) => (Role::Thought, thought.text.to_string(), None, thought.streaming),
        EntryKind::ToolCall(call) => (Role::Tool, call.title.clone(), Some(step(&call.status)), false),
        kind if kind.is_preview() => return None,
        EntryKind::PermissionRequest(_) | EntryKind::Question(_) | EntryKind::PlanApproval(_) => {
            (Role::Request, title(kind), None, false)
        }
        EntryKind::Todos(list) => (Role::Todos, todos(list), None, false),
        EntryKind::Notice(Notice::Info {
            level: InfoLevel::Warning,
            text,
        }) => (Role::Notice, text.clone(), None, false),
        EntryKind::Unknown(_) | EntryKind::Notice(Notice::Unknown(_)) => {
            let text = t("Dieser Eintrag braucht eine neuere Version der App.");
            (Role::Notice, text.to_owned(), None, false)
        }
        EntryKind::Notice(_) => return None,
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

fn step(status: &ToolStatus) -> Step {
    match status {
        ToolStatus::Pending => Step::Pending,
        ToolStatus::InProgress | ToolStatus::Unknown(_) => Step::Running,
        ToolStatus::Completed => Step::Done,
        ToolStatus::Failed => Step::Failed,
    }
}

fn title(kind: &EntryKind) -> String {
    match kind {
        EntryKind::PermissionRequest(asked) => asked.title.clone().unwrap_or_else(|| asked.tool_name.clone()),
        EntryKind::Question(asked) => asked
            .items
            .first()
            .map(|item| item.question.clone())
            .unwrap_or_default(),
        EntryKind::PlanApproval(_) => splat_i18n::t("Plan annehmen?").to_owned(),
        _ => String::new(),
    }
}

fn request(entry: &Entry) -> Option<Request> {
    let kind = &entry.kind;
    if !kind.waits_for_answer() {
        return None;
    }
    let (kind_of, detail, choices, questions) = match kind {
        EntryKind::PermissionRequest(asked) => {
            let command = asked.input.get("command").and_then(|c| c.as_str());
            let detail = match (command, asked.description.as_deref()) {
                // What the app asks is only whole with both.
                (Some(command), Some(description)) if asked.is_of_app() => format!("{description}\n\n{command}"),
                (Some(text), _) | (None, Some(text)) => text.to_owned(),
                (None, None) => String::new(),
            };
            let choices = asked
                .options
                .iter()
                .enumerate()
                .filter_map(|(n, option)| permission(n, option));
            (RequestKind::Permission, detail, choices.collect(), Vec::new())
        }
        EntryKind::Question(asked) => {
            let questions = (asked.items.iter())
                .map(|item| Asked {
                    question: item.question.clone(),
                    header: item.header.clone(),
                    options: (item.options.iter())
                        .map(|option| Offered {
                            label: option.label.clone(),
                            description: option.description.clone(),
                        })
                        .collect(),
                    multi: item.multi_select,
                })
                .collect();
            (RequestKind::Question, String::new(), Vec::new(), questions)
        }
        EntryKind::PlanApproval(plan) => (
            RequestKind::Plan,
            plan.plan.clone(),
            vec![
                choice("approve", splat_i18n::t("Plan annehmen"), true),
                choice("reject", splat_i18n::t("Plan ablehnen"), false),
            ],
            Vec::new(),
        ),
        _ => return None,
    };
    Some(Request {
        entry: entry.id.get(),
        kind: kind_of,
        title: title(kind),
        detail: detail.chars().take(DETAIL_CHARS).collect(),
        choices,
        takes_text: true,
        questions,
        token: String::new(),
        declinable: false,
        reads: false,
    })
}

/// Option `n` of a permission request, `None` for one this version cannot read, which nobody can give here.
fn permission(n: usize, option: &PermissionOption) -> Option<Choice> {
    let (label, allows, always) = match option {
        PermissionOption::AllowOnce => (splat_i18n::t("Einmal erlauben").to_owned(), true, false),
        PermissionOption::AllowAlways { rule, .. } => (splat_i18n::tf("Immer erlauben: {}", &[rule]), true, true),
        PermissionOption::Deny => (splat_i18n::t("Ablehnen").to_owned(), false, false),
        PermissionOption::DenyAlways => (splat_i18n::t("Immer ablehnen").to_owned(), false, true),
        PermissionOption::Unknown(_) => return None,
    };
    Some(Choice {
        id: format!("p{n}"),
        label,
        allows,
        always,
    })
}

fn choice(id: &str, label: &str, allows: bool) -> Choice {
    Choice {
        id: id.to_owned(),
        label: label.to_owned(),
        allows,
        always: false,
    }
}

/// Whether the iPhone's close button can decline a request of `kind` from agent `agent` with the turn going on, as
/// on the Mac: a question always, a permission that offers a refusal, Claude's plan, which goes back to planning.
fn declinable(kind: &EntryKind, agent: &str) -> bool {
    match kind {
        EntryKind::Question(_) => true,
        EntryKind::PermissionRequest(asked) => asked.options.contains(&PermissionOption::Deny),
        EntryKind::PlanApproval(_) => agent == "claude",
        _ => false,
    }
}

/// An answer of the iPhone as its command names it.
pub struct Given<'a> {
    pub choice: &'a str,
    pub text: Option<&'a str>,
    pub answers: &'a [String],
}

/// Whether speech may give `given` to request `entry` of `thread`.
pub(crate) fn takes_spoken(thread: &Thread, entry: &Entry, given: &Given<'_>) -> bool {
    request(entry).is_some_and(|mut asked| {
        asked.reads = ide_agent_host::spoken::only_reads(thread, &entry.kind);
        ide_companion::spoken::takes_answer(&asked, given.choice, given.answers)
    })
}

/// The session command that gives `given` to request `entry` of agent `agent`, `None` when the answer does not fit the
/// request.
pub fn answer(entry: &Entry, agent: &str, given: &Given<'_>) -> Option<Command> {
    let request = request_id(&entry.kind)?.to_owned();
    if given.choice == CANCEL_CHOICE && declinable(&entry.kind, agent) {
        return Some(decline(&entry.kind, request));
    }
    match (&entry.kind, given.choice) {
        (EntryKind::PermissionRequest(_), CANCEL_CHOICE) => Some(Command::AnswerPermission {
            request,
            answer: PermissionReply::Dismiss,
        }),
        (EntryKind::PermissionRequest(_), TEXT_CHOICE) => Some(Command::AnswerPermission {
            request,
            answer: PermissionReply::deny(given.text.map(str::to_owned)),
        }),
        (EntryKind::PermissionRequest(asked), choice) => {
            let option: usize = choice.strip_prefix('p')?.parse().ok()?;
            permission(option, asked.options.get(option)?)?;
            Some(Command::AnswerPermission {
                request,
                answer: PermissionReply::Option(option),
            })
        }
        (EntryKind::Question(asked), ANSWERS_CHOICE) => {
            let answers = (asked.items.iter().zip(given.answers))
                .map(|(item, answer)| Answer {
                    question: item.question.clone(),
                    answer: answer.clone(),
                })
                .collect();
            Some(Command::AnswerQuestions { request, answers })
        }
        (EntryKind::Question(asked), TEXT_CHOICE) => {
            let item = asked.items.first()?;
            Some(Command::AnswerQuestions {
                request,
                answers: vec![Answer {
                    question: item.question.clone(),
                    answer: given.text?.to_owned(),
                }],
            })
        }
        (EntryKind::PlanApproval(_), "approve") => Some(Command::AnswerPlan {
            request,
            answer: PlanAnswer::Approve,
        }),
        (EntryKind::PlanApproval(_), "reject" | CANCEL_CHOICE) => Some(Command::AnswerPlan {
            request,
            answer: PlanAnswer::Reject,
        }),
        (EntryKind::PlanApproval(_), TEXT_CHOICE) => Some(Command::AnswerPlan {
            request,
            answer: PlanAnswer::Revise(given.text.map(str::to_owned)),
        }),
        _ => None,
    }
}

/// The command that declines request `request` of `kind` so that the agent's turn goes on.
fn decline(kind: &EntryKind, request: String) -> Command {
    match kind {
        EntryKind::Question(asked) => Command::AnswerQuestions {
            request,
            answers: (asked.items.iter())
                .map(|item| Answer {
                    question: item.question.clone(),
                    answer: DECLINED_ANSWER.to_owned(),
                })
                .collect(),
        },
        EntryKind::PlanApproval(_) => Command::AnswerPlan {
            request,
            answer: PlanAnswer::Revise(None),
        },
        _ => Command::AnswerPermission {
            request,
            answer: PermissionReply::deny(None),
        },
    }
}

#[cfg(test)]
mod tests;
