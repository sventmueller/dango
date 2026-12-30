//! The calls of the wire by their subject: [`Subject::of`] places every one, so a new call does not compile until it has
//! a handler, which matches its subject's calls without a default.

use ide_session::{Command, HandleCall};
use ide_wire::capability::{
    ACCOUNTS, AUTOMATIONS, CENTRAL, CI, CONNECTORS, MAC_CONTROL, MAC_SOURCES, ORDERS, PHONE, SERVERS, TOOLS, WINDOW,
};
use ide_wire::session::Verb;
use ide_wire::{Call, Content, Earlier, Hello, KnownTab, NewTab, NewWorkspace, Refusal, TerminalSpec, refusal};

use crate::net::NetworkCall;
use ide_server_agents::run_once;

/// The longest command or handle call looked into for whether it only reads; those that do carry no payload.
const SHORT: usize = 16 * 1024;

/// A call by what it is about.
#[derive(Debug)]
pub(crate) enum Subject {
    Hello(Hello),
    Server(ServerCall),
    /// With the method on a session it is or asks after, if it is one, which says how its answer reads.
    Session(SessionCall, Option<&'static Verb>),
    Terminal(TerminalCall),
    Workspace(WorkspaceCall),
    Tab(TabCall),
    Network(NetworkCall),
    Addon(AddonCall),
    /// One this build does not know, by its name.
    Unknown(String),
}

#[derive(Debug)]
pub(crate) enum ServerCall {
    Ping,
    Status,
    Shutdown,
    Restart { if_idle: bool },
}

#[derive(Debug)]
pub(crate) enum SessionCall {
    List,
    Start {
        launch: Content,
        once: String,
    },
    Command {
        id: u64,
        command: Content,
        once: Option<String>,
    },
    Handle {
        id: u64,
        call: Content,
        once: Option<String>,
    },
    End {
        id: u64,
    },
    /// What became of an earlier call, which may be one about another subject.
    After(Earlier),
}

#[derive(Debug)]
pub(crate) enum TerminalCall {
    List,
    Open {
        spec: TerminalSpec,
        once: String,
    },
    /// Which takes a connection of its own, before the framed conversation.
    Attach,
    Resize {
        id: u64,
        columns: u16,
        rows: u16,
    },
    Close {
        id: u64,
    },
}

#[derive(Debug)]
pub(crate) enum WorkspaceCall {
    List,
    Create(NewWorkspace),
    Remove { id: String, stop: bool },
    Rename { id: String, name: String, revision: u64 },
    Move { id: String, to: usize, revision: u64 },
    Trust { id: String, trusted: bool },
    Browse { folder: Option<std::path::PathBuf> },
}

#[derive(Debug)]
pub(crate) enum TabCall {
    List {
        workspace: Option<String>,
    },
    Open(NewTab),
    Start {
        once: String,
        tab: String,
        launch: Option<Content>,
    },
    Close {
        tab: String,
    },
    Rename {
        tab: String,
        title: String,
        revision: u64,
    },
    Move {
        tab: String,
        to: usize,
        revision: u64,
    },
    Register(KnownTab),
}

/// A call to an add-on, which alone knows what it says.
#[derive(Debug)]
pub(crate) enum AddonCall {
    Phone(Content),
    Window(Content),
    Ci(Content),
    Orders(Content),
    Accounts(Content),
    Automations(Content),
    Connectors(Content),
    Central(Content),
    Servers(Content),
    MacSources(Content),
    MacControl(Content),
    Tools(Content),
    /// To one the server does not have, by its name.
    Unknown(String),
}

impl Subject {
    pub(crate) fn of(call: Call) -> Subject {
        let verb = match &call {
            Call::After(earlier) => Verb::named(&earlier.method),
            call => call.verb(),
        };
        let session = |call| Subject::Session(call, verb);
        match call {
            Call::Hello(hello) => Subject::Hello(hello),
            Call::Ping => Subject::Server(ServerCall::Ping),
            Call::Status => Subject::Server(ServerCall::Status),
            Call::Shutdown => Subject::Server(ServerCall::Shutdown),
            Call::Restart { if_idle } => Subject::Server(ServerCall::Restart { if_idle }),
            Call::After(earlier) => session(SessionCall::After(earlier)),
            Call::SessionList => session(SessionCall::List),
            Call::StartSession { launch, once } => session(SessionCall::Start { launch, once }),
            Call::Session { id, command, once } => session(SessionCall::Command { id, command, once }),
            Call::SessionHandle { id, call, once } => session(SessionCall::Handle { id, call, once }),
            Call::EndSession { id } => session(SessionCall::End { id }),
            Call::Terminals => Subject::Terminal(TerminalCall::List),
            Call::OpenTerminal { spec, once } => Subject::Terminal(TerminalCall::Open { spec, once }),
            Call::Attach { .. } => Subject::Terminal(TerminalCall::Attach),
            Call::Resize { id, columns, rows } => Subject::Terminal(TerminalCall::Resize { id, columns, rows }),
            Call::CloseTerminal { id } => Subject::Terminal(TerminalCall::Close { id }),
            Call::Tabs { workspace } => Subject::Tab(TabCall::List { workspace }),
            Call::OpenTab(new) => Subject::Tab(TabCall::Open(new)),
            Call::StartTab { once, tab, launch } => Subject::Tab(TabCall::Start { once, tab, launch }),
            Call::CloseTab { tab } => Subject::Tab(TabCall::Close { tab }),
            Call::RenameTab { tab, title, revision } => Subject::Tab(TabCall::Rename { tab, title, revision }),
            Call::MoveTab { tab, to, revision } => Subject::Tab(TabCall::Move { tab, to, revision }),
            Call::RegisterTab(known) => Subject::Tab(TabCall::Register(known)),
            Call::Workspaces => Subject::Workspace(WorkspaceCall::List),
            Call::CreateWorkspace(new) => Subject::Workspace(WorkspaceCall::Create(new)),
            Call::RemoveWorkspace { id, stop } => Subject::Workspace(WorkspaceCall::Remove { id, stop }),
            Call::RenameWorkspace { id, name, revision } => {
                Subject::Workspace(WorkspaceCall::Rename { id, name, revision })
            }
            Call::MoveWorkspace { id, to, revision } => Subject::Workspace(WorkspaceCall::Move { id, to, revision }),
            Call::TrustWorkspace { id, trusted } => Subject::Workspace(WorkspaceCall::Trust { id, trusted }),
            Call::BrowseFolders { folder } => Subject::Workspace(WorkspaceCall::Browse { folder }),
            Call::Devices => Subject::Network(NetworkCall::Devices),
            Call::PairingCode => Subject::Network(NetworkCall::PairingCode),
            Call::EnrollDevice {
                name,
                public,
                kind,
                replaces,
                allowed,
            } => Subject::Network(NetworkCall::Enroll {
                name,
                public,
                kind,
                replaces,
                allowed,
            }),
            Call::RevokeDevice { id } => Subject::Network(NetworkCall::Revoke { id }),
            Call::Network => Subject::Network(NetworkCall::Status),
            Call::SetNetwork(settings) => Subject::Network(NetworkCall::Set(settings)),
            Call::Addon { addon, call } => Subject::Addon(AddonCall::of(addon, call)),
            Call::Unknown(name) => Subject::Unknown(name),
        }
    }

    /// Whether the call may begin work, or change a session so that its order among such calls matters.
    pub(crate) fn begins_work(&self) -> bool {
        match self {
            Subject::Hello(_) | Subject::Server(_) | Subject::Network(_) | Subject::Unknown(_) => false,
            Subject::Session(call, _) => match call {
                SessionCall::Start { .. } => true,
                SessionCall::Command { command, .. } => command.read::<Command>().is_ok_and(|command| !command.reads()),
                SessionCall::Handle { call, .. } => call.read::<HandleCall>().is_ok_and(|call| !call.reads()),
                SessionCall::List | SessionCall::End { .. } | SessionCall::After(_) => false,
            },
            Subject::Terminal(call) => match call {
                TerminalCall::Open { .. } => true,
                TerminalCall::List
                | TerminalCall::Attach
                | TerminalCall::Resize { .. }
                | TerminalCall::Close { .. } => false,
            },
            Subject::Workspace(call) => match call {
                WorkspaceCall::Create(_) | WorkspaceCall::Trust { .. } => true,
                WorkspaceCall::List
                | WorkspaceCall::Remove { .. }
                | WorkspaceCall::Rename { .. }
                | WorkspaceCall::Move { .. }
                | WorkspaceCall::Browse { .. } => false,
            },
            Subject::Tab(call) => match call {
                TabCall::Open(_) | TabCall::Start { .. } => true,
                TabCall::List { .. }
                | TabCall::Close { .. }
                | TabCall::Rename { .. }
                | TabCall::Move { .. }
                | TabCall::Register(_) => false,
            },
            Subject::Addon(call) => match call {
                AddonCall::Orders(_) => true,
                AddonCall::Phone(call) => call.method().is_some_and(|name| name == "command"),
                AddonCall::Automations(call) => call.method().is_some_and(|name| name == "run"),
                AddonCall::Window(_)
                | AddonCall::Ci(_)
                | AddonCall::Accounts(_)
                | AddonCall::Connectors(_)
                | AddonCall::Central(_)
                | AddonCall::Servers(_)
                | AddonCall::MacSources(_)
                | AddonCall::MacControl(_)
                | AddonCall::Tools(_)
                | AddonCall::Unknown(_) => false,
            },
        }
    }
}

impl SessionCall {
    /// Whether the call only reads, so that an answer the connection has no room for now becomes a refusal the client
    /// asks again after; one of a call that changed something ends the connection, as a refusal would say it did not
    /// run.
    pub(crate) fn may_come_again(&self) -> bool {
        match self {
            SessionCall::List => true,
            SessionCall::Command { command, .. } => {
                command.text().len() <= SHORT && command.read::<Command>().is_ok_and(|command| command.reads())
            }
            SessionCall::Handle { call, .. } => {
                call.text().len() <= SHORT && call.read::<HandleCall>().is_ok_and(|call| call.reads())
            }
            SessionCall::Start { .. } | SessionCall::End { .. } | SessionCall::After(_) => false,
        }
    }
}

impl WorkspaceCall {
    /// Whether the call waits for agents, terminals or the factory, so it runs off the connection's reader.
    pub(crate) fn is_slow(&self) -> bool {
        match self {
            WorkspaceCall::Create(_) | WorkspaceCall::Remove { .. } | WorkspaceCall::Trust { .. } => true,
            WorkspaceCall::List
            | WorkspaceCall::Rename { .. }
            | WorkspaceCall::Move { .. }
            | WorkspaceCall::Browse { .. } => false,
        }
    }
}

impl TabCall {
    /// Whether the call starts or ends what a tab runs, so it runs off the connection's reader.
    pub(crate) fn is_slow(&self) -> bool {
        match self {
            TabCall::Open(_) | TabCall::Start { .. } | TabCall::Close { .. } => true,
            TabCall::List { .. } | TabCall::Rename { .. } | TabCall::Move { .. } | TabCall::Register(_) => false,
        }
    }

    /// The sort of call it is remembered as and the client's id of it, for one that runs once.
    pub(crate) fn once(&self) -> Option<(&'static str, String)> {
        match self {
            TabCall::Open(new) => Some((run_once::TAB_OPENED, new.once.clone())),
            TabCall::Start { once, .. } => Some((run_once::TAB_STARTED, once.clone())),
            TabCall::List { .. }
            | TabCall::Close { .. }
            | TabCall::Rename { .. }
            | TabCall::Move { .. }
            | TabCall::Register(_) => None,
        }
    }
}

impl AddonCall {
    fn of(addon: String, call: Content) -> AddonCall {
        match addon.as_str() {
            PHONE => AddonCall::Phone(call),
            WINDOW => AddonCall::Window(call),
            CI => AddonCall::Ci(call),
            ORDERS => AddonCall::Orders(call),
            ACCOUNTS => AddonCall::Accounts(call),
            AUTOMATIONS => AddonCall::Automations(call),
            CONNECTORS => AddonCall::Connectors(call),
            CENTRAL => AddonCall::Central(call),
            SERVERS => AddonCall::Servers(call),
            MAC_SOURCES => AddonCall::MacSources(call),
            MAC_CONTROL => AddonCall::MacControl(call),
            TOOLS => AddonCall::Tools(call),
            _ => AddonCall::Unknown(addon),
        }
    }
}

pub(crate) fn unknown(name: &str) -> Refusal {
    Refusal::coded(refusal::UNKNOWN, format!("the server does not know the call `{name}`"))
}

pub(crate) fn no_addon(addon: &str) -> Refusal {
    Refusal::coded(refusal::UNKNOWN, format!("the server has no `{addon}`"))
}

pub(crate) fn read_addon<T: serde::de::DeserializeOwned>(addon: &str, call: &Content) -> Result<T, Refusal> {
    call.read_method().map_err(|why| match call.method() {
        Some(name) if why.is(refusal::UNKNOWN) => unknown(&format!("{addon}/{name}")),
        _ => why,
    })
}

#[cfg(test)]
mod tests;
