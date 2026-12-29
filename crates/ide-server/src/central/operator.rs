//! Who answers as the central agent (docs/phase-43.md, E624, A5): the server's own agent, always, or a coding agent
//! whose version proved the hull, with a model of the server.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ide_agent::{Block, Cancel, Delta, Message, Provider, Request, Role, Stop, ToolSpec};
use ide_central::tools::{self as offered};
use ide_central::wire::{OfferedModel, Operator, OperatorChoice, Operators, Spent};
use ide_server_cloud::catalogue;
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use super::kept::{self, Halt};
use crate::hub::Hub;
use crate::limited::agents::{self, Agent, NotDone, SignIn, Works};
use crate::limited::exit::Allowance;
use crate::limited::leftovers;
use crate::limited::offers;
use crate::limited::toolbox::Toolbox;
use crate::models::{Access, NoModel};
use crate::programs::{NotOffered, Programs};

/// The id of the server's own agent.
const OWN: &str = "own";
/// How often the own agent may use tools for one answer.
const ROUNDS: usize = 40;
/// The most the tools may bring for one answer, in bytes.
const BROUGHT: usize = 600_000;
/// The longest a coding agent works on one answer.
const LONGEST: Duration = Duration::from_secs(30 * 60);
const ALLOWANCE: Allowance = Allowance {
    requests: 100,
    tokens: 10_000_000,
};

pub(super) enum Engine {
    Own(Provider, String),
    Foreign {
        agent: Agent,
        program: PathBuf,
        access: Access,
        /// What stays out of its reach.
        hides: Vec<PathBuf>,
    },
}

/// What the model is told.
pub(super) struct Told {
    pub(super) system: String,
    pub(super) talk: String,
}

/// Hears what a model says while it works.
pub(super) trait Hears {
    /// More of what it writes.
    fn more(&mut self, text: &str);
    /// It ended a message, with what it took to write it.
    fn ended(&mut self, spent: Spent) -> Result<(), Halt>;
}

fn refused(why: impl ToString) -> Refusal {
    Refusal::coded(refusal::FAILED, why.to_string())
}

fn own_name() -> String {
    t("Eigener Agent").to_owned()
}

/// The name of the agent `operator` names.
pub(super) fn name(operator: &Operator) -> String {
    Agent::of(&operator.agent).map_or_else(own_name, |agent| agent.name().to_owned())
}

pub(super) fn offered(hub: &Hub) -> Result<Operators, Refusal> {
    let chosen = kept::with(hub, |kept| Ok(kept.sources.chosen().operator.clone()))?;
    let models = hub.connectors().models.get().map(crate::models::Models::listed);
    let models: Vec<OfferedModel> = (models.unwrap_or_default().into_iter())
        .map(|model| OfferedModel {
            id: model.endpoint.id,
            name: model.endpoint.name,
            model: model.model,
        })
        .collect();
    let own = OperatorChoice {
        id: OWN.to_owned(),
        name: own_name(),
        refused: None,
        models: models.iter().map(|model| model.id.clone()).collect(),
    };
    let others = offers::agents(hub).into_iter().map(|agent| OperatorChoice {
        id: agent.id,
        name: agent.name,
        refused: agent.refused,
        models: agent.models,
    });
    let agents: Vec<OperatorChoice> = std::iter::once(own).chain(others).collect();
    let suggested = if chosen.is_none() {
        suggested(hub, &agents)
    } else {
        None
    };
    Ok(Operators {
        chosen,
        suggested,
        agents,
        models,
    })
}

/// The agent the user worked with last, where it can be the operator.
fn suggested(hub: &Hub, agents: &[OperatorChoice]) -> Option<Operator> {
    let kept = hub.tabs().kept();
    let threads = kept.workspaces.iter().flat_map(|workspace| workspace.tabs.iter().rev());
    let last = threads.filter_map(|tab| tab.agent.as_deref()).map(catalogue::key);
    let mut fits = last.filter_map(|key| {
        let agent = agents.iter().find(|agent| agent.id == key && agent.refused.is_none())?;
        Some(Operator {
            agent: agent.id.clone(),
            model: agent.models.first()?.clone(),
        })
    });
    fits.next()
}

/// Takes the user's choice where it can answer now.
pub(super) fn choose(hub: &Hub, operator: Operator) -> Result<(), Refusal> {
    if operator.agent != OWN && Agent::of(&operator.agent).is_none() {
        return Err(refused(t("Diesen Agenten kennt der Server nicht.")));
    }
    engine(hub, &operator)?;
    kept::with(hub, |kept| {
        kept.history.stir();
        kept.sources.change(|chosen| chosen.operator = Some(operator))
    })
}

/// `operator`, ready to be asked. A coding agent that is still to be loaded is refused until then.
pub(super) fn engine(hub: &Hub, operator: &Operator) -> Result<Engine, Refusal> {
    engine_with(hub, operator, |agents, agent| agents.program(agent))
}

/// The same for work nobody watches, which waits for the agent unless `cancel` ends it.
pub(super) fn engine_waiting(hub: &Hub, operator: &Operator, cancel: &Cancel) -> Result<Engine, Refusal> {
    engine_with(hub, operator, |agents, agent| agents.ready(agent, cancel))
}

fn engine_with(
    hub: &Hub,
    operator: &Operator,
    program: impl FnOnce(&Programs, Agent) -> Result<PathBuf, NotOffered>,
) -> Result<Engine, Refusal> {
    let models = hub.connectors().models.get();
    let models = models.ok_or_else(|| refused(NoModel::Gone))?;
    let Some(agent) = Agent::of(&operator.agent) else {
        let (provider, model) = models.provider(&operator.model).map_err(refused)?;
        return Ok(Engine::Own(provider, model));
    };
    let access = models.access(&operator.model).map_err(refused)?;
    agent.dialect(&SignIn::Model(access)).map_err(refused)?;
    let hides = hub.connectors().folder.get().cloned().into_iter();
    Ok(Engine::Foreign {
        agent,
        program: program(&hub.connectors().agents, agent).map_err(refused)?,
        access: models.access(&operator.model).map_err(refused)?,
        hides: hides.chain(hub.central().all_sealed()).collect(),
    })
}

impl Engine {
    /// Has the model answer `told` with `tools`, none of which it has where there are none. What it says is heard by
    /// `hears`.
    pub(super) fn ask(
        self,
        told: &Told,
        tools: Option<Arc<dyn Toolbox>>,
        cancel: &Cancel,
        hears: &mut dyn Hears,
    ) -> Result<(), Halt> {
        match self {
            Engine::Own(provider, model) => own((&provider, &model), told, tools.as_deref(), cancel, hears),
            Engine::Foreign {
                agent,
                program,
                access,
                hides,
            } => {
                let works = Works {
                    writes: Vec::new(),
                    reads: Vec::new(),
                    env: Vec::new(),
                    tools: tools.unwrap_or_else(|| Arc::new(NoTools)),
                    bare: true,
                    spent: Box::new(|_| {}),
                };
                foreign((agent, program, access), told, (hides, works), cancel, hears)
            }
        }
    }
}

struct NoTools;

impl Toolbox for NoTools {
    fn names(&self) -> Vec<&'static str> {
        Vec::new()
    }

    fn known(&self) -> &str {
        ""
    }

    fn listed(&self) -> Vec<serde_json::Value> {
        Vec::new()
    }

    fn call(&self, name: &str, _: &serde_json::Value) -> ide_mcp::link::Outcome {
        ide_mcp::link::Outcome::failed(format!("There is no tool `{name}`."))
    }
}

fn own(
    (provider, model): (&Provider, &str),
    told: &Told,
    tools: Option<&dyn Toolbox>,
    cancel: &Cancel,
    hears: &mut dyn Hears,
) -> Result<(), Halt> {
    let listed = offered::ALL.iter().filter(|_| tools.is_some());
    let specs: Vec<ToolSpec> = listed
        .map(|tool| ToolSpec {
            name: tool.name.to_owned(),
            description: tool.description.to_owned(),
            schema: tool.schema(),
        })
        .collect();
    let mut messages = vec![Message::user(&told.talk)];
    let mut left = BROUGHT;
    for round in 0..ROUNDS {
        // It has to come to an end with what it has read.
        let ends = round + 1 == ROUNDS || left == 0;
        let request = Request {
            model,
            system: &told.system,
            messages: &messages,
            tools: if ends { &[] } else { &specs },
            max_tokens: None,
            effort: None,
        };
        let reply = provider.stream(&request, cancel, &mut |delta| {
            if let Delta::Text(more) = delta {
                hears.more(&more);
            }
        });
        if cancel.is_cancelled() {
            return Err(Halt::Stopped);
        }
        let reply = reply.map_err(|error| Halt::Failed(NoModel::Unasked(error).to_string()))?;
        let usage = &reply.usage;
        hears.ended(Spent {
            requests: 1,
            input: usage.input + usage.cache_read + usage.cache_write,
            output: usage.output,
        })?;
        let tools = match (&reply.stop, tools) {
            (Stop::ToolUse, Some(tools)) if !ends => tools,
            (Stop::EndTurn, _) => return Ok(()),
            (Stop::Cancelled, _) => return Err(Halt::Stopped),
            (Stop::Refusal(_), _) => return Err(Halt::Failed(t("Das Modell hat die Aufgabe abgelehnt.").to_owned())),
            _ => return Err(Halt::Failed(t("Das Modell kam zu keinem Ende.").to_owned())),
        };
        let results = results(&reply.message, tools, cancel, &mut left)?;
        messages.push(reply.message);
        messages.push(Message {
            role: Role::User,
            content: results,
        });
    }
    Err(Halt::Failed(t("Das Modell kam zu keinem Ende.").to_owned()))
}

fn results(message: &Message, tools: &dyn Toolbox, cancel: &Cancel, left: &mut usize) -> Result<Vec<Block>, Halt> {
    let mut results = Vec::new();
    for (id, name, input) in message.tool_uses() {
        if cancel.is_cancelled() {
            return Err(Halt::Stopped);
        }
        let outcome = tools.call(name, input);
        let texts = outcome.parts.into_iter().filter_map(|part| match part {
            ide_mcp::link::Part::Text(text) => Some(text),
            ide_mcp::link::Part::Picture { .. } => None,
        });
        let text = crate::limited::files::start(&texts.collect::<Vec<_>>().join("\n"), *left);
        *left = left.saturating_sub(text.len());
        results.push(Block::ToolResult {
            tool_use_id: id.to_owned(),
            name: name.to_owned(),
            content: text,
            is_error: outcome.failed,
            note: None,
        });
    }
    Ok(results)
}

/// One answer of a coding agent in a hull of its own, whose folders are gone once it is there.
fn foreign(
    (agent, program, access): (Agent, PathBuf, Access),
    told: &Told,
    (hides, works): (Vec<PathBuf>, Works),
    cancel: &Cancel,
    hears: &mut dyn Hears,
) -> Result<(), Halt> {
    let empty = leftovers::folder().map_err(|error| Halt::Failed(error.to_string()))?;
    // What was read may hold anything, and no agent takes a zero byte.
    let prompt = format!("{}\n\n{}", told.system, told.talk).replace('\0', " ");
    let task = agents::Task {
        agent,
        program,
        project: empty.path().to_owned(),
        prompt: &prompt,
        sign_in: SignIn::Model(access),
        allowance: ALLOWANCE,
        time: LONGEST,
        hides,
        works: Some(works),
    };
    let ended = agents::run(task, cancel);
    if let Ok(words) = &ended.words {
        hears.more(words);
    }
    hears.ended(Spent {
        requests: ended.spent.requests.into(),
        input: ended.spent.input,
        output: ended.spent.output,
    })?;
    match ended.words {
        Ok(_) => Ok(()),
        Err(NotDone::Cancelled) => Err(Halt::Stopped),
        Err(why) => Err(Halt::Failed(tf(
            "{} hat nicht geantwortet: {}",
            &[agent.name(), &why.to_string()],
        ))),
    }
}
