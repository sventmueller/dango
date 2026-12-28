//! Orders of the Software Factory for the iPhone (E254), against whichever runtime holds them: the app's own, or the
//! server app's (E289). The callers find the folder and the order; this module reads and steers them, as the Mac's
//! order tab does, and the runtime checks every command the same way.

use std::path::Path;

use ide_agent_host::diff;
use ide_companion::{
    Detail, DraftEdit, Kind, OrderAct, OrderAction, OrderCheck, OrderDraft, OrderRequest, OrderView, Session, Status,
    relative_path,
};
use ide_core::explain::Explained;
use ide_factory::ids::{ConfirmationHash, Fingerprint};
use ide_factory::options::Flow;
use ide_factory::panel::Row;
use ide_factory::{Condition, Order, OrderId, RequestId, Station, WaitReason};
use ide_leitstand::model::detail::{AcceptBlock, Command as Can, Detail as Tab};
use ide_leitstand::model::draft::{Draft, DraftFile};
use ide_leitstand::model::words;
use ide_leitstand::{Command, Host, Leitstand};
use splat_i18n::t;

/// The request id of the planner's questions, which one answer covers.
const QUESTIONS: &str = "questions";

pub fn gone() -> String {
    t("Den Auftrag gibt es nicht mehr.").to_owned()
}

/// The order of `root` the iPhone knows as `session` in workspace `workspace`, while the folder's runtime has it.
pub fn order_of(leitstand: &Leitstand, root: &Path, workspace: &str, session: &str) -> Option<OrderId> {
    let id = OrderId(session.strip_prefix(&format!("{workspace}-order-"))?.to_owned());
    leitstand.with_order(root, &id, |_| ()).map(|()| id)
}

/// Where an order stands, as the iPhone shows it; a finished order keeps the condition it ran under.
pub fn status_of(station: Station, condition: &Condition) -> Status {
    match condition {
        _ if station == Station::Done => Status::Idle,
        Condition::Running => Status::Running,
        Condition::Waiting(_) => Status::Waiting,
        Condition::Paused(_) | Condition::Aborted => Status::Idle,
        Condition::Failed(_) => Status::Failed,
    }
}

/// The orders of the folder `root` and its drafts after them, as sessions of workspace `workspace`.
pub fn sessions(leitstand: &Leitstand, root: &Path, workspace: &str) -> Vec<Session> {
    let Some(panel) = leitstand.panel(root) else {
        return Vec::new();
    };
    let orders = (panel.groups().iter())
        .flat_map(|(_, rows)| rows)
        .filter_map(|row| session(row, workspace));
    let drafts = ide_leitstand::drafts(leitstand, root).unwrap_or_default();
    orders
        .chain(drafts.iter().map(|draft| draft_session(draft, workspace)))
        .collect()
}

/// A draft as the iPhone lists it, by an id that order ids, which start with `o-`, never take.
fn draft_session(draft: &Draft, workspace: &str) -> Session {
    Session {
        id: format!("{workspace}-order-{}", draft.id()),
        workspace: workspace.to_owned(),
        kind: Kind::Order,
        title: draft.label(),
        detail: t("Entwurf").to_owned(),
        status: Status::Idle,
        agent: None,
        finished: 0,
        thread: None,
        command: None,
        tab: None,
    }
}

/// The draft of `root` the iPhone knows as `session` in workspace `workspace`, while the folder keeps it.
fn draft_of(leitstand: &Leitstand, root: &Path, workspace: &str, session: &str) -> Option<Draft> {
    let id = session.strip_prefix(&format!("{workspace}-order-"))?;
    ide_leitstand::drafts(leitstand, root)?
        .into_iter()
        .find(|d| d.id() == id)
}

/// The order or draft the iPhone knows as `session`, as it shows it.
pub fn view_session(leitstand: &Leitstand, root: &Path, workspace: &str, session: &str) -> Result<Detail, Explained> {
    if let Some(draft) = draft_of(leitstand, root, workspace, session) {
        return Ok(Detail::Order(draft_view(leitstand, root, &draft)));
    }
    let id = order_of(leitstand, root, workspace, session).ok_or_else(|| Explained(gone()))?;
    view(leitstand, root, &id)
}

/// A draft as the iPhone edits it: its texts and criteria, its course and what holds it back.
fn draft_view(leitstand: &Leitstand, root: &Path, draft: &Draft) -> OrderView {
    let cx = ide_leitstand::draft_context(leitstand, root);
    OrderView {
        title: draft.title().to_owned(),
        status: Status::Idle,
        state: t("Entwurf").to_owned(),
        description: draft.description().to_owned(),
        criteria: draft.criteria().to_vec(),
        draft: Some(OrderDraft {
            planned: draft.flow(&cx) == Flow::Planned,
            can_plan: cx.can_plan(),
            startable: draft.can_start(&cx),
            messages: draft.messages(&cx),
            files: draft.files().iter().map(DraftFile::name).collect(),
        }),
        ..OrderView::default()
    }
}

/// Does `act` with the order or draft the iPhone knows as `session`.
pub fn act_session(
    cx: &dyn Host,
    root: &Path,
    workspace: &str,
    session: &str,
    act: &OrderAct,
) -> Result<(), Explained> {
    let leitstand = cx.leitstand();
    if let Some(draft) = draft_of(leitstand, root, workspace, session) {
        return draft_act(leitstand, root, draft, act);
    }
    let id = order_of(leitstand, root, workspace, session).ok_or_else(|| Explained(gone()))?;
    self::act(cx, root, &id, act)
}

/// Keeps, starts or discards `draft` of `root` as the iPhone asks; a draft has nothing else to do yet.
fn draft_act(leitstand: &Leitstand, root: &Path, draft: Draft, act: &OrderAct) -> Result<(), Explained> {
    match act {
        OrderAct::EditDraft(edit) => {
            keep(leitstand, root, edited(draft, edit));
            Ok(())
        }
        OrderAct::StartDraft(edit) => {
            let draft = edited(draft, edit);
            keep(leitstand, root, draft.clone());
            let context = ide_leitstand::draft_context(leitstand, root);
            if !draft.can_start(&context) {
                return Err(Explained(draft.messages(&context).join(" ")));
            }
            ide_leitstand::start_draft(leitstand, root, draft);
            Ok(())
        }
        OrderAct::Delete => {
            ide_leitstand::discard_draft(leitstand, root, draft.id());
            Ok(())
        }
        _ => Err(Explained(
            t("Das geht erst, wenn der Entwurf als Auftrag gestartet ist.").to_owned(),
        )),
    }
}

/// Keeps `draft` and has the Mac's views of `root` read it again, so an open draft tab shows the iPhone's edit.
fn keep(leitstand: &Leitstand, root: &Path, draft: Draft) {
    ide_leitstand::save_draft(leitstand, root, draft);
    leitstand.changed_elsewhere(root);
}

/// `draft` as `edit` reads; criteria left empty go.
fn edited(mut draft: Draft, edit: &DraftEdit) -> Draft {
    draft.set_texts(edit.title.trim(), &edit.description);
    let criteria = (edit.criteria.iter())
        .map(|criterion| criterion.trim())
        .filter(|criterion| !criterion.is_empty())
        .map(str::to_owned)
        .collect();
    draft.set_criteria(criteria);
    // The iPhone knows only with or without planning, so a single agent's draft stays one there.
    if edit.planned {
        draft.set_flow(Flow::Planned);
    } else if !draft.is_single() {
        draft.set_flow(Flow::Direct);
    }
    draft
}

fn session(row: &Row, workspace: &str) -> Option<Session> {
    if *row.condition() == Condition::Aborted {
        return None;
    }
    Some(Session {
        id: format!("{workspace}-order-{}", row.id()),
        workspace: workspace.to_owned(),
        kind: Kind::Order,
        title: row.title().to_owned(),
        detail: words::row_status(row),
        status: status_of(row.station(), row.condition()),
        agent: row.agent().map(str::to_owned),
        finished: 0,
        thread: None,
        command: None,
        tab: None,
    })
}

fn requests_of(o: &Order) -> Vec<OrderRequest> {
    match o.condition() {
        Condition::Waiting(WaitReason::Question { request, asked }) => vec![OrderRequest {
            id: request.0.clone(),
            permission: asked.tool.is_some(),
            text: match &asked.tool {
                Some(tool) if asked.text.is_empty() => tool.clone(),
                Some(tool) => format!("{tool}: {}", asked.text),
                None => asked.text.clone(),
            },
        }],
        Condition::Waiting(WaitReason::Clarification { questions }) => vec![OrderRequest {
            id: QUESTIONS.to_owned(),
            permission: false,
            text: questions.join("\n\n"),
        }],
        _ => Vec::new(),
    }
}

fn actions_of(tab: &Tab) -> Vec<OrderAction> {
    [
        (Can::Approve, OrderAction::Approve),
        (Can::Approve, OrderAction::Comment),
        (Can::BackToBuilder, OrderAction::Back),
        (Can::Accept, OrderAction::Accept),
        (Can::Continue, OrderAction::Continue),
        (Can::Resume, OrderAction::Resume),
        (Can::Abort, OrderAction::Abort),
    ]
    .into_iter()
    .filter(|(can, _)| tab.can(*can))
    .map(|(_, action)| action)
    .collect()
}

/// The order as the iPhone shows it; reading it starts reading its diff when that is not read yet.
pub fn view(leitstand: &Leitstand, root: &Path, id: &OrderId) -> Result<Detail, Explained> {
    let tab = leitstand.detail(root, id).ok_or_else(|| Explained(gone()))?;
    let state = leitstand
        .panel(root)
        .and_then(|panel| {
            let rows = panel.groups().iter().flat_map(|(_, rows)| rows);
            rows.into_iter().find(|row| row.id() == id).map(words::row_status)
        })
        .unwrap_or_else(|| tab.condition().to_owned());
    // The view lists no files then, which would read as an order that changed nothing.
    let state = match tab.unread_diff() {
        Some(why) => format!("{state}\n{why}"),
        None => state,
    };
    let files = ide_leitstand::review_files(leitstand, root, id)
        .iter()
        .map(|(file, _)| diff::change_of(file))
        .collect();
    let view = leitstand.with_order(root, id, |o| OrderView {
        title: o.title().to_owned(),
        status: status_of(o.station(), o.condition()),
        state,
        description: o
            .review()
            .spec()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(o.goal())
            .to_owned(),
        criteria: tab.criteria().to_vec(),
        requests: requests_of(o),
        checks: o
            .review()
            .gates()
            .iter()
            .filter(|g| !g.skipped)
            .map(|g| OrderCheck {
                name: g.name.clone(),
                passed: g.failure.is_none(),
            })
            .collect(),
        files,
        fingerprint: o.review().evidence().map(|e| e.fingerprint().as_str().to_owned()),
        needs_diff: tab.accept_block() == Some(AcceptBlock::OpenDiffFirst),
        actions: actions_of(&tab),
        draft: None,
    });
    view.map(Detail::Order).ok_or_else(|| Explained(gone()))
}

/// The diff of file `file` of the order's branch.
pub fn diff(leitstand: &Leitstand, root: &Path, id: &OrderId, file: &str) -> Result<Detail, Explained> {
    let Some(path) = relative_path(file).filter(|p| !p.is_empty()) else {
        return Err(Explained(ide_agent_host::files::outside()));
    };
    let files = ide_leitstand::review_files(leitstand, root, id);
    if files.is_empty() {
        // Reading the order's tab model starts reading its diff, which is there on the next fetch.
        let tab = leitstand.detail(root, id);
        if let Some(why) = tab.as_ref().and_then(Tab::unread_diff) {
            return Err(Explained(why.to_owned()));
        }
        return Err(Explained(
            t("Der Diff des Auftrags wird noch gelesen. Bitte gleich noch einmal.").to_owned(),
        ));
    }
    let found = files.iter().map(|(file, _)| file).find(|f| diff::path_of(f) == path);
    Ok(Detail::Diff(diff::view(&path, found)))
}

/// Does `act` with order `id` of `root`, refused with the runtime's words when its step refused it.
pub fn act(cx: &dyn Host, root: &Path, id: &OrderId, act: &OrderAct) -> Result<(), Explained> {
    let leitstand = cx.leitstand();
    let command = leitstand
        .with_order(root, id, |o| command_of(o, act, leitstand.gates(root)))
        .ok_or_else(|| Explained(gone()))??;
    leitstand.command(cx, root, command);
    let refused: Vec<String> = leitstand.refusals(root).iter().map(words::refusal).collect();
    if refused.is_empty() {
        Ok(())
    } else {
        Err(Explained(refused.join(" ")))
    }
}

/// The Leitstand's command for `act` on order `o`, as the Mac's order tab sends it; `gates` is the folder's gate
/// command set and whether it is confirmed.
fn command_of(o: &Order, act: &OrderAct, gates: Option<(ConfirmationHash, bool)>) -> Result<Command, Explained> {
    let id = o.id().clone();
    Ok(match act {
        OrderAct::Approve => Command::Approve(id),
        OrderAct::Comment(text) => Command::CommentSpec {
            order: id,
            text: text.clone(),
        },
        OrderAct::Back(text) => Command::BackToBuilder {
            order: id,
            text: text.clone(),
        },
        OrderAct::DiffOpened => Command::DiffOpened(id),
        OrderAct::Accept { fingerprint } => Command::Accept {
            order: id,
            fingerprint: Fingerprint::new(fingerprint),
            rejected: Vec::new(),
        },
        OrderAct::Continue => match gates {
            Some((hash, false)) if *o.condition() == Condition::Waiting(WaitReason::GateCommandsChanged) => {
                Command::ConfirmGates(hash)
            }
            _ => Command::Continue(id),
        },
        OrderAct::Resume => Command::Resume(Some(id)),
        OrderAct::Abort => Command::Abort(id),
        OrderAct::Delete if o.finished() => Command::Delete(id),
        OrderAct::Delete => Command::Abort(id),
        OrderAct::EditDraft(_) | OrderAct::StartDraft(_) => {
            return Err(Explained(t("Der Entwurf läuft schon als Auftrag.").to_owned()));
        }
        OrderAct::Answer { request, text } => match o.condition() {
            // One answer from the iPhone stands for every question the planner asked.
            Condition::Waiting(WaitReason::Clarification { questions }) if request == QUESTIONS => {
                Command::AnswerQuestions {
                    order: id,
                    answers: vec![text.clone(); questions.len()],
                }
            }
            Condition::Waiting(WaitReason::Question { request: open, asked })
                if open.0 == *request && asked.tool.is_none() =>
            {
                Command::Answer {
                    order: id,
                    request: RequestId(request.clone()),
                    text: text.clone(),
                }
            }
            _ => return Err(Explained(no_request())),
        },
        OrderAct::Decide { request, allow } => match o.condition() {
            Condition::Waiting(WaitReason::Question { request: open, asked })
                if open.0 == *request && asked.tool.is_some() =>
            {
                Command::Decide {
                    order: id,
                    request: RequestId(request.clone()),
                    allow: *allow,
                }
            }
            _ => return Err(Explained(no_request())),
        },
    })
}

fn no_request() -> String {
    t("Die Rückfrage wartet nicht mehr.").to_owned()
}

/// The title and goal of a new order from the iPhone's text: its first line, and the rest or else the first line.
fn texts_of(text: &str) -> (String, String) {
    let text = text.trim();
    let (title, rest) = text.split_once('\n').unwrap_or((text, ""));
    let (title, rest) = (title.trim(), rest.trim());
    let goal = if rest.is_empty() { title } else { rest };
    (title.to_owned(), goal.to_owned())
}

/// Starts an order in the trusted folder `root` from the iPhone's `text`.
pub fn new_order(cx: &dyn Host, root: &Path, text: &str) -> Result<(), Explained> {
    let leitstand = cx.leitstand();
    if !leitstand.has(root) {
        return Err(Explained(
            t("Die Software Factory läuft für diesen Ordner nicht.").to_owned(),
        ));
    }
    let (title, goal) = texts_of(text);
    if title.is_empty() {
        return Err(Explained(t("Der Auftrag braucht eine Beschreibung.").to_owned()));
    }
    let context = ide_leitstand::draft_context(leitstand, root);
    let mut draft = Draft::new("iphone", 0);
    draft.set_texts(&title, &goal);
    if !draft.can_start(&context) {
        return Err(Explained(draft.messages(&context).join(" ")));
    }
    let started = leitstand.command(cx, root, Command::New(draft.order(&context, Vec::new())));
    started.map(drop).ok_or_else(|| Explained(gone()))
}

#[cfg(test)]
mod tests {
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
}
