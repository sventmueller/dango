//! The functions about what needs the user, orders and CI (phase 20): reads come from the snapshots or are fetched
//! from the Mac (E248), the harmless actions become commands. Commit, push, restoring, accepting and aborting stay on
//! the screen (E257).

use ide_companion::{
    Action, Attention, CiView, Detail, Kind, OrderAct, OrderView, Snapshots, Source, Status, Want, attention, working,
};
use objc2::MainThreadMarker;
use serde_json::{Value, json};

use super::realtime::Call;
use super::tools::{Outcome, command};
use crate::app::with_cloud;
use crate::digest::short;
use crate::{link, remote};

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
            "Opens an agent thread on the Mac that gets the end of a failed job's log and fixes the cause.",
            json!({
                "workspace": workspace,
                "job": {"type": "string", "description": "The failed job's id from ci_status."},
            }),
            &["workspace", "job"],
        ),
    ]
}

/// Carries out `call` when it is one of these functions; gives `done` back otherwise.
pub(super) fn run<F: FnOnce(Outcome) + Send + 'static>(mtm: MainThreadMarker, call: &Call, done: F) -> Result<(), F> {
    let args = &call.arguments;
    let text = |key: &str| args[key].as_str().map(str::to_string).filter(|s| !s.trim().is_empty());
    match (call.name.as_str(), text("session"), text("workspace")) {
        ("overview", _, _) => {
            let mut done = Some(done);
            with_cloud(mtm, |cloud| {
                if let Some(done) = done.take() {
                    link::snapshots(cloud, move |found| done(Outcome::result(overview(found))));
                }
            });
            if let Some(done) = done {
                done(Outcome::refused("iCloud is not available"));
            }
        }
        ("read_order", Some(session), _) => {
            remote::fetch(mtm, Want::Order { session }, false, move |_, found| {
                done(Outcome::result(match found {
                    Ok(Detail::Order(view)) => order(&view),
                    Ok(_) => json!({"error": "the Mac answered with something else"}),
                    Err(why) => json!({"error": why}),
                }));
            });
        }
        ("answer_order", Some(session), _) => answer(mtm, session, args, done),
        ("ci_status", _, Some(workspace)) => {
            remote::fetch(mtm, Want::Ci { workspace }, false, move |_, found| {
                done(Outcome::result(match found {
                    Ok(Detail::Ci(view)) => ci(&view),
                    Ok(_) => json!({"error": "the Mac answered with something else"}),
                    Err(why) => json!({"error": why}),
                }));
            });
        }
        ("rerun_ci", _, Some(workspace)) => match text("run") {
            Some(run) => send(mtm, Action::RerunCi { workspace, run }, done),
            None => done(Outcome::refused("no run; call ci_status and name one")),
        },
        ("fix_ci", _, Some(workspace)) => match text("job") {
            Some(job) => send(mtm, Action::FixCi { workspace, job }, done),
            None => done(Outcome::refused("no job; call ci_status and name a failed one")),
        },
        ("read_order" | "answer_order", None, _) => done(Outcome::refused("no session; call overview and name one")),
        ("ci_status" | "rerun_ci" | "fix_ci", _, None) => {
            done(Outcome::refused("no workspace; call list_workspaces and name one"))
        }
        _ => return Err(done),
    }
    Ok(())
}

fn send(mtm: MainThreadMarker, action: Action, done: impl FnOnce(Outcome) + Send + 'static) {
    let mut done = Some(done);
    with_cloud(mtm, |cloud| {
        if let Some(done) = done.take() {
            command(cloud, action, done);
        }
    });
    if let Some(done) = done {
        done(Outcome::refused("iCloud is not available"));
    }
}

/// Answers a request of an order after checking, against the order as the Mac reads it now, that it still waits and
/// that a permission was confirmed with the user's explicit yes (R103).
fn answer(mtm: MainThreadMarker, session: String, args: &Value, done: impl FnOnce(Outcome) + Send + 'static) {
    let Some(request) = args["request"].as_str().map(str::to_owned) else {
        return done(Outcome::refused("no request; call read_order and name one"));
    };
    let text = args["text"].as_str().map(str::trim).unwrap_or_default().to_owned();
    let allow = args["allow"].as_bool();
    let confirmed = args["confirmed"].as_bool() == Some(true);
    let want = Want::Order {
        session: session.clone(),
    };
    remote::fetch(mtm, want, false, move |mtm, found| {
        let view = match found {
            Ok(Detail::Order(view)) => view,
            Ok(_) => return done(Outcome::refused("the Mac answered with something else")),
            Err(why) => return done(Outcome::refused(&why)),
        };
        let Some(waiting) = view.requests.iter().find(|r| r.id == request) else {
            return done(Outcome::refused("this request no longer waits"));
        };
        let act = match (waiting.permission, allow) {
            (false, _) if text.is_empty() => return done(Outcome::refused("no text; ask the user for the answer")),
            (false, _) => OrderAct::Answer { request, text },
            (true, None) => return done(Outcome::refused("a permission needs allow true or false")),
            (true, Some(_)) if !confirmed => {
                return done(Outcome::refused(
                    "not confirmed: read the request out verbatim, ask for an explicit yes, then call again with \
                     confirmed true",
                ));
            }
            (true, Some(allow)) => OrderAct::Decide { request, allow },
        };
        send(mtm, Action::Order { session, act }, done);
    });
}

fn overview(found: Option<Snapshots>) -> Value {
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
