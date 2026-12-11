//! Orders of the Software Factory for the iPhone: an order's state, its diff, the user's decisions and new orders
//! (E254). The commands go to the Leitstand like the Mac's own, which checks them the same way; only while the folder's
//! Leitstand runs, which it does in a trusted folder with its window open.

use std::path::{Path, PathBuf};

use ide_companion::{Detail, OrderAct, OrderAction, OrderCheck, OrderRequest, OrderView, Status, relative_path};
use ide_core::explain::Explained;
use ide_factory::{Condition, Order, OrderId, RequestId, Station, WaitReason};
use ide_leitstand::model::detail::{AcceptBlock, Command as Can, Detail as Tab};
use ide_leitstand::model::draft::Draft;
use ide_leitstand::model::words;
use splat_i18n::t;

use ide_ui_common::workspace_host::AsWorkspace;
use ide_ui_companion::{Answer, diff, no_workspace, not_trusted, outside, workspace_id};

use super::find_controller;
use crate::context::AppContext;
use crate::leitstand::Command;

/// The request id of the planner's questions, which one answer covers (E221).
const QUESTIONS: &str = "questions";

fn gone() -> String {
    t("Den Auftrag gibt es auf dem Mac nicht mehr.").to_owned()
}

/// The folder and id of the order the iPhone knows as `session`, while its Leitstand runs.
fn find(cx: &AppContext, prefix: &str, session: &str) -> Result<(PathBuf, OrderId), Explained> {
    for controller in cx.windows().all().iter().filter(|c| !c.is_closed()) {
        let start = format!(
            "{}-order-",
            workspace_id(cx.companion(), prefix, controller.as_workspace())
        );
        let Some(id) = session.strip_prefix(&start) else {
            continue;
        };
        if !controller.is_trusted() {
            return Err(Explained(not_trusted().to_owned()));
        }
        let root = controller.project_root().ok_or_else(|| Explained(gone()))?;
        let id = OrderId(id.to_owned());
        let known = cx.leitstand().with_order(&root, &id, |_| ()).is_some();
        return known.then_some((root, id)).ok_or_else(|| Explained(gone()));
    }
    Err(Explained(gone()))
}

/// Where an order stands, as the iPhone shows it; a finished order keeps the condition it ran under.
pub(super) fn status_of(station: Station, condition: &Condition) -> Status {
    match condition {
        _ if station == Station::Done => Status::Idle,
        Condition::Running => Status::Running,
        Condition::Waiting(_) => Status::Waiting,
        Condition::Paused(_) | Condition::Aborted => Status::Idle,
        Condition::Failed(_) => Status::Failed,
    }
}

/// What order `o` asks of the user.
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

/// What the user can do with the order in the state `tab` shows.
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
fn view(cx: &AppContext, root: &Path, id: &OrderId) -> Option<OrderView> {
    let leitstand = cx.leitstand();
    let tab = leitstand.detail(root, id)?;
    let state = leitstand
        .panel(root)
        .and_then(|panel| {
            let rows = panel.groups().iter().flat_map(|(_, rows)| rows);
            rows.into_iter()
                .find(|row| row.id() == id)
                .map(|row| words::status(row.station(), row.condition(), row.held()))
        })
        .unwrap_or_else(|| tab.condition().to_owned());
    let files = crate::leitstand::review_files(leitstand, root, id)
        .iter()
        .map(|(file, _)| diff::change_of(file))
        .collect();
    leitstand.with_order(root, id, |o| OrderView {
        title: o.title().to_owned(),
        status: status_of(o.station(), o.condition()),
        state,
        description: o.spec().filter(|s| !s.trim().is_empty()).unwrap_or(o.goal()).to_owned(),
        criteria: tab.criteria().to_vec(),
        requests: requests_of(o),
        checks: o
            .gates()
            .iter()
            .filter(|g| !g.skipped)
            .map(|g| OrderCheck {
                name: g.name.clone(),
                passed: g.failure.is_none(),
            })
            .collect(),
        files,
        fingerprint: o.evidence().map(|e| e.fingerprint().to_owned()),
        needs_diff: tab.accept_block() == Some(AcceptBlock::OpenDiffFirst),
        actions: actions_of(&tab),
    })
}

pub(super) fn order(cx: &AppContext, prefix: &str, session: &str, answer: Answer) {
    let detail = find(cx, prefix, session).and_then(|(root, id)| view(cx, &root, &id).ok_or_else(|| Explained(gone())));
    answer.detail(detail.map(Detail::Order));
}

pub(super) fn diff(cx: &AppContext, prefix: &str, session: &str, file: &str, answer: Answer) {
    let Some(path) = relative_path(file).filter(|p| !p.is_empty()) else {
        return answer.refuse(outside());
    };
    let (root, id) = match find(cx, prefix, session) {
        Ok(found) => found,
        Err(why) => return answer.done(Err(why)),
    };
    let files = crate::leitstand::review_files(cx.leitstand(), &root, &id);
    if files.is_empty() {
        // Reading the order's tab model starts reading its diff, which is there on the next fetch.
        let _ = cx.leitstand().detail(&root, &id);
        return answer.refuse(t("Der Diff des Auftrags wird noch gelesen. Bitte gleich noch einmal."));
    }
    let found = files.iter().map(|(file, _)| file).find(|f| diff::path_of(f) == path);
    answer.detail(Ok(Detail::Diff(diff::view(&path, found))));
}

pub(super) fn act(cx: &AppContext, prefix: &str, session: &str, act: &OrderAct, answer: Answer) {
    let (root, id) = match find(cx, prefix, session) {
        Ok(found) => found,
        Err(why) => return answer.done(Err(why)),
    };
    let leitstand = cx.leitstand();
    let Some(command) = leitstand.with_order(&root, &id, |o| command_of(o, act, leitstand.gates(&root))) else {
        return answer.refuse(gone());
    };
    let command = match command {
        Ok(command) => command,
        Err(why) => return answer.done(Err(why)),
    };
    let before = leitstand.refusals(&root);
    leitstand.command(cx, &root, command);
    let after = leitstand.refusals(&root);
    // The Leitstand keeps the last refusals until a command is refused again, so only new ones count.
    let refused: Vec<String> = if after == before {
        Vec::new()
    } else {
        after.iter().map(words::refusal).collect()
    };
    answer.done(if refused.is_empty() {
        Ok(())
    } else {
        Err(Explained(refused.join(" ")))
    });
}

/// The Leitstand's command for `act` on order `o`, as the Mac's order tab sends it; `gates` is the folder's gate
/// command set and whether it is confirmed.
fn command_of(o: &Order, act: &OrderAct, gates: Option<(String, bool)>) -> Result<Command, Explained> {
    let id = o.id().clone();
    Ok(match act {
        OrderAct::Approve => Command::Approve(id),
        OrderAct::Comment(text) => Command::CommentSpec(id, text.clone()),
        OrderAct::Back(text) => Command::BackToBuilder(id, text.clone()),
        OrderAct::DiffOpened => Command::DiffOpened(id),
        OrderAct::Accept { fingerprint } => Command::Accept {
            order: id,
            fingerprint: fingerprint.clone(),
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

pub(super) fn new_order(cx: &AppContext, prefix: &str, workspace: &str, text: &str, answer: Answer) {
    let Some(controller) = find_controller(cx, prefix, workspace) else {
        return answer.refuse(no_workspace());
    };
    if !controller.is_trusted() {
        return answer.refuse(not_trusted());
    }
    let leitstand = cx.leitstand();
    let Some(root) = controller.project_root().filter(|root| leitstand.has(root)) else {
        return answer.refuse(t("Die Software Factory läuft für diesen Ordner nicht."));
    };
    let (title, goal) = texts_of(text);
    if title.is_empty() {
        return answer.refuse(t("Der Auftrag braucht eine Beschreibung."));
    }
    let context = crate::leitstand::draft_context(leitstand, &root);
    let mut draft = Draft::new("iphone", 0);
    draft.set_texts(&title, &goal);
    if !draft.can_start(&context) {
        return answer.refuse(draft.messages(&context).join(" "));
    }
    let started = leitstand.command(cx, &root, Command::New(draft.order(&context, Vec::new())));
    answer.done(started.map(drop).ok_or_else(|| Explained(gone())));
}

#[cfg(test)]
mod tests {
    use super::*;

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
