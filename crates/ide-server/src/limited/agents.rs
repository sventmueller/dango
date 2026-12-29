//! One run of a foreign agent in a limited session (docs/phase-42.md, E647, E651, E652): Claude, Codex or OpenCode in
//! a hull with a fresh home, its model behind the session's exit and no window, hook, extension or tool server.

mod launch;
mod session;
#[cfg(test)]
mod tests;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ide_agent::Wire;
use ide_core::Cancel;
use splat_i18n::{t, tf};

use super::exit::{Allowance, Dialect, Fault, Spent};
use super::toolbox::Toolbox;
use crate::models::Access;
pub(crate) use crate::programs::Agent;

/// How the agent gets at its model.
pub(crate) enum SignIn {
    /// Over a model of the server, with an API key or none.
    Model(Access),
    /// With the user's own subscription, which the agent itself would have to hold.
    #[cfg_attr(not(test), expect(dead_code, reason = "no role takes a subscription yet (E651)"))]
    Subscription,
}

pub(crate) struct Task<'a> {
    pub(crate) agent: Agent,
    /// The agent's program, or the script npm installs for it.
    pub(crate) program: PathBuf,
    /// The folder it reads and works in.
    pub(crate) project: PathBuf,
    pub(crate) prompt: &'a str,
    pub(crate) sign_in: SignIn,
    pub(crate) allowance: Allowance,
    /// The longest the whole run takes, the checks before it included.
    pub(crate) time: Duration,
    /// What stays out of its reach wherever it lies.
    pub(crate) hides: Vec<PathBuf>,
    /// What it has beyond reading its project; nothing for one that only reads.
    pub(crate) works: Option<Works>,
}

/// What an agent that works on its project has beyond reading it.
pub(crate) struct Works {
    /// Folders it may write besides the project, all but their git folders.
    pub(crate) writes: Vec<PathBuf>,
    /// Folders and files it may read and start programs of.
    pub(crate) reads: Vec<PathBuf>,
    /// The variables its commands get.
    pub(crate) env: Vec<(String, String)>,
    /// The only tools besides the agent's own.
    pub(crate) tools: Arc<dyn Toolbox>,
    /// It has none of its own then, no file and no shell, and writes nothing. Its prompt is told to no other program,
    /// where one given with the start stands in the list of processes.
    pub(crate) bare: bool,
    /// Hears what the session has asked of its model so far.
    pub(crate) spent: Box<dyn Fn(Spent) + Send + Sync>,
}

/// How a run ended. The words are those of a program that may have read what strangers wrote.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Ended {
    pub(crate) words: Result<String, NotDone>,
    pub(crate) spent: Spent,
}

/// Why an agent gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotDone {
    Subscription,
    /// The agent does not speak the protocol of the model's service.
    Service {
        agent: Agent,
        service: String,
    },
    /// Not one of the versions that were measured in the hull; `found` is empty where the program told none.
    Version {
        agent: Agent,
        found: String,
    },
    PromptTooLong,
    /// The session could not be set up.
    Setup(String),
    /// The hull does not hold, so nothing was started in it.
    Hull(Leak),
    TimeOver,
    Cancelled,
    Model(Fault),
    /// The agent ended without an answer, with the end of what it said about it.
    Agent(String),
}

/// What was wrong with a hull.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leak {
    ProjectUnreadable,
    FilesOpen,
    NetworkOpen,
    ExitSilent,
    /// It did not start, or its check did not end in time.
    NotStarted,
}

impl Agent {
    /// Whether the version it names in `said` is one that ran in the hull.
    pub(crate) fn measured(self, said: &str) -> Result<(), NotDone> {
        let found = session::version(said).unwrap_or_default();
        if self.versions().contains(&found.as_str()) {
            return Ok(());
        }
        Err(NotDone::Version { agent: self, found })
    }

    /// Whether it can work with `sign_in`, for the choice of agents as well: the protocol it speaks to that model.
    pub(crate) fn dialect(self, sign_in: &SignIn) -> Result<Dialect, NotDone> {
        let SignIn::Model(access) = sign_in else {
            return Err(NotDone::Subscription);
        };
        // Tokens of a subscription also fit where an API key is typed.
        let key = access.key.as_ref().map(ide_agent::ApiKey::expose);
        if key.is_some_and(|key| key.starts_with("sk-ant-oat") || key.starts_with("eyJ")) {
            return Err(NotDone::Subscription);
        }
        match (self, access.endpoint.kind.wire()) {
            (Agent::Claude, Wire::Anthropic) => Ok(Dialect::Messages),
            (Agent::Codex, Wire::OpenAiChat) => Ok(Dialect::Responses),
            (Agent::OpenCode, Wire::OpenAiChat) => Ok(Dialect::Chat),
            _ => Err(NotDone::Service {
                agent: self,
                service: access.endpoint.name.clone(),
            }),
        }
    }
}

/// Runs `task` to its end, which takes as long as the agent does, or until `cancel`.
pub(crate) fn run(task: Task<'_>, cancel: &Cancel) -> Ended {
    match session::Session::open(task, cancel) {
        Ok(session) => session.run(),
        Err(why) => Ended {
            words: Err(why),
            spent: Spent::default(),
        },
    }
}

impl fmt::Display for NotDone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotDone::Subscription => f.write_str(t(
                "In begrenzten Sitzungen arbeiten Agenten nur mit API-Schlüssel oder lokalem Modell, nicht mit einem Abo.",
            )),
            NotDone::Service { agent, service } => {
                f.write_str(&tf("{} kann mit Modellen von {} nicht arbeiten.", &[agent.name(), service]))
            }
            NotDone::Version { agent, found } => {
                let accepted = agent.versions().join(", ");
                let found = if found.is_empty() { "?" } else { found };
                f.write_str(&tf(
                    "{} {} ist für begrenzte Sitzungen nicht geprüft. Geprüft ist {}.",
                    &[agent.name(), found, &accepted],
                ))
            }
            NotDone::PromptTooLong => f.write_str(t("Der Auftrag ist zu lang.")),
            NotDone::Setup(why) => f.write_str(&tf("Die begrenzte Sitzung ließ sich nicht einrichten: {}", &[why])),
            NotDone::Hull(leak) => f.write_str(leak.text()),
            NotDone::TimeOver => f.write_str(t("Der Agent wurde nicht rechtzeitig fertig und wurde beendet.")),
            NotDone::Cancelled => f.write_str(t("Der Agent wurde abgebrochen.")),
            NotDone::Model(fault) => f.write_str(&fault_text(*fault)),
            NotDone::Agent(said) if said.is_empty() => f.write_str(t("Der Agent endete ohne Antwort.")),
            NotDone::Agent(said) => f.write_str(&tf("Der Agent endete ohne Antwort: {}", &[said])),
        }
    }
}

impl Leak {
    fn text(self) -> &'static str {
        match self {
            Leak::ProjectUnreadable => {
                t("Der Agent wurde nicht gestartet: Der Projektordner ist in der Sitzung nicht lesbar.")
            }
            Leak::FilesOpen => t("Der Agent wurde nicht gestartet: Die Sitzung schottet fremde Dateien nicht ab."),
            Leak::NetworkOpen => t("Der Agent wurde nicht gestartet: Die Sitzung schottet das Netz nicht ab."),
            Leak::ExitSilent => t("Der Agent wurde nicht gestartet: Die Sitzung erreicht ihr Modell nicht."),
            Leak::NotStarted => {
                t("Der Agent wurde nicht gestartet: Die Abschottung lässt sich auf diesem Gerät nicht herstellen.")
            }
        }
    }
}

fn fault_text(fault: Fault) -> String {
    match fault {
        Fault::Allowance => t("Der Agent hat das Limit für Anfragen an das Modell erreicht.").to_owned(),
        Fault::Provider(status) => tf(
            "Der Anbieter des Modells hat die Anfrage abgelehnt ({}).",
            &[&status.to_string()],
        ),
        Fault::Redirect => t("Die Adresse des Modells leitet woandershin weiter.").to_owned(),
        Fault::Unreachable => t("Das Modell ist nicht erreichbar.").to_owned(),
        Fault::Refused(_) => {
            t("Der Agent wollte vom Modell etwas, das in begrenzten Sitzungen gesperrt ist.").to_owned()
        }
    }
}
