//! The user's other servers as an agent reaches them (E637, E638, E644): what they offer, work for them and the services
//! connected there. Each of them asks its own user; this one only says honestly how far something came.

use std::sync::Arc;

use ide_connectors::mcp;
use ide_connectors::rights::Role;
use ide_mcp::link::{Outcome, Reason};
use ide_mcp::reading::foreign;
use ide_peering::sent::{Entry, State};
use ide_peering::wire::{Errand, Part, Served, Stage};
use ide_server_factory::order_core::texts_of;
use serde_json::{Value, json};

use super::calls::{Call, Who};
use super::connectors;
use super::reading::pretty;
use crate::hub::Hub;
use crate::linked::give::{self, Giver, NotGiven};

const GUEST: &str = "This thread works for another server, so it may pass nothing on to a further one.";

fn words(state: State) -> &'static str {
    match state {
        State::NotSent => "not sent",
        State::Unclear => "unclear: it may have arrived, so do not repeat it",
        State::Taken(stage) => match stage {
            Stage::Asked => "waits for the user to allow it on that server",
            Stage::Running => "runs",
            Stage::Waiting => "waits for the user on that server",
            Stage::Done => "done; the user reads the result on that server",
            Stage::Failed => "failed on that server",
            Stage::Refused => "the user refused it",
            Stage::Lapsed => "nobody allowed it in time, or the servers were disconnected",
            Stage::Stopped => "stopped on that server",
            Stage::Missing => "never arrived",
            Stage::Unknown => "in a state only a newer version knows",
        },
    }
}

fn told(why: &NotGiven) -> Reason {
    match why {
        NotGiven::Refused { server, why } => {
            format!("{server} refused.\n{}", foreign("its refusal", &why.reason)).into()
        }
        why => why.told().into(),
    }
}

/// The work `id` that `who` gave, to `server` where one is named, as it stands now.
fn own_work(hub: &Arc<Hub>, who: &Who, (id, server): (&str, Option<&str>)) -> Result<Entry, Reason> {
    let known = hub.links().sent().and_then(|sent| sent.get(id).cloned());
    let is_own = |entry: &Entry| entry.by == who.key && server.is_none_or(|server| entry.server == server);
    if !known.is_some_and(|entry| is_own(&entry)) {
        let to = if server.is_some() { "that" } else { "another" };
        return Err(format!("You gave no such work to {to} server.").into());
    }
    connectors::from_elsewhere(hub, who);
    give::given(hub, id).ok_or_else(|| "This work is not known any more.".into())
}

fn shown(entry: &Entry) -> Value {
    json!({"work": entry.id, "server": entry.server, "state": words(entry.state)})
}

/// The other servers with what they offer, or how one piece of work stands.
pub(super) fn list(hub: &Arc<Hub>, call: &Call, who: &Who) -> Result<String, Reason> {
    if who.is_guest {
        return Err(GUEST.into());
    }
    let work = call.text("work");
    if !work.is_empty() {
        return Ok(pretty(&shown(&own_work(hub, who, (work, None))?)));
    }
    let others = give::others(hub);
    if others.is_empty() {
        return Ok("The user connected no other server. They do so in the settings under Servers.".to_owned());
    }
    connectors::from_elsewhere(hub, who);
    let servers: Vec<Value> = std::thread::scope(|scope| {
        let asked: Vec<_> = (others.iter())
            .map(|other| scope.spawn(|| give::offers(hub, &other.id)))
            .collect();
        (others.iter().zip(asked))
            .map(|(other, asked)| match asked.join() {
                Ok(Ok(offers)) => json!({"server": other.id, "name": other.name, "projects": offers.projects}),
                Ok(Err(why)) => json!({"server": other.id, "name": other.name, "problem": why.told()}),
                Err(_) => json!({"server": other.id, "name": other.name, "problem": "It could not be asked."}),
            })
            .collect()
    });
    Ok(foreign("the other servers", &pretty(&json!({"servers": servers}))))
}

pub(super) fn work(hub: &Arc<Hub>, call: &Call, who: &Who) -> Result<String, Reason> {
    if who.is_guest {
        return Err(GUEST.into());
    }
    let text = call.text("text").to_owned();
    let project = call.text("project").to_owned();
    let errand = match (call.text("continue"), call.text("agent")) {
        ("", _) if project.is_empty() => {
            return Err("Name the project on that server; `servers` lists them.".into());
        }
        ("", "") => {
            let (title, text) = texts_of(&text);
            Errand::Order { project, title, text }
        }
        ("", agent) => Errand::Start {
            project,
            agent: agent.to_owned(),
            text,
        },
        (earlier, _) => {
            own_work(hub, who, (earlier, Some(call.text("server"))))?;
            Errand::Continue {
                of: earlier.to_owned(),
                text,
            }
        }
    };
    call.go_on()?;
    // Its user is asked even where an automation is behind it: only an order set in one may do without.
    let by = Giver {
        key: &who.key,
        name: &who.name,
        is_automation: false,
    };
    connectors::from_elsewhere(hub, who);
    let entry = give::work(hub, call.text("server"), by, errand).map_err(|why| told(&why))?;
    Ok(pretty(&shown(&entry)))
}

/// Finds or uses a connector of another server.
pub(super) fn connector(hub: &Arc<Hub>, call: &Call, who: &Who) -> Result<Outcome, Reason> {
    if who.is_guest {
        return Err(GUEST.into());
    }
    let place = (call.text("server"), call.text("project"));
    if place.1.is_empty() {
        return Err("Name the project on that server; `servers` lists them.".into());
    }
    let by = Giver {
        key: &who.key,
        name: &who.name,
        is_automation: who.role == Role::Automation,
    };
    let connection = call.text("connection");
    // Before the other server can say anything, as its refusal is a text of its own too.
    connectors::from_elsewhere(hub, who);
    if call.tool.name == "find_connector_tools" {
        let connection = Some(connection).filter(|name| !name.is_empty());
        let found = give::services(hub, place, by, (call.text("query"), connection)).map_err(|why| told(&why))?;
        let listed = pretty(&json!({"connections": found.connections, "actions": found.actions}));
        return Ok(Outcome::text(foreign("the services connected there", &listed)));
    }
    let arguments = call.arguments.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let used = (connection, call.text("action"), arguments);
    call.go_on()?;
    let served = give::connector(hub, place, by, used, &|| !call.cancel.is_cancelled()).map_err(|why| told(&why))?;
    let source = format!("the service {connection} of another server");
    Ok(connectors::answer(&source, outcome(served)))
}

fn outcome(served: Served) -> mcp::Outcome {
    let parts = served.parts.into_iter().map(|part| match part {
        Part::Text(text) => mcp::Part::Text(text),
        Part::Picture { media_type, base64 } => mcp::Part::Picture { media_type, base64 },
    });
    mcp::Outcome {
        parts: parts.collect(),
        failed: served.failed,
    }
}
