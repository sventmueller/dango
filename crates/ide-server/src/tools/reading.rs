//! What runs and waits in the server, as an agent reads it.

use std::sync::Arc;

use ide_companion::{Action, Detail, Kind, Status, Want};
use ide_mcp::catalog::Group;
use ide_mcp::link::Reason;
use ide_mcp::policy::{self, Ask};
use ide_mcp::reading::{foreign, transcript};
use ide_server_cloud::snapshot;
use serde_json::{Value, json};

use super::calls::{Call, Project, Who, projects, running, thread};
use super::{effects, errand, permits, threads};
use crate::hub::Hub;
use crate::sessions;

pub(super) fn run(hub: &Arc<Hub>, call: &Call, who: &Who, project: &Project) -> Result<String, Reason> {
    let workspace = project.id.clone();
    let text = |name: &str| call.text(name).to_owned();
    match call.tool.name {
        "workspaces" => Ok(foreign("the open workspaces", &pretty(&listed(hub, who)?))),
        "read_thread" => read_thread(hub, call, who, project),
        "wait_for_threads" => threads::wait(hub, call, who),
        "read_terminal" => {
            let session = text("terminal");
            fetch(hub, who, Want::Terminal { session }, "the terminal")
        }
        "ci_status" => fetch(hub, who, Want::Ci { workspace }, "the CI"),
        "ci_log" => {
            let job = text("job");
            fetch(hub, who, Want::JobLog { workspace, job }, "the CI log")
        }
        "read_order" => {
            let session = text("order");
            fetch(hub, who, Want::Order { session }, "the work order")
        }
        _ => Err("The server does not know this tool.".into()),
    }
}

/// Whether `call` reads a thread that runs in the app, which alone holds it then.
pub(super) fn needs_app(hub: &Hub, call: &Call, agents: &[sessions::Agent]) -> bool {
    call.tool.name == "read_thread"
        && matches!(thread(hub, call.text("thread"), agents), Ok(found) if found.session.is_none())
}

fn read_thread(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<String, Reason> {
    let found = thread(hub, call.text("thread"), &running(hub)?)?;
    let state = threads::state(hub, &found).words();
    let messages = call.number("messages").unwrap_or(20).clamp(1, 200);
    let messages = usize::try_from(messages).unwrap_or(20);
    let Some(agent) = found.session.and_then(|id| sessions::agent(hub.agents(), id)) else {
        // The own agent runs in the app, which alone holds its thread.
        let outcome = errand::carry(hub, call, who, project)?;
        let parts = outcome.parts.into_iter().filter_map(|part| match part {
            ide_mcp::link::Part::Text(text) => Some(text),
            ide_mcp::link::Part::Picture { .. } => None,
        });
        let text = parts.collect::<Vec<_>>().join("\n");
        return if outcome.failed {
            Err(text.into())
        } else {
            Ok(format!("State: {state}\n{text}"))
        };
    };
    let text = transcript(&agent.thread, messages);
    Ok(format!("State: {state}\n{}", foreign("the thread", &text)))
}

fn fetch(hub: &Hub, who: &Who, want: Want, source: &str) -> Result<String, Reason> {
    match effects::act(hub, &Action::Fetch(want), who)? {
        Some(Detail::Text(text)) => Ok(foreign(source, &text.lines.join("\n"))),
        Some(detail) => {
            let value = serde_json::to_value(&detail).unwrap_or_default();
            Ok(foreign(source, &pretty(&value)))
        }
        None => Err("There is nothing to read.".into()),
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn status(status: Status) -> &'static str {
    match status {
        Status::Running => "running",
        Status::Waiting => "waits for the user",
        Status::Failed => "failed",
        _ => "idle",
    }
}

/// The open workspaces; of one the agent may not read yet, only that it is there.
fn listed(hub: &Hub, who: &Who) -> Result<Value, Reason> {
    let agents = running(hub)?;
    let shown = snapshot::snapshot(hub, &agents, &hub.companion().identity());
    let permits = permits();
    let workspaces = projects(hub).into_iter().map(|project| {
        let own = project.id == who.home.id;
        let may = match policy::ask(Group::Read, who.caller, own) {
            Ask::Never => true,
            Ask::Once(permit) => permits.allows(&project.folder, permit),
            Ask::EveryTime => false,
        };
        let mut listed = json!({"id": project.id, "folder": project.folder, "yours": own});
        let more = if may {
            within(&shown, &project, who)
        } else {
            json!({"note": "Reading more of it asks the user first."})
        };
        if let (Some(listed), Value::Object(more)) = (listed.as_object_mut(), more) {
            listed.extend(more);
        }
        listed
    });
    let workspaces: Vec<Value> = workspaces.collect();
    let window = if errand::app(hub, &who.home).is_some() {
        "open: every tool works"
    } else {
        "closed: the browser_*, show_* and language server tools need it, and so does reading a thread that runs in the app; all others work"
    };
    Ok(json!({"window": window, "workspaces": workspaces}))
}

fn within(shown: &ide_companion::Snapshot, project: &Project, who: &Who) -> Value {
    let of = |kind: Kind| {
        (shown.sessions.iter()).filter(move |session| session.workspace == project.id && session.kind == kind)
    };
    let agents: Vec<Value> = (shown.workspaces.iter().filter(|w| w.id == project.id))
        .flat_map(|workspace| &workspace.agents)
        .filter(|agent| threads::can_start(&agent.id))
        .map(|agent| json!({"id": agent.id, "name": agent.name}))
        .collect();
    let threads: Vec<Value> = of(Kind::Agent)
        .filter(|tab| tab.thread.is_some())
        .map(|tab| {
            json!({
                "id": tab.thread, "title": tab.title, "agent": tab.agent, "state": status(tab.status),
                "doing": tab.detail, "yours": tab.thread.as_deref() == Some(who.key.as_str()),
            })
        })
        .collect();
    let terminals: Vec<Value> = of(Kind::Terminal)
        .map(|tab| json!({"id": tab.id, "title": tab.title, "state": status(tab.status)}))
        .collect();
    let orders: Vec<Value> = of(Kind::Order)
        .map(|tab| json!({"id": tab.id, "title": tab.title, "state": tab.detail}))
        .collect();
    json!({"agents": agents, "threads": threads, "terminals": terminals, "orders": orders})
}
