//! An order with connected services that an agent asks for (docs/phase-42.md, E617): it is made only once the user read
//! all of it and agreed, and as exactly that.

use std::time::Duration;

use ide_connectors::desk::Desk;
use ide_connectors::rights::Role;
use ide_connectors::wire::LimitedAgent;
use ide_factory::options::{Flow, NewOrder};
use ide_factory::services::{MOST_USES, OrderServices, ServiceUse};
use ide_leitstand::model::words::refusal;
use ide_leitstand::wire::{Call as FactoryCall, Ordered};
use ide_mcp::link::Reason;
use ide_server_factory::order_core::texts_of;
use ide_thread::ThreadId;
use serde_json::Value;
use splat_i18n::{t, tf};

use super::asking;
use super::calls::{Call, Project, Who};
use super::words::Words;
use crate::hub::Hub;
use crate::limited::{offers, order, order_tools};

/// How long making the order may take, which looks at the project's Git repository.
const MAKING: Duration = Duration::from_secs(60);
/// The most characters of an order the user is asked about, all of which a phone shows too.
const ASKED: usize = 20_000;

/// Whether `call` is for an order with connected services.
pub(super) fn asks(call: &Call) -> bool {
    let mut named = ["services", "agent", "model"]
        .iter()
        .filter_map(|name| call.arguments.get(*name));
    call.tool.name == "new_order" && named.any(|value| !value.is_null())
}

/// Has the user agree to the order `call` asks for and makes it.
pub(super) fn make(hub: &Hub, call: &Call, (who, project): (&Who, &Project)) -> Result<String, Reason> {
    // What strangers wrote may stand behind an automation, and nobody follows its agent.
    if !matches!(who.role, Role::Thread | Role::Outside) {
        return Err("Only an agent the user works with can ask for connected services.".into());
    }
    let desk = hub.connectors().desk().ok_or("This server has no connectors.")?;
    let (uses, lines) = uses(desk, project, call)?;
    let offered = offers::agents(hub);
    let (agent, model) = worker(&offered, call)?;
    let (title, goal) = texts_of(call.text("text"));
    if title.is_empty() {
        return Err("The order needs a text.".into());
    }
    let mut services = OrderServices {
        agent: agent.id.clone(),
        model,
        uses,
        agreed: String::new(),
    };
    let agreement = |services: &OrderServices| {
        order::agreement(hub, &project.folder, services).map_err(|why| Reason::from(why.to_string()))
    };
    let agreed = agreement(&services)?;
    let model = (hub.connectors().models.get()).and_then(|models| models.access(&services.model).ok());
    let model = model.map(|access| format!("{} · {}", access.endpoint.name, access.model));
    let words = words(
        (who, project),
        (&title, &goal),
        (&agent.name, &model.unwrap_or_default()),
        &lines,
    )?;
    asking::ask_app(hub, (who, project), call.tool.name, words, &call.cancel)?;
    if agreement(&services)? != agreed {
        return Err(
            "The connected services changed while the user was asked, so nothing was done. Call this again.".into(),
        );
    }
    call.go_on()?;
    services.agreed = agreed;
    let made = FactoryCall::New {
        root: project.folder.clone(),
        order: Box::new(NewOrder {
            title,
            goal,
            flow: Flow::Single,
            services: Some(Box::new(services)),
            ..NewOrder::default()
        }),
        once: ThreadId::new().to_string(),
    };
    match hub.factory().ask::<Ordered>(made, MAKING) {
        Some(Ordered(Ok(_))) => {
            Ok("The user agreed, and the order runs in the Software Factory; `workspaces` lists it.".to_owned())
        }
        Some(Ordered(Err(refused))) => {
            let why: Vec<String> = refused.iter().map(refusal).collect();
            Err(why.join(" ").into())
        }
        None => Err("The Software Factory did not answer; look at `workspaces` before you try again.".into()),
    }
}

/// The actions `call` names, with a line for the user on each.
fn uses(desk: &Desk, project: &Project, call: &Call) -> Result<(Vec<ServiceUse>, Vec<String>), Reason> {
    let named: Vec<&str> = (call.arguments.get("services").and_then(Value::as_array))
        .map(|all| all.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if named.is_empty() || named.len() > MOST_USES {
        return Err(Reason::from(format!(
            "Name between one and {MOST_USES} actions in `services`."
        )));
    }
    let connected = desk.of_project(&project.folder);
    let mut uses: Vec<ServiceUse> = Vec::new();
    let mut lines = Vec::new();
    for name in named {
        // Both the connection's name and the action's may hold a slash.
        let found = connected.iter().find_map(|listed| {
            let action = name.strip_prefix(&*listed.name)?.strip_prefix('/')?;
            let connection = desk.get(&listed.id)?;
            let action = connection.actions.iter().find(|one| one.name == action)?.clone();
            Some((connection, action))
        });
        let (connection, action) = found.ok_or_else(|| {
            format!("There is no `{name}`; `find_connector_tools` names the connections and their actions.")
        })?;
        order_tools::unfit(&action, connection.setting(&action))
            .map_err(|why| format!("An order cannot use `{name}`: {why}"))?;
        lines.push(format!("{}: {}", connection.name, action.name));
        uses.push(ServiceUse {
            connection: connection.id.clone(),
            action: action.name,
        });
    }
    Ok((uses, lines))
}

/// The agent and the model `call` names among `offered`, whose ways out are named where it does not.
fn worker<'a>(offered: &'a [LimitedAgent], call: &Call) -> Result<(&'a LimitedAgent, String), Reason> {
    let choices = || {
        let lines = offered.iter().map(|agent| match &agent.refused {
            Some(why) => format!("{}: not possible, {why}", agent.id),
            None => format!("{}: {}", agent.id, agent.models.join(", ")),
        });
        format!(
            "Name an `agent` and one of its models as `model`:\n{}",
            lines.collect::<Vec<_>>().join("\n")
        )
    };
    let model = call.text("model");
    let agent = offered.iter().find(|agent| agent.id == call.text("agent"));
    let agent = agent.filter(|agent| agent.refused.is_none() && agent.models.iter().any(|id| id == model));
    Ok((agent.ok_or_else(choices)?, model.to_owned()))
}

fn words(
    (who, project): (&Who, &Project),
    (title, goal): (&str, &str),
    (agent, model): (&str, &str),
    lines: &[String],
) -> Result<Words, Reason> {
    let text = format!("{title}\n\n{goal}\n\n{}", lines.join("\n"));
    let long = text.chars().count();
    if long > ASKED {
        return Err(Reason::from(format!(
            "This order has {long} characters; the user is only asked about what they can read whole, of at most {ASKED}. Shorten it."
        )));
    }
    let detail = tf(
        "{} arbeitet daran mit {} in abgeschotteter Umgebung und liest dabei ohne Rückfrage aus den genannten Diensten. Was er liest, geht an dieses Modell.",
        &[agent, model],
    );
    Ok(Words {
        title: tf(
            "Darf „{}“ in „{}“ einen Auftrag mit verbundenen Diensten anlegen?",
            &[&who.name, &project.name],
        ),
        detail: format!("{detail}\n{}", t("Du bestätigst genau diesen Text und diese Aktionen.")),
        command: Some(text),
        always: None,
    })
}
