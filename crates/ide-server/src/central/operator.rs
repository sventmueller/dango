//! Who answers as the central agent (docs/phase-43.md, E624, A5): the server's own agent, always, or a coding agent
//! whose version proved the hull, with a model of the server.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ide_agent::conversation::{bound_pictures, drop_pictures};
use ide_agent::{
    Block, Cancel, Delta, ErrorKind, Message, Provider, ProviderError, Reply, Request, Role, Stop, ToolSpec,
};
use ide_central::tools::{self as offered};
use ide_central::wire::{OfferedModel, Operator, OperatorChoice, Operators, Spent};
use ide_mcp::link::Part;
use ide_server_cloud::catalogue;
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use super::kept::{self, Halt};
use crate::hub::Hub;
use crate::limited::agents::{self, Agent, NotDone, SignIn, Works};
use crate::limited::exit::Allowance;
use crate::limited::leftovers;
use crate::limited::logins::{self, Login, Status};
use crate::limited::offers;
use crate::limited::reader::{self, Digest, NotRead};
use crate::limited::toolbox::Toolbox;
use crate::models::{Access, NoModel};
use crate::programs::{NotOffered, Programs};

/// The id of the server's own agent.
const OWN: &str = "own";
/// How often the own agent may use tools for one answer.
const ROUNDS: usize = 40;
/// The most the tools may bring for one answer, in bytes.
const BROUGHT: usize = 600_000;
/// How much of that a picture takes, roughly what a model counts for one in characters.
const PICTURE: usize = 6_400;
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
        from: From,
        /// What stays out of its reach.
        hides: Vec<PathBuf>,
    },
}

/// Where a coding agent has its model from.
pub(super) enum From {
    Model(Access),
    Login(Login),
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
    let mut models: Vec<OfferedModel> = (models.unwrap_or_default().into_iter())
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
        subscription: None,
        hint: None,
    };
    let mut agents = vec![own];
    let statuses = statuses(hub);
    for agent in offers::agents(hub) {
        let known = statuses.iter().find(|(known, _)| known.command() == agent.id);
        let plan = known.map(|(known, status)| login_models(hub, *known, status));
        let plan = plan.unwrap_or_default();
        agents.push(OperatorChoice {
            id: agent.id,
            name: agent.name,
            refused: agent.refused,
            models: plan.iter().map(|model| model.id.clone()).chain(agent.models).collect(),
            subscription: known.map(|(_, status)| matches!(status, Status::SignedIn { .. })),
            hint: known.and_then(|(known, status)| status.hint(*known)),
        });
        models.extend(plan);
    }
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

/// Whether each agent is signed in, asked at once as each takes a moment to say.
fn statuses(hub: &Hub) -> Vec<(Agent, Status)> {
    let agents = [Agent::Claude, Agent::Codex, Agent::OpenCode];
    std::thread::scope(|scope| {
        let asked = agents.map(|agent| scope.spawn(move || (agent, logins::status(hub, agent))));
        asked.into_iter().filter_map(|asked| asked.join().ok()).collect()
    })
}

/// What `agent` has with its sign-in, as models to choose from.
fn login_models(hub: &Hub, agent: Agent, status: &Status) -> Vec<OfferedModel> {
    let Status::SignedIn { plan } = status else {
        return Vec::new();
    };
    let name = match agent {
        _ if !plan => t("API-Schlüssel"),
        Agent::Claude => t("Claude-Abo"),
        Agent::Codex | Agent::OpenCode => t("ChatGPT-Abo"),
    };
    let models = logins::models(agent, &logins::environment(hub, agent)).into_iter();
    models
        .map(|(id, model)| OfferedModel {
            id,
            name: name.to_owned(),
            model,
        })
        .collect()
}

/// Refuses to sign the agent `id` in or out, which an earlier app still offers.
pub(super) fn signs_nobody(id: &str) -> Refusal {
    match Agent::of(id) {
        Some(agent) => refused(logins::moved(agent)),
        None => refused(t("Diesen Agenten kennt der Server nicht.")),
    }
}

/// The normal sign-in of the agent `operator` names; none where its model is one of the server.
fn login(hub: &Hub, operator: &Operator) -> Result<Option<Login>, Refusal> {
    if !crate::models::is_subscription(&operator.model) {
        return Ok(None);
    }
    let agent = Agent::of(&operator.agent);
    let agent = agent.ok_or_else(|| refused(t("Diesen Agenten kennt der Server nicht.")))?;
    let connectors = hub.connectors().folder.get().ok_or_else(|| refused(NoModel::Gone))?;
    let login = Login::of(agent, &operator.model, logins::environment(hub, agent), connectors);
    login.map(Some).ok_or_else(|| refused(NoModel::Gone))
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
    if let Some(agent) = Agent::of(&operator.agent).filter(|_| crate::models::is_subscription(&operator.model))
        && let Some(hint) = logins::status(hub, agent).hint(agent)
    {
        return Err(refused(hint));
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
    let hides = || -> Vec<PathBuf> {
        let folder = hub.connectors().folder.get().cloned().into_iter();
        folder.chain(hub.central().all_sealed()).collect()
    };
    if let (Some(login), Some(agent)) = (login(hub, operator)?, Agent::of(&operator.agent)) {
        return Ok(Engine::Foreign {
            agent,
            program: program(&hub.connectors().agents, agent).map_err(refused)?,
            from: From::Login(login),
            hides: hides(),
        });
    }
    let models = hub.connectors().models.get();
    let models = models.ok_or_else(|| refused(NoModel::Gone))?;
    let Some(agent) = Agent::of(&operator.agent) else {
        let (provider, model) = models.provider(&operator.model).map_err(refused)?;
        return Ok(Engine::Own(provider, model));
    };
    let access = models.access(&operator.model).map_err(refused)?;
    agent.dialect(&access).map_err(refused)?;
    Ok(Engine::Foreign {
        agent,
        program: program(&hub.connectors().agents, agent).map_err(refused)?,
        from: From::Model(access),
        hides: hides(),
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
                from,
                hides,
            } => {
                let works = Works {
                    writes: Vec::new(),
                    reads: Vec::new(),
                    env: Vec::new(),
                    tools,
                    bare: true,
                    spent: Box::new(|_| {}),
                };
                foreign((agent, program, from), told, (hides, works), cancel, hears)
            }
        }
    }
}

/// Hears an answer to its end.
#[derive(Default)]
pub(super) struct Words(pub(super) String);

impl Hears for Words {
    fn more(&mut self, text: &str) {
        self.0.push_str(text);
    }

    fn ended(&mut self, _: Spent) -> Result<(), Halt> {
        Ok(())
    }
}

/// What sums up the entries strangers may have written, one at a time and without a tool.
pub(super) enum Reads<'a> {
    Model(Provider, String),
    Subscription(&'a Hub, &'a Operator),
}

impl<'a> Reads<'a> {
    pub(super) fn of(hub: &'a Hub, operator: &'a Operator) -> Result<Reads<'a>, Refusal> {
        if crate::models::is_subscription(&operator.model) {
            return Ok(Reads::Subscription(hub, operator));
        }
        let models = hub.connectors().models.get();
        let models = models.ok_or_else(|| refused(t("Auf dem Server ist kein Modell eingerichtet.")))?;
        let (provider, model) = models.provider(&operator.model).map_err(refused)?;
        Ok(Reads::Model(provider, model))
    }

    pub(super) fn read(&self, entry: (&str, &str), cancel: &Cancel) -> Result<Digest, Unread> {
        match self {
            Reads::Model(provider, model) => reader::read(provider, model, entry, cancel).map_err(|why| match why {
                NotRead::Form => Unread::Form,
                NotRead::Cancelled => Unread::Halt(Halt::Stopped),
                NotRead::Model(error) => Unread::Halt(Halt::Failed(NoModel::Unasked(error).to_string())),
            }),
            Reads::Subscription(hub, operator) => {
                let engine = engine_waiting(hub, operator, cancel);
                let engine = engine.map_err(|why| Unread::Halt(Halt::Failed(why.reason)))?;
                let (system, talk) = reader::asked(entry);
                let mut words = Words::default();
                let told = Told { system, talk };
                engine.ask(&told, None, cancel, &mut words).map_err(Unread::Halt)?;
                reader::digest(&words.0).map_err(|_| Unread::Form)
            }
        }
    }
}

/// Why an entry was not summed up.
pub(super) enum Unread {
    /// The answer was no summary, as after the model followed the entry.
    Form,
    Halt(Halt),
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
        let offers: &[ToolSpec] = if ends { &[] } else { &specs };
        let mut ask = |messages: &[Message]| {
            let request = Request {
                model,
                system: &told.system,
                messages,
                tools: offers,
                max_tokens: None,
                effort: None,
            };
            provider.stream(&request, cancel, &mut |delta| {
                if let Delta::Text(more) = delta {
                    hears.more(&more);
                }
            })
        };
        let mut reply = ask(&messages);
        if without_pictures(&reply, &mut messages) {
            reply = ask(&messages);
        }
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
        bound_pictures(&mut messages);
    }
    Err(Halt::Failed(t("Das Modell kam zu keinem Ende.").to_owned()))
}

/// Takes the pictures out of `messages` where the model refused the request with them, telling it so; whether there were
/// any. No provider says beforehand whether a model takes pictures.
fn without_pictures(reply: &Result<Reply, ProviderError>, messages: &mut [Message]) -> bool {
    let Err(error) = reply else { return false };
    let refuses = matches!(
        error.kind,
        ErrorKind::BadRequest
            | ErrorKind::NotFound
            | ErrorKind::TooLarge
            | ErrorKind::ContextLength
            | ErrorKind::Server
    );
    refuses
        && drop_pictures(
            messages,
            0,
            "\n[Your model did not take the picture, so you cannot see it. Tell the user that, and that another model may.]",
        )
}

fn results(message: &Message, tools: &dyn Toolbox, cancel: &Cancel, left: &mut usize) -> Result<Vec<Block>, Halt> {
    let mut results = Vec::new();
    for (id, name, input) in message.tool_uses() {
        if cancel.is_cancelled() {
            return Err(Halt::Stopped);
        }
        let outcome = tools.call(name, input);
        let (mut texts, mut pictures) = (Vec::new(), Vec::new());
        for part in outcome.parts {
            match part {
                Part::Text(text) => texts.push(text),
                Part::Picture { media_type, base64 } => pictures.push(Block::Image {
                    media_type,
                    data: base64,
                }),
            }
        }
        let text = crate::limited::files::start(&texts.join("\n"), *left);
        *left = left.saturating_sub(text.len() + pictures.len() * PICTURE);
        results.push(Block::ToolResult {
            tool_use_id: id.to_owned(),
            name: name.to_owned(),
            content: text,
            is_error: outcome.failed,
            note: None,
        });
        results.append(&mut pictures);
    }
    Ok(results)
}

/// One answer of a coding agent in a hull of its own, whose folders are gone once it is there.
fn foreign(
    (agent, program, from): (Agent, PathBuf, From),
    told: &Told,
    (hides, works): (Vec<PathBuf>, Works),
    cancel: &Cancel,
    hears: &mut dyn Hears,
) -> Result<(), Halt> {
    let login = match &from {
        From::Login(login) => Some((login.clone(), program.clone())),
        From::Model(_) => None,
    };
    let sign_in = match from {
        From::Model(access) => SignIn::Model(access),
        From::Login(login) => SignIn::Subscription(login),
    };
    let empty = leftovers::folder().map_err(|error| Halt::Failed(error.to_string()))?;
    // What was read may hold anything, and no agent takes a zero byte.
    let prompt = format!("{}\n\n{}", told.system, told.talk).replace('\0', " ");
    let task = agents::Task {
        agent,
        program,
        project: empty.path().to_owned(),
        prompt: &prompt,
        sign_in,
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
        Err(NotDone::Agent(_)) if let Some(hint) = login.and_then(|(login, program)| login.missing(program)) => {
            Err(Halt::Failed(hint))
        }
        Err(why) => Err(Halt::Failed(tf(
            "{} hat nicht geantwortet: {}",
            &[agent.name(), &why.to_string()],
        ))),
    }
}
