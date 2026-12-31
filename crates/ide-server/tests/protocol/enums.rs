//! The enums of the messages and what they carry, whose variants serde tells only by their type.

use std::any::type_name;
use std::collections::BTreeSet;

use ide_core::unknown::Tagged;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Enums serialised as a struct with the variant as a field, by the names of both.
pub(crate) const INSIDE: [(&str, &str); 15] = [
    ("AutomationWork", "work"),
    ("Block", "type"),
    ("CardAsk", "ask"),
    ("CentralStep", "do"),
    ("DraftDeed", "do"),
    ("DraftFile", "kind"),
    ("Errand", "kind"),
    ("Loosening", "loosening"),
    ("MoveStep", "step"),
    ("Rule", "type"),
    ("Said", "kind"),
    ("SplitEdit", "edit"),
    ("VisibleConnections", "show"),
    ("VisibleProjects", "show"),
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
        wire,
        session,
        thread,
        companion,
        agent_core,
        git,
        acp,
        agent,
        leitstand,
        factory,
        kept,
        connectors,
        central,
        servers,
        mac_sources,
        mac_control,
    ] {
        all.extend(of().into_iter().map(|listed| (listed.name, listed.variants)));
    }
    all
}

/// The methods of the wire's own calls.
pub(crate) fn methods() -> BTreeSet<String> {
    let calls = of::<ide_wire::Call>("method").variants.into_iter();
    calls.filter(|method| method.contains('/')).collect()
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
    use ide_automations::Need::{Acceptance, Failure, Finding, Question, SignIn, Unclear};
    use ide_automations::Sent;
    vec![
        of::<ide_accounts::wire::Call>("method"),
        of::<ide_automations::wire::Call>("method"),
        of::<ide_mcp::wire::Errand>("method"),
        of::<ide_mcp::wire::Verdict>(""),
        of::<ide_mcp::wire::Call>("method"),
        of::<ide_mcp::link::Part>(""),
        tolerant(&[Question, Acceptance, Finding, Failure, SignIn, Unclear]),
        tolerant(&[Sent::Done, Sent::Shown, Sent::Failed, Sent::Unclear]),
    ]
}

/// An enum whose catch-all reads every name, so serde refuses none and names none, by all its variants.
fn tolerant<T: serde::Serialize>(variants: &[T]) -> Listed {
    let name = |variant: &T| match serde_json::to_value(variant).ok()? {
        Value::String(name) => Some(name),
        Value::Object(fields) => fields.keys().next().cloned(),
        _ => None,
    };
    Listed {
        name: type_name::<T>().rsplit("::").next().unwrap_or_default(),
        variants: variants.iter().filter_map(name).collect(),
        is_open: true,
    }
}

/// An enum with its tag among its fields that reads every name, by the names of its variants.
fn listed(name: &'static str, variants: &[&str]) -> Listed {
    Listed {
        name,
        variants: variants.iter().map(|name| (*name).to_owned()).collect(),
        is_open: true,
    }
}

fn connectors() -> Enums {
    use ide_connectors::recipe::{Class, Cost, SignIn, Topic, Wording};
    use ide_connectors::rights::{Role, Setting};
    use ide_connectors::wire::{Ability, Call, Ended, Engine, Held, Kind, Service, State, Step, Tls};
    vec![
        of::<Call>("method"),
        of::<Service>(""),
        of::<Engine>(""),
        of::<Step>(""),
        tolerant(&[Class::Read, Class::Write, Class::Delete]),
        tolerant(&[Wording::Content, Wording::Unjudged, Wording::Target]),
        tolerant(&[Cost::Free, Cost::Account, Cost::Paid, Cost::Call, Cost::Unknown]),
        tolerant(&[SignIn::None, SignIn::Oauth, SignIn::Key, SignIn::Unknown]),
        tolerant(&[
            Topic::Code,
            Topic::Tickets,
            Topic::Operations,
            Topic::Data,
            Topic::Mail,
            Topic::Research,
            Topic::Other,
        ]),
        tolerant(&[
            Role::Thread,
            Role::Outside,
            Role::Automation,
            Role::Reader,
            Role::Order,
            Role::Central,
            Role::Server,
            Role::Unknown,
        ]),
        tolerant(&[Setting::Usual, Setting::Reads, Setting::Asks, Setting::Off]),
        tolerant(&[
            Ended::Done,
            Ended::Failed,
            Ended::Unclear,
            Ended::Declined,
            Ended::Unknown,
        ]),
        tolerant(&[Held::Blocked, Held::Writing, Held::All, Held::Released, Held::Unknown]),
        tolerant(&[
            Kind::Mcp,
            Kind::Web,
            Kind::Program,
            Kind::Mail,
            Kind::Feed,
            Kind::Database,
            Kind::Unknown,
        ]),
        tolerant(&[Ability::CallsTools, Ability::AnswersOnly, Ability::Unknown]),
        tolerant(&[Tls::Usual, Tls::FromStart, Tls::Starttls, Tls::Unknown]),
        tolerant(&[
            State::Connected,
            State::SignIn,
            State::Trouble(String::new()),
            State::Unknown,
        ]),
    ]
}

fn central() -> Enums {
    use ide_central::wire::{
        Call, CardState, DraftKind, DraftState, Event, RunningKind, SettingsPage, TaskState, VisibleConnections,
        VisibleProjects, WaitsFor, Way,
    };
    vec![
        of::<Call>("method"),
        of::<Event>("method"),
        of::<VisibleProjects>("show"),
        tolerant(&[
            WaitsFor::Question,
            WaitsFor::Approval,
            WaitsFor::Acceptance,
            WaitsFor::Finding,
            WaitsFor::Failure,
            WaitsFor::SignIn,
            WaitsFor::Unclear,
            WaitsFor::Draft,
            WaitsFor::Unknown,
        ]),
        tolerant(&[
            RunningKind::Thread,
            RunningKind::Order,
            RunningKind::Automation,
            RunningKind::Unknown,
        ]),
        of::<VisibleConnections>("show"),
        tolerant(&[
            CardState::Open,
            CardState::Taken,
            CardState::Done,
            CardState::Failed,
            CardState::Discarded,
            CardState::Unclear,
            CardState::Unknown,
        ]),
        tolerant(&[
            TaskState::Running,
            TaskState::Waits,
            TaskState::Failed,
            TaskState::Done,
            TaskState::Closed,
            TaskState::Unknown,
        ]),
        tolerant(&[Way::Start, Way::Send, Way::Resume, Way::Unknown]),
        tolerant(&[
            DraftKind::Mail,
            DraftKind::Message,
            DraftKind::Ticket,
            DraftKind::Unknown,
        ]),
        tolerant(&[
            DraftState::Open,
            DraftState::Sending,
            DraftState::Sent,
            DraftState::Unclear,
        ]),
        tolerant(&[
            SettingsPage::MacSources,
            SettingsPage::Connectors,
            SettingsPage::Central,
            SettingsPage::Unknown,
        ]),
        listed(
            "DraftDeed",
            &["change", "attach", "detach", "send", "discard", "unknown"],
        ),
        // `card` and `task` are missing, as serde writes these two as the struct they hold.
        listed(
            "Said",
            &[
                "user", "agent", "step", "noted", "found", "anew", "notice", "drafted", "barred", "unknown",
            ],
        ),
        listed("CardAsk", &["work", "search", "calendar", "unknown"]),
    ]
}

fn servers() -> Enums {
    use ide_peering::wire::{
        ArrivalStage, Ask, Call, CentralStep, Condition, Contact, Errand, MoveStands, MoveStep, Part, Right, Stage,
    };
    vec![
        of::<Call>("method"),
        of::<Ask>("method"),
        of::<Errand>("kind"),
        of::<CentralStep>("do"),
        of::<MoveStep>("step"),
        tolerant(&[
            ArrivalStage::Awaited,
            ArrivalStage::Comes,
            ArrivalStage::Whole,
            ArrivalStage::Unknown,
        ]),
        tolerant(&[
            MoveStands::UnderWay,
            MoveStands::HandedOver,
            MoveStands::Over,
            MoveStands::Unknown,
        ]),
        of::<Part>(""),
        tolerant(&[
            Stage::Asked,
            Stage::Running,
            Stage::Waiting,
            Stage::Done,
            Stage::Failed,
            Stage::Refused,
            Stage::Lapsed,
            Stage::Stopped,
            Stage::Missing,
            Stage::Unknown,
        ]),
        open::<Right>(),
        tolerant(&[
            Contact::Connected,
            Contact::Away,
            Contact::Ended,
            Contact::Outdated,
            Contact::Lapsed,
            Contact::Unknown,
        ]),
        tolerant(&[
            Condition::Waiting,
            Condition::Running,
            Condition::Planned,
            Condition::Unknown,
        ]),
    ]
}

fn mac_control() -> Enums {
    use ide_mac_control::settings::{Call, Event, What};
    use ide_mac_control::wire::Right;
    vec![
        of::<Call>("method"),
        of::<Event>("method"),
        tolerant(&[Right::Accessibility, Right::Screen, Right::Unknown]),
        tolerant(&[
            What::Looked,
            What::Clicked,
            What::Typed,
            What::Pressed,
            What::Scrolled,
            What::Dragged,
            What::Stopped,
            What::Unknown,
        ]),
    ]
}

fn mac_sources() -> Enums {
    use ide_mac_sources::settings::{Call, Event};
    use ide_mac_sources::wire::{MessageApp, Source, Standing};
    vec![
        of::<Call>("method"),
        of::<Event>("method"),
        of::<MessageApp>(""),
        tolerant(&[
            Source::Calendar,
            Source::Reminders,
            Source::Contacts,
            Source::IMessage,
            Source::WhatsApp,
            Source::Unknown,
        ]),
        tolerant(&[
            Standing::Open,
            Standing::Unasked,
            Standing::Denied,
            Standing::Missing,
            Standing::Changed,
            Standing::Unknown,
        ]),
    ]
}
