//! The enums of the messages and what they carry, whose variants serde tells only by their type.

use std::any::type_name;
use std::collections::BTreeSet;

use ide_core::unknown::Tagged;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Enums serialised as a struct with the variant as a field, by the names of both.
pub(crate) const INSIDE: [(&str, &str); 7] = [
    ("AutomationWork", "work"),
    ("Block", "type"),
    ("DraftFile", "kind"),
    ("Loosening", "loosening"),
    ("Rule", "type"),
    ("SplitEdit", "edit"),
    ("WorkflowErrorKind", "kind"),
];

/// No variant of any of them.
const NONE: &str = "none of them";

struct Listed {
    name: &'static str,
    variants: BTreeSet<String>,
    /// Whether it reads a variant it does not know.
    is_open: bool,
}

type Enums = Vec<Listed>;

/// Each enum's name and variants; two enums may have one name.
pub(crate) fn all() -> Vec<(&'static str, BTreeSet<String>)> {
    let mut all = Vec::new();
    for of in [
        wire, session, thread, companion, agent_core, git, acp, agent, leitstand, factory, kept,
    ] {
        all.extend(of().into_iter().map(|listed| (listed.name, listed.variants)));
    }
    all
}

/// The enums of a thread that read a variant they do not know.
pub(crate) fn open_in_a_thread() -> BTreeSet<&'static str> {
    let (open, closed): (Enums, Enums) = thread().into_iter().partition(|listed| listed.is_open);
    let closed: BTreeSet<_> = closed.iter().map(|listed| listed.name).collect();
    (open.iter().map(|listed| listed.name))
        .filter(|name| !closed.contains(name))
        .collect()
}

/// The variants of `T`, whose name stands under `tag`, or outside its content where that is empty.
fn of<T: DeserializeOwned>(tag: &str) -> Listed {
    let probe = match tag {
        "" => json!(NONE),
        tag => json!({ tag: NONE }),
    };
    told::<T>(serde_json::from_value::<T>(probe).err(), false)
}

/// The variants of `T`, which keeps what it does not know.
fn open<T: Tagged>() -> Listed {
    told::<T>(T::known(Value::from(NONE)).err(), true)
}

/// The variants serde names as it refuses another, without the names an older version wrote beside those of today.
fn told<T>(error: Option<serde_json::Error>, is_open: bool) -> Listed {
    let error = error.map(|error| error.to_string()).unwrap_or_default();
    let mut names: BTreeSet<_> = (error.split('`').skip(3).step_by(2)).map(str::to_owned).collect();
    let is_old = |name: &str| name.starts_with(char::is_uppercase);
    if names.iter().any(|name| !is_old(name)) {
        names.retain(|name| !is_old(name));
    }
    assert!(!names.is_empty(), "{}: {error}", type_name::<T>());
    Listed {
        name: type_name::<T>().rsplit("::").next().unwrap_or_default(),
        variants: names,
        is_open,
    }
}

fn wire() -> Enums {
    vec![
        open::<ide_wire::ClientKind>(),
        open::<ide_wire::Listen>(),
        open::<ide_wire::DeviceKind>(),
        of::<ide_wire::Opening>(""),
        open::<ide_wire::TabKind>(),
        open::<ide_wire::TerminalFront>(),
        of::<ide_wire::TerminalProgram>(""),
        of::<ide_wire::Call>("method"),
        of::<ide_wire::Reply>("kept"),
        of::<ide_wire::Event>("method"),
    ]
}

fn session() -> Enums {
    vec![
        open::<ide_session::AnswerError>(),
        of::<ide_session::Command>(""),
        open::<ide_session::Delivery>(),
        of::<ide_session::HandleCall>(""),
        of::<ide_session::HandleReply>(""),
        open::<ide_session::Outcome>(),
        of::<ide_session::OwnCommand>(""),
        of::<ide_session::LaunchError>(""),
        of::<ide_session::Freedom>(""),
        open::<ide_session::PathKind>(),
        of::<ide_session::PermissionReply>(""),
        of::<ide_session::PlanAnswer>(""),
        of::<ide_session::PortablePath>(""),
        open::<ide_session::RemoteControl>(),
        of::<ide_session::Reply>(""),
        of::<ide_session::RequestKind>(""),
        open::<ide_session::SendError>(),
        of::<ide_session::Signal>(""),
        of::<ide_session::Verdict>(""),
        open::<ide_session::FailureKind>(),
        of::<ide_session::manage::ActCall>(""),
        of::<ide_session::manage::ManageCall>(""),
        of::<ide_session::manage::ManageReply>(""),
        of::<ide_session::manage::model::Behavior>(""),
        of::<ide_session::manage::model::FeedbackKind>(""),
        of::<ide_session::manage::model::GoalStatus>(""),
        open::<ide_session::manage::model::McpState>(),
        open::<ide_session::manage::model::PluginStep>(),
        of::<ide_session::manage::model::ReviewTarget>(""),
        of::<ide_session::manage::model::Scope>(""),
        of::<ide_session::manage::model::Transport>(""),
    ]
}

fn thread() -> Enums {
    vec![
        of::<ide_thread::Activity>(""),
        open::<ide_thread::Attachment>(),
        of::<ide_thread::BackgroundKind>(""),
        open::<ide_thread::Category>(),
        of::<ide_thread::Change>(""),
        of::<ide_thread::ContextGroup>(""),
        of::<ide_thread::ContextKind>(""),
        open::<ide_thread::Decision>(),
        open::<ide_thread::EntryKind>(),
        open::<ide_thread::ErrorKind>(),
        of::<ide_thread::Field>(""),
        open::<ide_thread::HookOutcome>(),
        open::<ide_thread::InfoLevel>(),
        of::<ide_thread::Lane>(""),
        open::<ide_thread::LimitStatus>(),
        open::<ide_thread::Notice>(),
        open::<ide_thread::OptionValue>(),
        open::<ide_thread::PermissionOption>(),
        open::<ide_thread::RequestState>(),
        open::<ide_thread::RuleScope>(),
        of::<ide_thread::Status>(""),
        of::<ide_thread::TaskStatus>(""),
        open::<ide_thread::TodoStatus>(),
        open::<ide_thread::ToolKind>(),
        open::<ide_thread::ToolOutput>(),
        open::<ide_thread::ToolStatus>(),
        open::<ide_thread::ToolView>(),
    ]
}

fn companion() -> Enums {
    vec![
        of::<ide_companion::Action>(""),
        of::<ide_companion::Backing>(""),
        of::<ide_companion::Change>(""),
        of::<ide_companion::CiEnd>(""),
        of::<ide_companion::Detail>(""),
        of::<ide_companion::Device>(""),
        of::<ide_companion::DiffKind>(""),
        of::<ide_companion::Kind>(""),
        of::<ide_companion::OrderAct>(""),
        of::<ide_companion::OrderAction>(""),
        of::<ide_companion::Outcome>(""),
        of::<ide_companion::RequestKind>(""),
        of::<ide_companion::Role>(""),
        of::<ide_companion::Status>(""),
        of::<ide_companion::Step>(""),
        of::<ide_companion::TaskKind>(""),
        of::<ide_companion::TaskState>(""),
        of::<ide_companion::TypedKey>(""),
        of::<ide_companion::Want>(""),
        of::<ide_companion::wire::PhoneCall>("method"),
        of::<ide_companion::wire::PhoneEvent>("method"),
        of::<ide_companion::wire::WindowCall>("method"),
        of::<ide_companion::wire::WindowEvent>("method"),
    ]
}

fn agent_core() -> Enums {
    vec![open::<ide_agent_core::ErrorKind>()]
}

fn git() -> Enums {
    vec![of::<ide_git::CheckpointKind>("")]
}

fn acp() -> Enums {
    vec![
        of::<ide_acp::mcp::McpOrigin>(""),
        of::<ide_acp::mcp::McpTransport>(""),
        of::<ide_acp::portable::PortableOrigin>(""),
    ]
}

fn agent() -> Enums {
    vec![
        of::<ide_agent::Approval>(""),
        of::<ide_agent::Profile>(""),
        of::<ide_agent::ProviderKind>(""),
        of::<ide_agent::Role>(""),
        of::<ide_agent::Wire>(""),
        of::<ide_agent::Block>("type"),
        of::<ide_agent::Rule>("type"),
    ]
}

fn leitstand() -> Enums {
    vec![
        of::<ide_leitstand::Command>(""),
        of::<ide_leitstand::wire::TabEvent>(""),
        of::<ide_leitstand::model::draft::KeptFile>(""),
        of::<ide_leitstand::wire::Call>("method"),
        of::<ide_leitstand::wire::Event>("method"),
        of::<ide_leitstand::wire::Ask>("method"),
        of::<ide_leitstand::model::draft::DraftFile>("kind"),
        of::<ide_leitstand::model::automation::AutomationWork>("work"),
    ]
}

fn factory() -> Enums {
    vec![
        of::<ide_factory::Role>(""),
        of::<ide_factory::RiskClass>(""),
        of::<ide_factory::options::Flow>(""),
        of::<ide_factory::release::ReleaseHow>(""),
        of::<ide_factory::routing::ReviewerRule>(""),
        of::<ide_factory::workflow::Expected>(""),
        of::<ide_factory::workflow::GateSandbox>(""),
        of::<ide_factory::workflow::WorktreeLocation>(""),
        of::<ide_factory::options::RiskChoice>("risk"),
        of::<ide_factory::options::OptionChange>("option"),
        of::<ide_factory::workflow::recurring::Interval>("every"),
        of::<ide_factory::workflow::WorkflowErrorKind>("kind"),
        of::<ide_factory::workflow::rules::Loosening>("loosening"),
        of::<ide_factory::split::SplitEdit>("edit"),
    ]
}

fn kept() -> Enums {
    vec![
        of::<ide_accounts::wire::Call>("method"),
        of::<ide_automations::wire::Call>("method"),
        of::<ide_mcp::wire::Errand>("method"),
        of::<ide_mcp::wire::Verdict>(""),
        of::<ide_mcp::wire::Call>("method"),
        of::<ide_mcp::link::Part>(""),
        Listed {
            name: "Need",
            variants: needs(),
            is_open: true,
        },
    ]
}

/// The variants of the automations' `Need`, whose catch-all reads every name, so serde refuses none and names none.
fn needs() -> BTreeSet<String> {
    use ide_automations::Need::{self, Acceptance, Failure, Finding, Question};
    let name = |need: Need| serde_json::to_value(need).ok()?.as_str().map(str::to_owned);
    [Question, Acceptance, Finding, Failure]
        .into_iter()
        .filter_map(name)
        .collect()
}
