//! The functions about what needs the user, orders and CI (phase 20): reads come from the snapshots or are fetched
//! from the Mac (E248), the harmless actions become commands. Commit, push, restoring, accepting and aborting stay on
//! the screen (E257).

use std::fmt::Display;

use ide_companion::{
    Action, Attention, CiView, Detail, Kind, OrderAct, OrderView, Snapshots, Source, Status, attention, working,
};
use serde_json::{Value, json};

use super::tools::{Outcome, Task, text};
use crate::digest::short;

/// How many CI runs a read names.
const RUNS: usize = 5;
/// How many changed files of an order a read names.
const FILES: usize = 20;
/// How many acceptance criteria of an order a read names.
const CRITERIA: usize = 10;

/// The declarations of these functions.
pub(super) fn schema(function: impl Fn(&str, &str, Value, &[&str]) -> Value) -> Vec<Value> {
    let session = json!({"type": "string", "description": "The order's session id from list_workspaces or overview."});
    let workspace = json!({"type": "string", "description": "The workspace id from list_workspaces or overview."});
    vec![
        function(
            "overview",
            "Tells where everything stands across every Mac: what needs the user, waiting ones first, then failed \
             sessions and CI pipelines; the agent threads and orders at work with their last step; and how many agent \
             threads and orders rest.",
            json!({}),
            &[],
        ),
        function(
            "read_order",
            "Reads a Software Factory order: its state, description, acceptance criteria, the requests that wait \
             for the user, the results of its checks and the files it changes.",
            json!({ "session": session }),
            &["session"],
        ),
        function(
            "answer_order",
            "Answers a waiting request of an order. A question gets the user's words as `text`. A permission gets \
             `allow` only after reading the request out verbatim and hearing an explicit yes; otherwise it refuses.",
            json!({
                "session": session,
                "request": {"type": "string", "description": "The request's id from read_order."},
                "text": {"type": "string", "description": "The answer to a question, in the user's words."},
                "allow": {"type": "boolean", "description": "For a permission: true allows, false refuses."},
                "confirmed": {
                    "type": "boolean",
                    "description": "For a permission: true only when the user said yes to exactly this decision just now.",
                },
            }),
            &["session", "request"],
        ),
        function(
            "ci_status",
            "Reads the CI of a workspace's branch: the latest runs with their jobs and where each stands.",
            json!({ "workspace": workspace }),
            &["workspace"],
        ),
        function(
            "rerun_ci",
            "Runs the failed jobs of a CI run again.",
            json!({
                "workspace": workspace,
                "run": {"type": "string", "description": "The run's id from ci_status."},
            }),
            &["workspace", "run"],
        ),
        function(
            "fix_ci",
            "Starts an agent thread on the Mac that gets the end of a failed job's log, finds the cause and proposes a \
             fix.",
            json!({
                "workspace": workspace,
                "job": {"type": "string", "description": "The failed job's id from ci_status."},
            }),
            &["workspace", "job"],
        ),
    ]
}

/// What the app has to do for a call of function `name` with `args`; `None` for a function that is none of these.
pub(super) fn plan(name: &str, args: &Value) -> Option<Task> {
    let text = |key: &str| text(args, key);
    Some(match (name, text("session"), text("workspace")) {
        ("overview", _, _) => Task::Overview,
        ("read_order", Some(session), _) => Task::ReadOrder { session },
        ("answer_order", Some(session), _) => OrderAnswer::asked(session, args),
        ("ci_status", _, Some(workspace)) => Task::ReadCi { workspace },
        ("rerun_ci", _, Some(workspace)) => match text("run") {
            Some(run) => Task::Act(Action::RerunCi { workspace, run }),
            None => Task::refused("no run; call ci_status and name one"),
        },
        ("fix_ci", _, Some(workspace)) => match text("job") {
            Some(job) => Task::Act(Action::FixCi { workspace, job }),
            None => Task::refused("no job; call ci_status and name a failed one"),
        },
        ("read_order" | "answer_order", None, _) => Task::refused("no session; call overview and name one"),
        ("ci_status" | "rerun_ci" | "fix_ci", _, None) => {
            Task::refused("no workspace; call list_workspaces and name one")
        }
        _ => return None,
    })
}

/// What the model said to a request of an order.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OrderAnswer {
    pub(crate) session: String,
    request: String,
    text: String,
    allow: Option<bool>,
    confirmed: bool,
}

impl OrderAnswer {
    fn asked(session: String, args: &Value) -> Task {
        let Some(request) = args["request"].as_str().map(str::to_owned) else {
            return Task::refused("no request; call read_order and name one");
        };
        Task::AnswerOrder(OrderAnswer {
            session,
            request,
            text: args["text"].as_str().map(str::trim).unwrap_or_default().to_owned(),
            allow: args["allow"].as_bool(),
            confirmed: args["confirmed"].as_bool() == Some(true),
        })
    }

    /// The answer as an action, once the order as the Mac reads it now, `found`, shows that the request still waits
    /// and a permission was confirmed with the user's explicit yes (R103); otherwise the refusal.
    pub(crate) fn action(self, found: Result<Detail, impl Display>) -> Result<Action, Outcome> {
        let view = match found {
            Ok(Detail::Order(view)) => view,
            Ok(_) => return Err(Outcome::refused(SOMETHING_ELSE)),
            Err(why) => return Err(Outcome::refused(&why.to_string())),
        };
        let waiting = (view.requests.iter())
            .find(|request| request.id == self.request)
            .ok_or_else(|| Outcome::refused("this request no longer waits"))?;
        let request = self.request;
        let act = match (waiting.permission, self.allow) {
            (false, _) if self.text.is_empty() => {
                return Err(Outcome::refused("no text; ask the user for the answer"));
            }
            (false, _) => OrderAct::Answer {
                request,
                text: self.text,
            },
            (true, None) => return Err(Outcome::refused("a permission needs allow true or false")),
            (true, Some(_)) if !self.confirmed => {
                return Err(Outcome::refused(
                    "not confirmed: read the request out verbatim, ask for an explicit yes, then call again with \
                     confirmed true",
                ));
            }
            (true, Some(allow)) => OrderAct::Decide { request, allow },
        };
        Ok(Action::Order {
            session: self.session,
            act,
        })
    }
}

/// What the model hears when the Mac's answer is about something it was not asked.
const SOMETHING_ELSE: &str = "the Mac answered with something else";

/// What `read_order` tells of `found`.
pub(crate) fn read_order(found: Result<Detail, impl Display>) -> Outcome {
    match found {
        Ok(Detail::Order(view)) => Outcome::result(order(&view)),
        Ok(_) => Outcome::refused(SOMETHING_ELSE),
        Err(why) => Outcome::refused(&why.to_string()),
    }
}

/// What `ci_status` tells of `found`.
pub(crate) fn read_ci(found: Result<Detail, impl Display>) -> Outcome {
    match found {
        Ok(Detail::Ci(view)) => Outcome::result(ci(&view)),
        Ok(_) => Outcome::refused(SOMETHING_ELSE),
        Err(why) => Outcome::refused(&why.to_string()),
    }
}

/// What `overview` tells of `found`, the active Macs.
pub(crate) fn overview(found: Option<Snapshots>) -> Value {
    let Some(found) = found else {
        return json!({"error": "iCloud could not be read"});
    };
    let items: Vec<Value> = attention(&found).iter().map(item).collect();
    let at_work: Vec<Value> = working(&found).iter().map(item).collect();
    let resting = (found.workspaces().iter())
        .flat_map(|workspace| found.sessions(&workspace.id))
        .filter(|session| session.status == Status::Idle && session.kind != Kind::Terminal)
        .count();
    json!({ "needs_you": items, "at_work": at_work, "resting": resting })
}

fn item(item: &Attention) -> Value {
    let workspace = &item.workspace;
    let (kind, title, detail, session) = match &item.session {
        Some(s) => {
            let kind = match s.kind {
                Kind::Agent => "agent thread",
                Kind::Order => "order",
                Kind::Terminal => "terminal",
            };
            (kind, s.title.clone(), s.detail.clone(), Some(s.id.clone()))
        }
        None => (
            "ci pipeline",
            workspace
                .git
                .as_ref()
                .and_then(|g| g.branch.clone())
                .unwrap_or_default(),
            workspace.ci.as_ref().map(|c| c.text.clone()).unwrap_or_default(),
            None,
        ),
    };
    json!({
        "kind": kind,
        "title": title,
        "status": format!("{:?}", item.status()),
        "detail": short(&detail, 160),
        "session": session,
        "workspace": workspace.id,
        "workspace_name": workspace.name,
        "mac": workspace.mac,
    })
}

fn order(view: &OrderView) -> Value {
    let requests: Vec<Value> = view
        .requests
        .iter()
        .map(|r| json!({"id": r.id, "kind": if r.permission { "permission" } else { "question" }, "text": r.text}))
        .collect();
    let checks: Vec<Value> = view
        .checks
        .iter()
        .map(|c| json!({"name": c.name, "passed": c.passed}))
        .collect();
    let files: Vec<&str> = view.files.iter().take(FILES).map(|f| f.path.as_str()).collect();
    json!({
        "title": view.title,
        "status": format!("{:?}", view.status),
        "state": view.state,
        "description": short(&view.description, 1_500),
        "criteria": view.criteria.iter().take(CRITERIA).map(|c| short(c, 200)).collect::<Vec<_>>(),
        "all_criteria": view.criteria.len(),
        "requests": requests,
        "checks": checks,
        "changed_files": view.files.len(),
        "files": files,
        "screen_only": "Approving, accepting, sending back and aborting an order happen on the screen, not by voice.",
    })
}

fn ci(view: &CiView) -> Value {
    if let Some(reason) = &view.reason {
        return json!({"branch": view.branch, "error": reason});
    }
    let runs: Vec<Value> = view
        .runs
        .iter()
        .take(RUNS)
        .map(|run| {
            let jobs: Vec<Value> = run
                .jobs
                .iter()
                .map(|j| json!({"id": j.id, "name": j.name, "status": format!("{:?}", j.status)}))
                .collect();
            json!({
                "id": run.id,
                "title": run.title,
                "status": format!("{:?}", run.status),
                "commit": run.commit,
                "jobs": jobs,
            })
        })
        .collect();
    let latest = view.runs.first().map(|r| format!("{:?}", r.status));
    json!({"branch": view.branch, "latest": latest, "runs": runs})
}

#[cfg(test)]
mod tests {
    use ide_companion::{CiEnd, CiRun, OrderRequest};

    use super::*;

    fn answer(args: &Value) -> OrderAnswer {
        match OrderAnswer::asked("m-1".into(), args) {
            Task::AnswerOrder(answer) => answer,
            task => panic!("{task:?}"),
        }
    }

    /// An order in which question `q` and permission `p` wait.
    fn waiting() -> Result<Detail, String> {
        let request = |id: &str, permission| OrderRequest {
            id: id.into(),
            permission,
            text: "?".into(),
        };
        Ok(Detail::Order(OrderView {
            requests: vec![request("q", false), request("p", true)],
            ..OrderView::default()
        }))
    }

    fn refusal(args: &Value, found: Result<Detail, String>) -> String {
        let outcome = answer(args).action(found).unwrap_err();
        outcome.result["error"].as_str().unwrap().to_owned()
    }

    #[test]
    fn a_permission_of_an_order_needs_a_decision_and_the_users_yes() {
        assert!(refusal(&json!({"request": "p"}), waiting()).contains("allow true or false"));
        assert!(refusal(&json!({"request": "p", "allow": true}), waiting()).starts_with("not confirmed"));
        let confirmed = answer(&json!({"request": "p", "allow": true, "confirmed": true})).action(waiting());
        assert_eq!(
            confirmed.unwrap(),
            Action::Order {
                session: "m-1".into(),
                act: OrderAct::Decide {
                    request: "p".into(),
                    allow: true
                },
            }
        );
    }

    #[test]
    fn a_question_of_an_order_gets_the_users_words() {
        assert!(refusal(&json!({"request": "q", "text": "  "}), waiting()).starts_with("no text"));
        let act = match answer(&json!({"request": "q", "text": " Postgres "})).action(waiting()) {
            Ok(Action::Order { act, .. }) => act,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            act,
            OrderAct::Answer {
                request: "q".into(),
                text: "Postgres".into()
            }
        );
    }

    #[test]
    fn an_order_that_moved_on_or_cannot_be_read_takes_no_answer() {
        let args = json!({"request": "x", "text": "yes"});
        assert_eq!(refusal(&args, waiting()), "this request no longer waits");
        assert_eq!(refusal(&args, Err("asleep".into())), "asleep");
        assert_eq!(refusal(&args, Ok(Detail::Ci(CiView::default()))), SOMETHING_ELSE);
        assert!(matches!(OrderAnswer::asked("m-1".into(), &json!({})), Task::Done(_)));
    }

    #[test]
    fn a_read_the_mac_does_not_answer_says_so() {
        assert_eq!(read_order(Err("asleep")).result["error"], "asleep");
        assert_eq!(read_ci(Err("asleep")).result["error"], "asleep");
        assert_eq!(read_ci(waiting()).result["error"], SOMETHING_ELSE);
        assert!(overview(None)["error"].is_string());
        let empty = json!({"needs_you": [], "at_work": [], "resting": 0});
        assert_eq!(overview(Some(Snapshots::default())), empty);
    }

    #[test]
    fn a_read_of_the_ci_names_only_the_latest_runs() {
        let run = CiRun {
            id: "1".into(),
            title: String::new(),
            status: Status::Failed,
            end: CiEnd::default(),
            commit: String::new(),
            at: None,
            jobs: Vec::new(),
            jobs_reason: None,
        };
        let view = CiView {
            branch: "main".into(),
            runs: vec![run; RUNS + 2],
            ..CiView::default()
        };
        let told = read_ci(Ok::<_, String>(Detail::Ci(view))).result;
        assert_eq!(told["runs"].as_array().unwrap().len(), RUNS);
        assert_eq!(told["branch"], "main");
    }
}
