use std::time::SystemTime;

use ide_thread::{EntryId, PermissionRequest, RequestState};
use splat_i18n::tf;

use super::*;

fn permission_entry() -> Entry {
    Entry::new(
        serde_json::from_value::<EntryId>(serde_json::json!(7)).expect("an entry id"),
        SystemTime::UNIX_EPOCH,
        EntryKind::PermissionRequest(PermissionRequest {
            request_id: "req-1".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: Some("Run ls".into()),
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::json!({ "command": "ls" }),
            options: vec![PermissionOption::AllowOnce, PermissionOption::Deny],
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        }),
    )
}

#[test]
fn a_permission_request_offers_its_options_and_takes_them_back() {
    let entry = permission_entry();
    let asked = request(&entry).expect("waits");
    assert_eq!(asked.detail, "ls");
    assert_eq!(
        asked.choices.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["p0", "p1"]
    );
    let given = |choice| Given {
        choice,
        text: Some("no"),
        answers: &[],
    };
    assert!(matches!(
        answer(&entry, "codex", &given("p1")),
        Some(Command::AnswerPermission {
            answer: PermissionReply::Option(1),
            ..
        })
    ));
    assert!(answer(&entry, "codex", &given("p9")).is_none());
    assert!(matches!(
        answer(&entry, "codex", &given(TEXT_CHOICE)),
        Some(Command::AnswerPermission {
            answer: PermissionReply::Deny { .. },
            ..
        })
    ));
    assert!(matches!(
        answer(&entry, "codex", &given(CANCEL_CHOICE)),
        Some(Command::AnswerPermission {
            answer: PermissionReply::Deny {
                reason: None,
                stop: false,
            },
            ..
        })
    ));
    let EntryKind::PermissionRequest(asked) = entry.kind else {
        panic!("a permission request");
    };
    let only_allows = Entry::new(
        entry.id,
        entry.at,
        EntryKind::PermissionRequest(PermissionRequest {
            options: vec![PermissionOption::AllowOnce],
            ..asked
        }),
    );
    assert!(!declinable(&only_allows.kind, "claude"));
    assert!(matches!(
        answer(&only_allows, "claude", &given(CANCEL_CHOICE)),
        Some(Command::AnswerPermission {
            answer: PermissionReply::Dismiss,
            ..
        })
    ));
}

#[test]
fn a_request_s_token_is_the_one_the_mac_would_give() {
    let entry = permission_entry();
    assert_eq!(token("thread", &entry), Some(request_token("thread", 7, "req-1", 0)));
}

fn entry(id: u64, kind: EntryKind) -> Entry {
    Entry::new(
        serde_json::from_value::<EntryId>(serde_json::json!(id)).expect("an entry id"),
        SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(5),
        kind,
    )
}

fn question(request_id: Option<&str>) -> EntryKind {
    EntryKind::Question(ide_thread::Question {
        request_id: request_id.map(str::to_owned),
        tool_call: "call-q".into(),
        items: vec![
            ide_thread::QuestionItem {
                header: Some("Lang".into()),
                question: "Which language?".into(),
                options: vec![ide_thread::QuestionOption {
                    label: "Rust".into(),
                    description: Some("fast".into()),
                }],
                multi_select: false,
            },
            ide_thread::QuestionItem {
                header: None,
                question: "Why?".into(),
                options: Vec::new(),
                multi_select: true,
            },
        ],
        state: RequestState::Pending,
        answered_by: None,
    })
}

fn plan(request_id: Option<&str>) -> EntryKind {
    EntryKind::PlanApproval(ide_thread::PlanApproval {
        request_id: request_id.map(str::to_owned),
        tool_call: "call-p".into(),
        plan: "1. build\n2. test".into(),
        state: RequestState::Pending,
        answered_by: None,
    })
}

fn put(thread: &mut Thread, kind: EntryKind) {
    thread.apply(ide_thread::Update::Put {
        lane: Lane::Main,
        key: None,
        at: SystemTime::UNIX_EPOCH,
        entry: kind,
    });
}

fn image() -> Attachment {
    Attachment::Image {
        name: None,
        media_type: "image/png".into(),
        data: std::sync::Arc::from(&b"png"[..]),
    }
}

fn todo(content: &str, active: Option<&str>, status: TodoStatus) -> ide_thread::Todo {
    ide_thread::Todo {
        content: content.into(),
        active_form: active.map(str::to_owned),
        status,
    }
}

/// A thread with one entry of every kind in its main lane.
fn busy_thread() -> Thread {
    let mut thread = Thread::new(ide_thread::ThreadId::new(), "claude", "/w/app");
    thread.apply(ide_thread::Update::Title("Fix the build".into()));
    put(
        &mut thread,
        EntryKind::UserMessage(UserMessage {
            text: "look".into(),
            attachments: vec![image(), image()],
            message_id: None,
            actor: None,
        }),
    );
    put(
        &mut thread,
        EntryKind::AgentMessage(ide_thread::AgentMessage {
            markdown: "On it".into(),
            streaming: true,
        }),
    );
    put(&mut thread, EntryKind::Thought(ide_thread::Thought::default()));
    put(
        &mut thread,
        EntryKind::Thought(ide_thread::Thought {
            text: "hmm".into(),
            duration: None,
            streaming: false,
        }),
    );
    let mut call = ide_thread::ToolCall::new("call-1", "Bash", ide_thread::ToolKind::Execute);
    call.status = ToolStatus::InProgress;
    put(&mut thread, EntryKind::ToolCall(call));
    put(
        &mut thread,
        EntryKind::Todos(vec![
            todo("a", None, TodoStatus::Completed),
            todo("b", Some("Doing b"), TodoStatus::InProgress),
            todo("c", None, TodoStatus::Pending),
        ]),
    );
    put(&mut thread, question(None));
    put(
        &mut thread,
        EntryKind::Notice(ide_thread::Notice::Compaction {
            manual: true,
            tokens_before: 10,
            tokens_after: None,
        }),
    );
    put(&mut thread, permission_entry().kind);
    put(&mut thread, question(Some("q-1")));
    put(&mut thread, plan(Some("p-1")));
    thread
}

#[test]
fn the_view_shows_the_main_lane_without_empty_thoughts_previews_or_notices() {
    let thread = busy_thread();
    let shown = view("s1", "w1", &thread);
    assert_eq!((shown.session.as_str(), shown.workspace.as_str()), ("s1", "w1"));
    assert_eq!(shown.title, "Fix the build");
    assert_eq!(shown.agent, "claude");
    assert_eq!(shown.status, Status::Idle);
    assert!(!shown.compacting);
    let roles: Vec<Role> = shown.lines.iter().map(|line| line.role).collect();
    assert_eq!(
        roles,
        [
            Role::User,
            Role::Agent,
            Role::Thought,
            Role::Tool,
            Role::Todos,
            Role::Request,
            Role::Request,
            Role::Request
        ]
    );
    let images = tf("{} Bilder", &[&2.to_string()]);
    assert_eq!(shown.lines[0].text, ide_companion::with_images("look", &images));
    assert!(shown.lines[1].streaming);
    assert_eq!(shown.lines[2].text, "hmm");
    assert_eq!(shown.lines[3].tool, Some(Step::Running));
    assert_eq!(shown.lines[4].text, "- [x] a\n- [~] Doing b\n- [ ] c");
    assert_eq!(shown.lines[5].text, "Run ls");
    assert_eq!(shown.lines[6].text, "Which language?");
    assert_eq!(shown.lines[7].text, t("Plan annehmen?"));
}

#[test]
fn the_requests_that_wait_carry_their_choices_questions_and_tokens() {
    let thread = busy_thread();
    let shown = view("s1", "w1", &thread);
    let kinds: Vec<RequestKind> = shown.requests.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        [RequestKind::Permission, RequestKind::Question, RequestKind::Plan]
    );
    assert!(shown.requests.iter().all(|r| !r.token.is_empty() && r.takes_text));
    assert_eq!(
        shown.requests.iter().map(|r| r.declinable).collect::<Vec<_>>(),
        [true, true, thread.agent() == "claude"],
        "the close button declines what the agent hears as declined with its turn going on"
    );
    let asked = &shown.requests[1];
    assert_eq!(asked.questions.len(), 2);
    assert_eq!(asked.questions[0].header.as_deref(), Some("Lang"));
    assert_eq!(asked.questions[0].options[0].label, "Rust");
    assert!(asked.questions[1].multi);
    let planned = &shown.requests[2];
    assert_eq!(planned.detail, "1. build\n2. test");
    assert_eq!(
        planned
            .choices
            .iter()
            .map(|c| (c.id.as_str(), c.allows))
            .collect::<Vec<_>>(),
        [("approve", true), ("reject", false)]
    );
}

#[test]
fn a_thread_that_waits_or_compacts_shows_so() {
    let mut thread = Thread::new(ide_thread::ThreadId::new(), "codex", "/w");
    thread.apply(ide_thread::Update::Status(ide_thread::Status::RequiresAction));
    assert_eq!(status(&thread), Status::Waiting);
    thread.apply(ide_thread::Update::Status(ide_thread::Status::Running));
    assert_eq!(status(&thread), Status::Running);
    thread.apply(ide_thread::Update::Status(ide_thread::Status::Idle));
    assert_eq!(status(&thread), Status::Idle);
    thread.apply(ide_thread::Update::Activity(Some(Activity::Compacting)));
    assert_eq!(status(&thread), Status::Running, "compacting keeps it busy");
    assert!(view("s", "w", &thread).compacting);
}

fn item(id: &str, kind: BackgroundKind, status: TaskStatus, ambient: bool) -> BackgroundItem {
    BackgroundItem {
        id: id.into(),
        kind,
        label: format!("task {id}"),
        status,
        started: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(1_500)),
        ended: None,
        tool_call: None,
        parent: None,
        output: ide_thread::OutputTail::default(),
        is_backgrounded: true,
        ambient,
    }
}

#[test]
fn background_tasks_are_listed_without_the_ambient_ones() {
    let mut thread = Thread::new(ide_thread::ThreadId::new(), "claude", "/w");
    thread.apply(ide_thread::Update::Background(vec![
        item("1", BackgroundKind::Shell, TaskStatus::Pending, false),
        item("2", BackgroundKind::Monitor, TaskStatus::Running, false),
        item("3", BackgroundKind::Subagent, TaskStatus::Paused, false),
        item("4", BackgroundKind::Workflow, TaskStatus::Completed, false),
        item("5", BackgroundKind::Other("x".into()), TaskStatus::Failed, false),
        item("6", BackgroundKind::Shell, TaskStatus::Stopped, false),
        item("7", BackgroundKind::Shell, TaskStatus::Running, true),
    ]));
    let tasks = view("s", "w", &thread).tasks;
    let listed: Vec<(&str, TaskKind, TaskState)> = tasks
        .iter()
        .map(|task| (task.id.as_str(), task.kind, task.state))
        .collect();
    assert_eq!(
        listed,
        [
            ("1", TaskKind::Shell, TaskState::Pending),
            ("2", TaskKind::Monitor, TaskState::Running),
            ("3", TaskKind::Subagent, TaskState::Paused),
            ("4", TaskKind::Workflow, TaskState::Completed),
            ("5", TaskKind::Other, TaskState::Failed),
            ("6", TaskKind::Shell, TaskState::Stopped),
        ]
    );
    assert_eq!(tasks[0].started, Some(1_500));
    assert_eq!(tasks[0].ended, None);
    assert_eq!(tasks[0].label, "task 1");
}

#[test]
fn a_thread_whose_turn_ended_works_while_its_background_agents_run() {
    let mut thread = Thread::new(ide_thread::ThreadId::new(), "claude", "/w");
    thread.apply(ide_thread::Update::Background(vec![
        item("1", BackgroundKind::Subagent, TaskStatus::Running, false),
        item("2", BackgroundKind::Shell, TaskStatus::Running, true),
    ]));
    assert_eq!(status(&thread), Status::Running);
    thread.apply(ide_thread::Update::Background(vec![item(
        "1",
        BackgroundKind::Subagent,
        TaskStatus::Completed,
        false,
    )]));
    assert_eq!(status(&thread), Status::Idle, "ended work leaves it idle");
}

#[test]
fn one_image_is_counted_in_the_singular_and_none_leaves_the_text() {
    let one = UserMessage {
        text: "see".into(),
        attachments: vec![image()],
        message_id: None,
        actor: None,
    };
    assert_eq!(user_text(&one), ide_companion::with_images("see", t("1 Bild")));
    let plain = UserMessage {
        text: "plain".into(),
        attachments: Vec::new(),
        message_id: None,
        actor: None,
    };
    assert_eq!(user_text(&plain), "plain");
}

#[test]
fn every_permission_option_becomes_a_choice() {
    let options = [
        PermissionOption::AllowOnce,
        PermissionOption::AllowAlways {
            suggestion: 0,
            rule: "Bash(ls)".into(),
            scope: ide_thread::RuleScope::Project,
        },
        PermissionOption::Deny,
        PermissionOption::DenyAlways,
    ];
    let choices: Vec<Choice> = options
        .iter()
        .enumerate()
        .filter_map(|(n, o)| permission(n, o))
        .collect();
    assert_eq!(
        choices
            .iter()
            .map(|c| (c.id.as_str(), c.allows, c.always))
            .collect::<Vec<_>>(),
        [
            ("p0", true, false),
            ("p1", true, true),
            ("p2", false, false),
            ("p3", false, true)
        ]
    );
    assert_eq!(choices[1].label, tf("Immer erlauben: {}", &["Bash(ls)"]));
}

#[test]
fn a_permission_without_a_command_or_title_shows_its_description_and_tool() {
    let mut entry = permission_entry();
    if let EntryKind::PermissionRequest(asked) = &mut entry.kind {
        asked.title = None;
        asked.input = serde_json::Value::Null;
        asked.description = Some("Lists files".into());
    }
    let asked = request(&entry).expect("waits");
    assert_eq!(asked.title, "Bash");
    assert_eq!(asked.detail, "Lists files");
    assert_eq!(asked.entry, 7);
}

#[test]
fn a_request_that_does_not_wait_offers_nothing() {
    assert!(request(&entry(1, question(None))).is_none());
    let mut decided = permission_entry();
    if let EntryKind::PermissionRequest(asked) = &mut decided.kind {
        asked.state = RequestState::Withdrawn;
    }
    assert!(request(&decided).is_none());
    assert!(token("t", &entry(1, question(None))).is_none());
    assert!(token("t", &entry(1, question(Some("")))).is_none());
}

fn given<'a>(choice: &'a str, text: Option<&'a str>, answers: &'a [String]) -> Given<'a> {
    Given { choice, text, answers }
}

#[test]
fn questions_take_the_answers_or_one_text() {
    let asked = entry(3, question(Some("q-1")));
    let answers = ["Rust".to_owned(), "speed".to_owned()];
    let Some(Command::AnswerQuestions { request, answers }) =
        answer(&asked, "codex", &given(ANSWERS_CHOICE, None, &answers))
    else {
        panic!("no answers");
    };
    assert_eq!(request, "q-1");
    assert_eq!(
        answers
            .iter()
            .map(|a| (a.question.as_str(), a.answer.as_str()))
            .collect::<Vec<_>>(),
        [("Which language?", "Rust"), ("Why?", "speed")]
    );
    let Some(Command::AnswerQuestions { answers, .. }) = answer(&asked, "codex", &given(TEXT_CHOICE, Some("Go"), &[]))
    else {
        panic!("no text answer");
    };
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].answer, "Go");
    assert!(answer(&asked, "codex", &given(TEXT_CHOICE, None, &[])).is_none());
    assert!(answer(&asked, "codex", &given("p0", None, &[])).is_none());
    assert!(answer(&entry(3, question(None)), "codex", &given(ANSWERS_CHOICE, None, &[])).is_none());
}

#[test]
fn a_plan_is_approved_rejected_or_revised() {
    let asked = entry(4, plan(Some("p-1")));
    let reply = |choice, text| match answer(&asked, "codex", &given(choice, text, &[])) {
        Some(Command::AnswerPlan { request, answer }) => {
            assert_eq!(request, "p-1");
            Some(answer)
        }
        _ => None,
    };
    assert!(matches!(reply("approve", None), Some(PlanAnswer::Approve)));
    assert!(matches!(reply("reject", None), Some(PlanAnswer::Reject)));
    assert!(matches!(reply(CANCEL_CHOICE, None), Some(PlanAnswer::Reject)));
    assert!(matches!(
        reply(TEXT_CHOICE, Some("smaller")),
        Some(PlanAnswer::Revise(Some(text))) if text == "smaller"
    ));
    assert!(reply("p0", None).is_none());
    assert!(matches!(
        answer(&asked, "claude", &given(CANCEL_CHOICE, None, &[])),
        Some(Command::AnswerPlan {
            answer: PlanAnswer::Revise(None),
            ..
        })
    ));
}

#[test]
fn a_declined_question_tells_the_agent_for_each_of_its_questions() {
    let asked = entry(3, question(Some("q-1")));
    let Some(Command::AnswerQuestions { answers, .. }) = answer(&asked, "codex", &given(CANCEL_CHOICE, None, &[]))
    else {
        panic!("not declined");
    };
    assert_eq!(answers.len(), 2);
    assert!(answers.iter().all(|a| a.answer == DECLINED_ANSWER));
}

#[test]
fn a_warning_of_the_session_is_a_line_so_the_user_can_stop_once_more() {
    let mut thread = Thread::new(ide_thread::ThreadId::from("t"), "claude", "/work");
    for (level, text) in [(InfoLevel::Notice, "quiet"), (InfoLevel::Warning, "stop once more")] {
        let text = text.into();
        put(&mut thread, EntryKind::Notice(Notice::Info { level, text }));
    }
    let lines: Vec<_> = (view("s", "w", &thread).lines.into_iter())
        .map(|line| (line.role, line.text))
        .collect();
    assert_eq!(lines, [(Role::Notice, "stop once more".to_owned())]);
}

#[test]
fn an_entry_or_notice_of_a_newer_version_is_a_neutral_line_that_asks_for_nothing() {
    let mut thread = Thread::new(ide_thread::ThreadId::from("t"), "claude", "/work");
    for newer in [r#"{"hologram":{"depth":3}}"#, r#"{"notice":{"foreseen":7}}"#] {
        put(&mut thread, serde_json::from_str(newer).expect("an entry"));
    }
    let shown = view("s", "w", &thread);
    let text = "Dieser Eintrag braucht eine neuere Version der App.".to_owned();
    let lines: Vec<_> = (shown.lines.into_iter()).map(|line| (line.role, line.text)).collect();
    assert_eq!(lines, [(Role::Notice, text.clone()), (Role::Notice, text)]);
    assert!(shown.requests.is_empty());
}

#[test]
fn speech_refuses_a_permission_and_gives_none_that_is_not_only_for_reading() {
    let thread = Thread::new(ide_thread::ThreadId::from("t"), "claude", "/w");
    let entry = permission_entry();
    let takes = |choice| {
        let given = Given {
            choice,
            text: Some("no"),
            answers: &[],
        };
        takes_spoken(&thread, &entry, &given)
    };
    assert!(takes("p1"));
    for barred in ["p0", "p9", TEXT_CHOICE, CANCEL_CHOICE] {
        assert!(!takes(barred), "{barred}");
    }
}

#[test]
fn a_question_of_the_app_shows_what_it_says_and_what_is_typed() {
    let mut entry = permission_entry();
    if let EntryKind::PermissionRequest(asked) = &mut entry.kind {
        asked.request_id = format!("{}1", ide_thread::APP_REQUEST);
        asked.description = Some("Fenster: Einkauf".into());
    }
    assert_eq!(request(&entry).expect("waits").detail, "Fenster: Einkauf\n\nls");
}
