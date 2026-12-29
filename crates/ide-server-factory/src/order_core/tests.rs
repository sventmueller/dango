use ide_factory::event::{BaseRef, Event};
use ide_factory::ids::{BranchName, CommitHash};
use ide_factory::log::{LOG_VERSION, LogEntry};
use ide_factory::{Asked, Stamp};

use super::*;

/// Order `o-1` after its creation and `events`.
fn order(events: Vec<Event>) -> Order {
    let created = Event::Created {
        title: "CSV".into(),
        goal: "Export CSV".into(),
        criteria: Vec::new(),
        options: Default::default(),
        base: BaseRef {
            branch: Some(BranchName::new("main")),
            commit: Some(CommitHash::new("abc")),
        },
        stage: Default::default(),
    };
    let entries: Vec<LogEntry> = std::iter::once(created)
        .chain(events)
        .enumerate()
        .map(|(seq, event)| LogEntry {
            v: LOG_VERSION,
            order: OrderId("o-1".into()),
            seq: seq as u64,
            at: Stamp::default(),
            event,
        })
        .collect();
    Order::replay(&entries).unwrap_or_else(|| panic!("the log begins with the creation"))
}

fn waiting(reason: WaitReason) -> Order {
    order(vec![Event::Condition {
        condition: Condition::Waiting(reason),
    }])
}

fn asked(request: &str, text: &str, tool: Option<&str>) -> Order {
    waiting(WaitReason::Question {
        request: RequestId(request.into()),
        asked: Asked {
            text: text.into(),
            tool: tool.map(str::to_owned),
        },
    })
}

fn id() -> OrderId {
    OrderId("o-1".into())
}

fn refused(result: Result<Command, Explained>) -> bool {
    matches!(result, Err(Explained(why)) if why == no_request())
}

#[test]
fn a_draft_is_listed_as_an_order_by_an_id_no_order_takes() {
    let mut draft = Draft::new("d-5", 1);
    draft.set_texts("Export", "Export the table.");
    let session = draft_session(&draft, "w");
    assert_eq!(session.id, "w-order-d-5");
    assert_eq!(session.kind, Kind::Order);
    assert_eq!(session.status, Status::Idle);
    assert_eq!(session.title, "Export");
    assert_eq!(session.detail, t("Entwurf"));
}

#[test]
fn the_iphones_edit_keeps_the_texts_and_drops_empty_criteria() {
    let edit = DraftEdit {
        title: "  Export  ".into(),
        description: "Export the table.".into(),
        criteria: vec![" CSV ".into(), "  ".into(), "Header".into()],
        planned: false,
    };
    let draft = edited(Draft::new("d-1", 1), &edit);
    assert_eq!(draft.title(), "Export");
    assert_eq!(draft.description(), "Export the table.");
    assert_eq!(draft.criteria(), ["CSV", "Header"]);
    let cx = ide_leitstand::model::draft::DraftContext::default();
    assert_eq!(draft.flow(&cx), Flow::Direct);
    let mut single = Draft::new("d-2", 1);
    single.set_flow(Flow::Single);
    assert_eq!(edited(single, &edit).flow(&cx), Flow::Single);
}

#[test]
fn a_draft_shows_what_the_iphone_may_change_and_nothing_an_order_does() {
    let mut draft = Draft::new("d-1", 1);
    draft.set_texts("Export", "Export the table.");
    draft.set_criteria(vec!["CSV".into()]);
    let view = draft_view(&Leitstand::default(), Path::new("/w"), &draft);
    assert_eq!(
        (view.title.as_str(), view.description.as_str()),
        ("Export", "Export the table.")
    );
    assert_eq!(view.criteria, ["CSV"]);
    assert!(view.actions.is_empty() && view.requests.is_empty());
    let shown = view.draft.unwrap_or_default();
    assert!(
        !shown.can_plan && !shown.planned,
        "a folder without a runtime cannot plan"
    );
    assert_eq!(shown.startable, draft.can_start(&Default::default()));
}

#[test]
fn a_draft_with_services_can_only_be_deleted_from_the_iphone() {
    use ide_factory::services::{OrderServices, ServiceUse};
    let mut draft = Draft::new("d-1", 1);
    draft.set_flow(Flow::Single);
    draft.set_services(Some(OrderServices {
        agent: "claude".into(),
        model: "m".into(),
        uses: vec![ServiceUse {
            connection: "c".into(),
            action: "list".into(),
        }],
        agreed: String::new(),
    }));
    let (leitstand, root) = (Leitstand::default(), Path::new("/w"));
    let edit = DraftEdit::default();
    for act in [OrderAct::EditDraft(edit.clone()), OrderAct::StartDraft(edit)] {
        assert!(draft_act(&leitstand, root, draft.clone(), &act).is_err());
    }
    assert!(draft_act(&leitstand, root, draft.clone(), &OrderAct::Delete).is_ok());
    assert!(!draft_view(&leitstand, root, &draft).draft.unwrap().startable);
}

#[test]
fn a_started_order_is_no_draft_to_edit_any_more() {
    let edit = DraftEdit::default();
    for act in [OrderAct::EditDraft(edit.clone()), OrderAct::StartDraft(edit)] {
        assert!(command_of(&order(Vec::new()), &act, None).is_err());
    }
}

#[test]
fn a_running_order_asks_nothing() {
    assert!(requests_of(&order(Vec::new())).is_empty());
    assert!(requests_of(&waiting(WaitReason::SpecApproval)).is_empty());
}

#[test]
fn a_question_is_asked_in_its_own_words_and_a_permission_names_its_tool() {
    assert_eq!(
        requests_of(&asked("r1", "Which format?", None)),
        vec![OrderRequest {
            id: "r1".into(),
            permission: false,
            text: "Which format?".into(),
        }]
    );
    assert_eq!(
        requests_of(&asked("r2", "rm -rf target", Some("Bash"))),
        vec![OrderRequest {
            id: "r2".into(),
            permission: true,
            text: "Bash: rm -rf target".into(),
        }]
    );
    assert_eq!(
        requests_of(&asked("r3", "", Some("WebFetch")))[0].text,
        "WebFetch",
        "a permission without input names only its tool"
    );
}

#[test]
fn the_planners_questions_are_one_request_with_every_question() {
    let o = waiting(WaitReason::Clarification {
        questions: vec!["Which columns?".into(), "Which separator?".into()],
    });
    assert_eq!(
        requests_of(&o),
        vec![OrderRequest {
            id: QUESTIONS.into(),
            permission: false,
            text: "Which columns?\n\nWhich separator?".into(),
        }]
    );
}

#[test]
fn each_act_becomes_the_command_the_macs_order_tab_sends() {
    let o = order(Vec::new());
    let cases = [
        (OrderAct::Approve, Command::Approve(id())),
        (
            OrderAct::Comment("more".into()),
            Command::CommentSpec {
                order: id(),
                text: "more".into(),
            },
        ),
        (
            OrderAct::Back("again".into()),
            Command::BackToBuilder {
                order: id(),
                text: "again".into(),
            },
        ),
        (OrderAct::DiffOpened, Command::DiffOpened(id())),
        (
            OrderAct::Accept {
                fingerprint: "f".into(),
            },
            Command::Accept {
                order: id(),
                fingerprint: Fingerprint::new("f"),
                rejected: Vec::new(),
            },
        ),
        (OrderAct::Continue, Command::Continue(id())),
        (OrderAct::Resume, Command::Resume(Some(id()))),
        (OrderAct::Abort, Command::Abort(id())),
    ];
    for (act, command) in cases {
        assert_eq!(command_of(&o, &act, None).ok(), Some(command), "{act:?}");
    }
}

#[test]
fn deleting_a_running_order_aborts_it_and_a_finished_one_goes() {
    assert_eq!(
        command_of(&order(Vec::new()), &OrderAct::Delete, None).ok(),
        Some(Command::Abort(id()))
    );
    let done = order(vec![Event::Entered { station: Station::Done }]);
    assert_eq!(
        command_of(&done, &OrderAct::Delete, None).ok(),
        Some(Command::Delete(id()))
    );
}

#[test]
fn continuing_after_changed_gate_commands_confirms_them_once() {
    let changed = waiting(WaitReason::GateCommandsChanged);
    assert_eq!(
        command_of(
            &changed,
            &OrderAct::Continue,
            Some((ConfirmationHash::new("h1"), false))
        )
        .ok(),
        Some(Command::ConfirmGates(ConfirmationHash::new("h1")))
    );
    assert_eq!(
        command_of(&changed, &OrderAct::Continue, Some((ConfirmationHash::new("h1"), true))).ok(),
        Some(Command::Continue(id())),
        "confirmed gates need no second confirmation"
    );
    assert_eq!(
        command_of(
            &order(Vec::new()),
            &OrderAct::Continue,
            Some((ConfirmationHash::new("h1"), false))
        )
        .ok(),
        Some(Command::Continue(id())),
        "an order that waits for something else just goes on"
    );
}

#[test]
fn one_answer_from_the_iphone_answers_every_question_of_the_planner() {
    let o = waiting(WaitReason::Clarification {
        questions: vec!["a?".into(), "b?".into()],
    });
    let act = OrderAct::Answer {
        request: QUESTIONS.into(),
        text: "both".into(),
    };
    assert_eq!(
        command_of(&o, &act, None).ok(),
        Some(Command::AnswerQuestions {
            order: id(),
            answers: vec!["both".into(), "both".into()],
        })
    );
    let other = OrderAct::Answer {
        request: "r1".into(),
        text: "both".into(),
    };
    assert!(refused(command_of(&o, &other, None)));
}

#[test]
fn an_answer_goes_only_to_the_open_question_and_never_to_a_permission() {
    let answer = |request: &str| OrderAct::Answer {
        request: request.into(),
        text: "CSV".into(),
    };
    assert_eq!(
        command_of(&asked("r1", "Format?", None), &answer("r1"), None).ok(),
        Some(Command::Answer {
            order: id(),
            request: RequestId("r1".into()),
            text: "CSV".into(),
        })
    );
    assert!(refused(command_of(&asked("r1", "Format?", None), &answer("r0"), None)));
    assert!(refused(command_of(
        &asked("r1", "ls", Some("Bash")),
        &answer("r1"),
        None
    )));
    assert!(refused(command_of(&order(Vec::new()), &answer("r1"), None)));
}

#[test]
fn a_decision_goes_only_to_the_open_permission() {
    let decide = |request: &str| OrderAct::Decide {
        request: request.into(),
        allow: true,
    };
    assert_eq!(
        command_of(&asked("r1", "ls", Some("Bash")), &decide("r1"), None).ok(),
        Some(Command::Decide {
            order: id(),
            request: RequestId("r1".into()),
            allow: true,
        })
    );
    assert!(refused(command_of(
        &asked("r1", "ls", Some("Bash")),
        &decide("r2"),
        None
    )));
    assert!(refused(command_of(&asked("r1", "Format?", None), &decide("r1"), None)));
    assert!(refused(command_of(&order(Vec::new()), &decide("r1"), None)));
}

#[test]
fn every_condition_has_its_status_on_the_iphone() {
    assert_eq!(
        status_of(Station::Build, &Condition::Waiting(WaitReason::SpecApproval)),
        Status::Waiting
    );
    assert_eq!(
        status_of(
            Station::Build,
            &Condition::Failed(ide_factory::FailReason::AttemptsSpent)
        ),
        Status::Failed
    );
}

#[test]
fn the_first_line_is_the_title_and_the_rest_the_goal() {
    assert_eq!(
        texts_of("Login\n\nAdd a login page.\nWith tests."),
        ("Login".to_owned(), "Add a login page.\nWith tests.".to_owned())
    );
    assert_eq!(
        texts_of("  Fix the build  "),
        ("Fix the build".to_owned(), "Fix the build".to_owned())
    );
    assert_eq!(texts_of(""), (String::new(), String::new()));
}

#[test]
fn orders_name_their_status() {
    assert_eq!(status_of(Station::Build, &Condition::Running), Status::Running);
    assert_eq!(status_of(Station::Build, &Condition::Aborted), Status::Idle);
    assert_eq!(
        status_of(Station::Done, &Condition::Running),
        Status::Idle,
        "a finished order does not run"
    );
}
