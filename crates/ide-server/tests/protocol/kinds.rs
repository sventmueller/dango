//! What each file of a folder holds: messages whole, and the contents they carry on their own.

use std::collections::BTreeMap;

use ide_wire::capability::{
    ACCOUNTS, AUTOMATIONS, CENTRAL, CI, CLOUD, CONNECTORS, MAC_CONTROL, MAC_SOURCES, ORDERS, PHONE, SERVERS, SESSIONS,
    TOOLS, WINDOW,
};
use ide_wire::session::{Kind, Verb};
use ide_wire::{Answered, Call, Content, Event, Incoming, Message, Reply};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::shape::{self, Shape};

/// A line of a file as its type read it.
pub(crate) struct Line {
    /// The line as this build writes it.
    pub(crate) written: Value,
    pub(crate) shape: Shape,
    /// The capability without which a peer never gets it.
    pub(crate) needs: Option<String>,
}

type Read = fn(&str) -> Result<Line, String>;

pub(crate) const KINDS: &[(&str, Read)] = &[
    ("calls", message),
    ("replies", reply),
    ("events", message),
    ("session_calls", message),
    ("session_replies", reply),
    ("launches", |text| {
        content::<ide_session::PortableLaunch>(text, SESSIONS)
    }),
    ("launch_errors", |text| {
        content::<ide_session::LaunchError>(text, SESSIONS)
    }),
    ("phone_calls", |text| {
        content::<ide_companion::wire::PhoneCall>(text, PHONE)
    }),
    ("phone_events", |text| {
        content::<ide_companion::wire::PhoneEvent>(text, PHONE)
    }),
    ("phone_commands", |text| content::<ide_companion::Command>(text, PHONE)),
    ("phone_actions", |text| content::<ide_companion::Action>(text, PHONE)),
    ("phone_answers", |text| content::<ide_companion::Answered>(text, PHONE)),
    ("phone_forwarded", |text| {
        content::<ide_companion::Forwarded>(text, PHONE)
    }),
    ("phone_snapshots", |text| {
        content::<ide_companion::Snapshot>(text, PHONE)
    }),
    ("phone_threads", |text| {
        content::<ide_companion::ThreadView>(text, PHONE)
    }),
    ("window_calls", |text| {
        content::<ide_companion::wire::WindowCall>(text, WINDOW)
    }),
    ("window_events", |text| {
        content::<ide_companion::wire::WindowEvent>(text, WINDOW)
    }),
    ("window_reports", |text| content::<ide_companion::Report>(text, WINDOW)),
    ("orders_calls", |text| {
        content::<ide_leitstand::wire::Call>(text, ORDERS)
    }),
    ("orders_events", |text| {
        content::<ide_leitstand::wire::Event>(text, ORDERS)
    }),
    ("orders_asks", |text| content::<ide_leitstand::wire::Ask>(text, ORDERS)),
    ("orders_notices", |text| {
        content::<ide_leitstand::wire::Notices>(text, ORDERS)
    }),
    ("orders_sessions", |text| {
        content::<ide_leitstand::wire::FoundSession>(text, ORDERS)
    }),
    ("orders_accounts", |text| {
        content::<ide_leitstand::wire::Account>(text, ORDERS)
    }),
    ("orders_forges", |text| {
        content::<ide_leitstand::wire::Forge>(text, ORDERS)
    }),
    ("orders_infos", |text| content::<ide_wire::OrdersInfo>(text, ORDERS)),
    ("ci_calls", |text| content::<ide_ci::wire::Call>(text, CI)),
    ("accounts_calls", |text| {
        content::<ide_accounts::wire::Call>(text, ACCOUNTS)
    }),
    ("accounts_lists", |text| {
        content::<ide_accounts::wire::AccountList>(text, ACCOUNTS)
    }),
    ("accounts_added", |text| {
        content::<ide_accounts::wire::Added>(text, ACCOUNTS)
    }),
    ("automations_calls", |text| {
        content::<ide_automations::wire::Call>(text, AUTOMATIONS)
    }),
    ("automations_lists", |text| {
        content::<ide_automations::wire::AutomationList>(text, AUTOMATIONS)
    }),
    ("automations_runs", |text| {
        content::<ide_automations::Run>(text, AUTOMATIONS)
    }),
    ("automations_run_lists", |text| {
        content::<ide_automations::wire::RunList>(text, AUTOMATIONS)
    }),
    ("automations_projects", |text| {
        content::<ide_automations::wire::ProjectOrders>(text, AUTOMATIONS)
    }),
    ("automations_targets", |text| {
        content::<ide_automations::wire::Targets>(text, AUTOMATIONS)
    }),
    ("connectors_calls", |text| {
        content::<ide_connectors::wire::Call>(text, CONNECTORS)
    }),
    ("connectors_lists", |text| {
        content::<ide_connectors::wire::List>(text, CONNECTORS)
    }),
    ("connectors_steps", |text| {
        content::<ide_connectors::wire::Step>(text, CONNECTORS)
    }),
    ("connectors_connected", |text| {
        content::<ide_connectors::wire::Connected>(text, CONNECTORS)
    }),
    ("connectors_models", |text| {
        content::<ide_connectors::wire::Models>(text, CONNECTORS)
    }),
    ("connectors_marks", |text| {
        content::<ide_connectors::rights::Marks>(text, CONNECTORS)
    }),
    ("central_calls", |text| {
        content::<ide_central::wire::Call>(text, CENTRAL)
    }),
    ("central_events", |text| {
        content::<ide_central::wire::Event>(text, CENTRAL)
    }),
    ("central_overviews", |text| {
        content::<ide_central::wire::CentralOverview>(text, CENTRAL)
    }),
    ("central_settings", |text| {
        content::<ide_central::wire::CentralSettings>(text, CENTRAL)
    }),
    ("servers_calls", |text| {
        content::<ide_peering::wire::Call>(text, SERVERS)
    }),
    ("servers_asks", |text| content::<ide_peering::wire::Ask>(text, SERVERS)),
    ("servers_offers", |text| {
        content::<ide_peering::wire::Offers>(text, SERVERS)
    }),
    ("servers_standings", |text| {
        content::<ide_peering::wire::Standing>(text, SERVERS)
    }),
    ("servers_services", |text| {
        content::<ide_peering::wire::Services>(text, SERVERS)
    }),
    ("servers_served", |text| {
        content::<ide_peering::wire::Served>(text, SERVERS)
    }),
    ("servers_invitations", |text| {
        content::<ide_peering::wire::Invitation>(text, SERVERS)
    }),
    ("servers_lists", |text| {
        content::<ide_peering::wire::Servers>(text, SERVERS)
    }),
    ("servers_centrals", |text| {
        content::<ide_peering::wire::CentralPlace>(text, SERVERS)
    }),
    ("servers_claims", |text| {
        content::<ide_peering::wire::CentralClaim>(text, SERVERS)
    }),
    ("servers_moved", |text| {
        content::<ide_peering::wire::Moved>(text, SERVERS)
    }),
    ("servers_states", |text| {
        content::<ide_peering::wire::SharedState>(text, SERVERS)
    }),
    ("central_talks", |text| {
        content::<ide_central::wire::Talk>(text, CENTRAL)
    }),
    ("central_entries", |text| {
        content::<ide_central::wire::Entries>(text, CENTRAL)
    }),
    ("central_memories", |text| {
        content::<ide_central::wire::Memory>(text, CENTRAL)
    }),
    ("central_versions", |text| {
        content::<ide_central::wire::Versions>(text, CENTRAL)
    }),
    ("central_exports", |text| {
        content::<ide_central::wire::Export>(text, CENTRAL)
    }),
    ("central_operators", |text| {
        content::<ide_central::wire::Operators>(text, CENTRAL)
    }),
    ("central_sign_ins", |text| {
        content::<ide_central::wire::SignInLine>(text, CENTRAL)
    }),
    ("central_drafts", |text| {
        content::<ide_central::wire::Drafts>(text, CENTRAL)
    }),
    ("central_files", |text| {
        content::<ide_central::wire::AttachedFile>(text, CENTRAL)
    }),
    ("central_plans", |text| {
        content::<ide_central::wire::Plans>(text, CENTRAL)
    }),
    ("central_runs", |text| {
        content::<ide_central::wire::AutomationRuns>(text, CENTRAL)
    }),
    ("central_tasks", |text| {
        content::<ide_central::wire::Tasks>(text, CENTRAL)
    }),
    ("central_sources", |text| {
        content::<ide_central::wire::CentralSources>(text, CENTRAL)
    }),
    ("mac_control_calls", |text| {
        content::<ide_mac_control::settings::Call>(text, MAC_CONTROL)
    }),
    ("mac_control_events", |text| {
        content::<ide_mac_control::settings::Event>(text, MAC_CONTROL)
    }),
    ("mac_control_pages", |text| {
        content::<ide_mac_control::settings::MacControl>(text, MAC_CONTROL)
    }),
    ("mac_sources_calls", |text| {
        content::<ide_mac_sources::settings::Call>(text, MAC_SOURCES)
    }),
    ("mac_sources_events", |text| {
        content::<ide_mac_sources::settings::Event>(text, MAC_SOURCES)
    }),
    ("mac_sources_pages", |text| {
        content::<ide_mac_sources::settings::MacSources>(text, MAC_SOURCES)
    }),
    ("tools_errands", |text| content::<ide_mcp::wire::Errand>(text, TOOLS)),
    ("tools_verdicts", |text| content::<ide_mcp::wire::Verdict>(text, TOOLS)),
    ("tools_outcomes", |text| content::<ide_mcp::link::Outcome>(text, TOOLS)),
    ("tools_calls", |text| content::<ide_mcp::wire::Call>(text, TOOLS)),
    ("cloud_infos", |text| content::<ide_wire::CloudInfo>(text, CLOUD)),
];

pub(crate) fn read(file: &str, text: &str) -> Result<Line, String> {
    match KINDS.iter().find(|(name, _)| *name == file) {
        Some((_, read)) => read(text),
        None => Err("no one reads this kind of file".to_owned()),
    }
}

fn words(error: impl ToString) -> String {
    error.to_string()
}

fn content<T: DeserializeOwned + Serialize>(text: &str, subject: &str) -> Result<Line, String> {
    let read: T = serde_json::from_str(text).map_err(words)?;
    let written = serde_json::to_value(&read).map_err(words)?;
    let mut shape = shape::of(&read);
    let reread = |json: &Value| serde_json::to_value(serde_json::from_value::<T>(json.clone()).ok()?).ok();
    shape::join(&mut shape, shape::of_open("", &written, &[], &reread));
    Ok(Line {
        written,
        shape,
        needs: Some(subject.to_owned()),
    })
}

/// `content` as this build writes it once `T` read it, as the methods on a session hold it, and its shape where it is
/// `wanted`.
fn held<T: DeserializeOwned + Serialize>(content: &Content, wanted: bool) -> Result<(Content, Shape), String> {
    let held: T = content.read().map_err(words)?;
    let shape = if wanted { shape::of(&held) } else { Shape::new() };
    Ok((Content::of(&held).map_err(words)?, shape))
}

/// [`held`] for the call `content` of the method `verb`.
fn called(verb: &Verb, content: &Content, wanted: bool) -> Result<(Content, Shape), String> {
    match verb.kind {
        Kind::Command => held::<ide_session::Command>(content, wanted),
        Kind::Agent => held::<ide_session::HandleCall>(content, wanted),
    }
}

/// [`held`] for the answer `content` of the method `verb`.
fn answer(verb: &Verb, content: &Content, wanted: bool) -> Result<(Content, Shape), String> {
    match verb.kind {
        Kind::Command => held::<ide_session::Reply>(content, wanted),
        Kind::Agent => held::<ide_session::HandleReply>(content, wanted),
    }
}

fn message(text: &str) -> Result<Line, String> {
    let (message, mut shape, needs) = understood(text.as_bytes(), true)?;
    let written = body(&message)?;
    let method = written["method"].as_str().unwrap_or_default();
    let named: Vec<_> = match &message {
        Message::Call { call, .. } if call.verb().is_some() => vec![("/params", method.to_owned())],
        _ => Vec::new(),
    };
    let reread = |json: &Value| body(&understood(json.to_string().as_bytes(), false).ok()?.0).ok();
    shape::join(&mut shape, shape::of_open(method, &written, &named, &reread));
    Ok(Line { written, shape, needs })
}

/// The call or notification in `text`, its shape where it is `wanted`, and the capability it needs.
fn understood(text: &[u8], wanted: bool) -> Result<(Message, Shape, Option<String>), String> {
    Ok(match Incoming::read(text) {
        Incoming::Call { call: Ok(mut call), id } => {
            let verb = call.verb();
            let shape = match &mut call {
                Call::Addon { .. } => Shape::new(),
                Call::Unknown(name) => return Err(format!("this build does not know the call {name}")),
                Call::Session { command: content, .. } | Call::SessionHandle { call: content, .. } => {
                    let shape;
                    (*content, shape) = called(verb.ok_or("the call has no method")?, content, wanted)?;
                    shape
                }
                call if wanted => shape::of(call),
                _ => Shape::new(),
            };
            let needs = call.needs().map(str::to_owned);
            (Message::Call { id, call }, shape, needs)
        }
        Incoming::Event(event) => {
            let shape = match &event {
                Event::Addon { .. } => Shape::new(),
                Event::Unknown(why) => return Err(format!("this build does not know the event: {why}")),
                event if wanted => shape::of(event),
                _ => Shape::new(),
            };
            let needs = event.needs().map(str::to_owned);
            (Message::Event(event), shape, needs)
        }
        other => return Err(format!("{other:?}")),
    })
}

/// A response beside the method of the request it answers, which alone tells what the result is.
#[derive(Deserialize)]
struct Response {
    method: String,
    response: Value,
}

/// A recorded call of each method.
pub(crate) fn calls() -> BTreeMap<String, Call> {
    let mut recorded = crate::recorded();
    let lines = ["calls", "session_calls"].map(|file| recorded.remove(file).unwrap_or_default());
    (lines.iter().flatten())
        .filter_map(|line| match Incoming::read(line.as_bytes()) {
            Incoming::Call { call: Ok(call), .. } => {
                let method = serde_json::from_str::<Value>(line).ok()?["method"].as_str()?.to_owned();
                Some((method, call))
            }
            _ => None,
        })
        .collect()
}

fn reply(text: &str) -> Result<Line, String> {
    reply_to(text, &calls())
}

/// Reads the response `text` as the answer to its call among `calls`.
pub(crate) fn reply_to(text: &str, calls: &BTreeMap<String, Call>) -> Result<Line, String> {
    let Response { method, response } = serde_json::from_str(text).map_err(words)?;
    let call = (calls.get(&method)).ok_or_else(|| format!("no recorded call has the method {method}"))?;
    let (response, mut shape) = answered(&response, call, true)?;
    let named: Vec<_> = (call.verb().iter())
        .map(|verb| ("/result", format!("{} answers", verb.method)))
        .collect();
    let reread = |json: &Value| Some(answered(json, call, false).ok()?.0);
    shape::join(&mut shape, shape::of_open(&method, &response, &named, &reread));
    Ok(Line {
        written: json!({ "method": method, "response": response }),
        shape,
        needs: call.needs().map(str::to_owned),
    })
}

/// `response` as this build writes it after it read it as the answer to `call`, and its shape where it is `wanted`.
fn answered(response: &Value, call: &Call, wanted: bool) -> Result<(Value, Shape), String> {
    let Incoming::Reply { id, reply } = Incoming::read(response.to_string().as_bytes()) else {
        return Err("this is no response".to_owned());
    };
    let reply = Answered::read(reply, call.expects()).map_err(words)?;
    let (shape, reply) = match (call.verb(), reply) {
        (Some(verb), Reply::Answer(Some(answer))) => {
            let (answer, shape) = self::answer(verb, &answer, wanted)?;
            (
                shape,
                verb.told(Reply::Answer(Some(answer)))
                    .map_err(|error| error.to_string())?,
            )
        }
        (_, reply) if wanted => (shape::of(&reply), reply),
        (_, reply) => (Shape::new(), reply),
    };
    Ok((body(&Message::Reply { id, reply })?, shape))
}

fn body(message: &Message) -> Result<Value, String> {
    serde_json::from_slice(&message.to_body().map_err(words)?).map_err(words)
}
