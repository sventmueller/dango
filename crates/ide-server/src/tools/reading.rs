//! What runs and waits in the server, as an agent reads it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use ide_companion::{Action, Detail, Kind, Status, Want};
use ide_mcp::catalog::Group;
use ide_mcp::link::Reason;
use ide_mcp::policy::{self, Ask};
use ide_mcp::reading::{foreign, transcript};
use ide_server_cloud::{catalogue, snapshot};
use ide_thread::LimitStatus;
use serde_json::{Value, json};

use super::calls::{Call, Project, Who, is_open, projects, running, thread};
use super::{automations, connectors, effects, errand, past, permits, servers, threads};
use crate::hub::Hub;
use crate::sessions;

pub(super) fn run(hub: &Arc<Hub>, call: &Call, who: &Who, project: &Project) -> Result<String, Reason> {
    let workspace = project.id.clone();
    let text = |name: &str| call.text(name).to_owned();
    if matches!(call.tool.name, "automations" | "read_order" | "order_diff") {
        // What a script printed or an issue asked for, which others may have written.
        connectors::strange(hub, who);
    }
    match call.tool.name {
        "workspaces" => Ok(foreign("the open workspaces", &pretty(&listed(hub, who)?))),
        "read_thread" => read_thread(hub, call, who, project),
        "thread_changes" => thread_changes(hub, call, who),
        "past_threads" => past::list(hub, call, who, project),
        "automations" => automations::list(hub, project),
        "servers" => servers::list(hub, call, who),
        "usage" => usage(hub),
        "order_diff" => {
            let (session, file) = (text("order"), text("file"));
            fetch(hub, who, Want::OrderDiff { session, file }, "the diff")
        }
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
    let messages = call.number("messages").unwrap_or(20).clamp(1, 200);
    let messages = usize::try_from(messages).unwrap_or(20);
    let agents = running(hub)?;
    if !is_open(hub, call.text("thread"), &agents) {
        return past::read(hub, call, (who, project), messages);
    }
    connectors::pass(hub, call.text("thread"), &who.key);
    let found = thread(hub, call.text("thread"), &agents)?;
    let state = threads::state(hub, &found).words();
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

/// The checkpoints of a thread with the files changed since each, or the diff of one file.
fn thread_changes(hub: &Hub, call: &Call, who: &Who) -> Result<String, Reason> {
    connectors::pass(hub, call.text("thread"), &who.key);
    let found = thread(hub, call.text("thread"), &running(hub)?)?;
    let session = found.named(hub).ok_or("The thread is closed.")?;
    let want = Want::Changes {
        session: session.clone(),
    };
    let file = call.text("file").to_owned();
    if file.is_empty() {
        return fetch(hub, who, want, "the changes");
    }
    let checkpoint = match call.text("checkpoint") {
        "" => {
            let Some(Detail::Changes(changes)) = effects::act(hub, &Action::Fetch(want), who)? else {
                return Err("The thread has no checkpoints.".into());
            };
            // The newest come first.
            let first = changes.checkpoints.into_iter().next_back();
            first.ok_or("The thread has no checkpoints.")?.id
        }
        named => named.to_owned(),
    };
    let want = Want::CheckpointDiff {
        session,
        checkpoint,
        file,
    };
    fetch(hub, who, want, "the diff")
}

/// `seconds` since 1970 as a time of this machine.
pub(super) fn moment_of(seconds: u64) -> String {
    ide_core::clock::local_tm(seconds).map_or_else(String::new, |tm| {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min
        )
    })
}

pub(super) fn moment(time: SystemTime) -> String {
    let since = time.duration_since(SystemTime::UNIX_EPOCH);
    moment_of(since.map(|since| since.as_secs()).unwrap_or_default())
}

/// How much of a plan's window is used, in percent, and when it starts over.
#[derive(Debug, Default)]
struct Window {
    used: Option<u32>,
    refused: bool,
    resets: Option<SystemTime>,
}

/// What the agents used of their plans: what running threads heard last, else what the app read of the active account,
/// whose name stays out.
fn usage(hub: &Hub) -> Result<String, Reason> {
    let mut agents: BTreeMap<String, BTreeMap<String, Window>> = BTreeMap::new();
    let accounts = hub.tabs().kept().accounts.map(|(_, accounts)| accounts.agents);
    for agent in accounts.into_iter().flatten() {
        let windows = agents.entry(catalogue::key(&agent.agent)).or_default();
        let active = agent
            .accounts
            .into_iter()
            .filter(|account| account.active && !account.key);
        for shown in active.flat_map(|account| account.usage) {
            let used = Some(u32::from(shown.percent));
            windows.insert(
                shown.window,
                Window {
                    used,
                    ..Window::default()
                },
            );
        }
    }
    for running in running(hub)? {
        let windows = agents.entry(catalogue::key(running.thread.agent())).or_default();
        let current = |resets: Option<SystemTime>| resets.is_none_or(|resets| resets > SystemTime::now());
        for limit in running
            .thread
            .rate_limits()
            .iter()
            .filter(|limit| current(limit.resets_at))
        {
            let window = windows.entry(limit.window.clone()).or_default();
            // Of two threads the one that heard of a later window, or of more used in the same, is newer.
            window.used = percent(limit.utilization).max(window.used.filter(|_| limit.resets_at >= window.resets));
            window.refused |= limit.status == LimitStatus::Rejected;
            window.resets = window.resets.max(limit.resets_at);
        }
    }
    let lines: Vec<String> = (agents.iter())
        .flat_map(|(agent, windows)| windows.iter().map(move |(name, window)| window.line(agent, name)))
        .collect();
    if lines.is_empty() {
        return Ok("Nothing is known of the plans yet; an agent says it once it worked.".to_owned());
    }
    Ok(lines.join("\n"))
}

fn percent(utilization: Option<f64>) -> Option<u32> {
    let percent = (utilization? * 100.0).round().clamp(0.0, 100.0);
    (0..=100).find(|whole| f64::from(*whole) >= percent)
}

impl Window {
    fn line(&self, agent: &str, name: &str) -> String {
        let used = (self.used).map_or_else(|| "use unknown".to_owned(), |used| format!("{used} % used"));
        let refused = if self.refused { ", at its limit" } else { "" };
        let resets = (self.resets).map_or_else(String::new, |at| format!(", starts over {}", moment(at)));
        format!("{agent} {name}: {used}{refused}{resets}")
    }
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

pub(super) fn pretty(value: &Value) -> String {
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
        "closed: the browser_*, show_* and test tools need it, as do changes through the language servers and reading a thread that runs in the app; all others work"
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
