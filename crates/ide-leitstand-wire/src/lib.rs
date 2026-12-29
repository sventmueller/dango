//! The Leitstand over the server's socket (docs/phase-22.md, stage 4, E289): what a client asks of the factory that
//! runs in the server, what the server tells its clients after a change, and what it asks a Mac client back for what
//! only the client may read (R126). Each is an enum tagged by `method` with its `params`, as `ide_wire` takes the calls,
//! events and questions of an add-on, so `ide-server` carries them without knowing the Leitstand; `ide_leitstand::wire::Served` answers the calls next to the runtime.

#![forbid(unsafe_code)]

use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};

use ide_core::json::{As, Keep, Outcome, named_field};
use ide_factory::options::NewOrder;
use ide_factory::workflow::{GateSandbox, UserDefaults};
use ide_factory::{OrderId, Refusal, RequestId, SessionKey};
use serde::{Deserialize, Serialize};

use ide_leitstand_model::draft::{Draft, KeptFile};
use ide_session::SessionId;

mod answers;
mod cached;
mod command;

pub use answers::{Ordered, ReviewFiles, StartedSession, Working};
pub use cached::Kept;
pub use command::Command;
pub use ide_leitstand_model::automation::{
    AutomationWork, Made, MadeOrder, NoOrder, OrderStanding, OrderState, RecurringLine, ReleaseOutcome, ReleaseRefusal,
    WaitingIssue, WaitingIssues,
};

named_field!(of_folder, folder);
named_field!(of_model, model);
named_field!(of_request, request);
named_field!(of_agent, agent);

/// What a client asks of the factory in the server; the runtime gives the JSON value each call names. A call that
/// would do something more when it comes twice carries `once`, the client's id of it made before the first try, under
/// which the server runs it at most once.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// A window of the client shows the folder; its factory starts once the user trusts it, and keeps running when
    /// the window closes. Answers nothing.
    Attach(#[serde(with = "of_folder")] PathBuf),
    /// The user trusts the folder now. Answers nothing.
    TrustChanged(#[serde(with = "of_folder")] PathBuf),
    /// The user's defaults of orders at the client's revision; an older revision than the last is ignored. Answers the
    /// revision the server holds.
    Settings {
        /// Rises with every change the client sends.
        revision: u64,
        defaults: UserDefaults,
    },
    /// Answers `Option<Panel>`.
    Panel(#[serde(with = "of_folder")] PathBuf),
    /// Answers `Option<Board>`.
    Board(#[serde(with = "of_folder")] PathBuf),
    /// Answers `Option<Fleet>`.
    Fleet(#[serde(with = "of_folder")] PathBuf),
    /// Answers `Option<Metrics>`.
    Metrics(#[serde(with = "of_folder")] PathBuf),
    /// Answers `Option<Detail>`.
    Detail {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: OrderId,
    },
    /// Answers [`ReviewFiles`].
    ReviewFiles {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: OrderId,
    },
    /// Answers whether the folder's factory read its logs.
    Has(#[serde(with = "of_folder")] PathBuf),
    /// Answers [`Notices`].
    Notices(#[serde(with = "of_folder")] PathBuf),
    /// A new order from the sheet; answers [`Ordered`].
    New {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: Box<NewOrder>,
        once: String,
    },
    /// A user command; "Weiter" on an order that waits for changed gate commands confirms them. Answers the
    /// refusals of the step.
    Command {
        #[serde(rename = "folder")]
        root: PathBuf,
        command: Command,
        once: String,
    },
    /// Answers nothing.
    CheckIssue {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: OrderId,
    },
    /// Answers the specification while the order has one, `Option<String>`.
    Spec {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: OrderId,
    },
    /// Answers `Option<PathBuf>`.
    Worktree {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: OrderId,
    },
    /// Answers `Option<FoundSession>`.
    OrderSession {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: OrderId,
    },
    /// Answers `DraftContext`.
    DraftContext(#[serde(with = "of_folder")] PathBuf),
    /// Answers `Vec<Draft>`.
    Drafts(#[serde(with = "of_folder")] PathBuf),
    /// Answers a new draft id.
    DraftId(#[serde(with = "of_folder")] PathBuf),
    /// Answers nothing.
    SaveDraft {
        #[serde(rename = "folder")]
        root: PathBuf,
        draft: Draft,
    },
    /// Answers the copy's path, `Option<PathBuf>`.
    KeepFile {
        #[serde(rename = "folder")]
        root: PathBuf,
        draft: String,
        file: KeptFile,
    },
    /// Answers nothing.
    DiscardDraft {
        #[serde(rename = "folder")]
        root: PathBuf,
        draft: String,
    },
    /// Answers nothing; the outcome comes as [`Event::DraftStarted`].
    StartDraft {
        #[serde(rename = "folder")]
        root: PathBuf,
        draft: Draft,
        once: String,
    },
    /// Answers `Option<Setup>`.
    Setup(#[serde(with = "of_folder")] PathBuf),
    /// Answers nothing.
    ChooseSetup {
        #[serde(rename = "folder")]
        root: PathBuf,
        runs: Vec<String>,
        /// Which offered paths are copied.
        copied: Vec<bool>,
        sandbox: GateSandbox,
    },
    /// Answers nothing.
    TrySetup(#[serde(with = "of_folder")] PathBuf),
    /// Answers nothing.
    ConfirmSetup(#[serde(with = "of_folder")] PathBuf),
    /// Answers nothing.
    ReloadRules(#[serde(with = "of_folder")] PathBuf),
    /// Answers [`Working`], the sessions of the folder's orders that work now.
    Activity(#[serde(with = "of_folder")] PathBuf),
    /// Answers nothing.
    StopTurn { key: SessionKey, once: String },
    /// Answers whether a session of an order works in the folder or below it.
    WorkingIn(#[serde(with = "of_folder")] PathBuf),
    /// Answers the names of every running order.
    Running,
    /// Makes the orders an automation asks for, which remember it; none while one of its orders is not finished.
    /// Answers [`Made`]: the orders with their titles, or why there is none.
    AutomationWork {
        #[serde(rename = "folder")]
        root: PathBuf,
        automation: String,
        work: AutomationWork,
        once: String,
    },
    /// Makes the order another server asks for, which names that server and its id of the order; the one it made for the
    /// same id before where there is one. Only the server itself calls this. Answers [`Made`].
    OrderFrom {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: Box<ide_factory::options::NewOrder>,
        once: String,
    },
    /// Where the orders stand; answers `Option<Vec<OrderState>>`, `None` while the folder has no factory. An order
    /// that was deleted, or refused as it came in, is left out.
    OrderStates {
        #[serde(rename = "folder")]
        root: PathBuf,
        orders: Vec<OrderId>,
    },
    /// The open issues nobody released yet; answers [`WaitingIssues`]. Without a confirmed intake there are none
    /// unless `all` asks for every open issue.
    WaitingIssues {
        #[serde(rename = "folder")]
        root: PathBuf,
        all: bool,
    },
    /// The user releases the issue at `url` for work, as they read it in the state `hash` names; answers
    /// [`ReleaseOutcome`].
    ReleaseIssue {
        #[serde(rename = "folder")]
        root: PathBuf,
        url: String,
        /// [`WaitingIssue::hash`].
        hash: String,
        once: String,
    },
    /// The recurring orders of the workflow file; answers `Vec<RecurringLine>`.
    Recurring(#[serde(with = "of_folder")] PathBuf),
    /// What the user did in an AI tab on an order's session. Answers nothing.
    #[serde(rename = "session_tab")]
    Tab {
        #[serde(rename = "session")]
        id: SessionId,
        event: TabEvent,
    },
    /// Starts the user's session in the factory's registry from an `ide_session::PortableLaunch`; answers
    /// [`StartedSession`]. From then on it is a session as any other, whose calls go past this enum.
    #[serde(rename = "start_session")]
    StartUserSession {
        launch: Box<ide_session::PortableLaunch>,
        once: String,
    },
}

impl Call {
    /// The call's name, for a report of one that failed.
    pub fn name(&self) -> String {
        struct Word(String);
        impl fmt::Write for Word {
            fn write_str(&mut self, text: &str) -> fmt::Result {
                let end = text.find(|c: char| !c.is_alphanumeric());
                self.0
                    .push_str(text.get(..end.unwrap_or(text.len())).unwrap_or_default());
                end.map_or(Ok(()), |_| Err(fmt::Error))
            }
        }
        let mut name = Word(String::new());
        // The error ends the writing after the name, before a draft's pictures are written out.
        let _ = write!(name, "{self:?}");
        name.0
    }

    /// The folder the call is about; `None` for one about none.
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Call::Attach(root)
            | Call::TrustChanged(root)
            | Call::Panel(root)
            | Call::Board(root)
            | Call::Fleet(root)
            | Call::Metrics(root)
            | Call::Has(root)
            | Call::Notices(root)
            | Call::DraftContext(root)
            | Call::Drafts(root)
            | Call::DraftId(root)
            | Call::Setup(root)
            | Call::TrySetup(root)
            | Call::ConfirmSetup(root)
            | Call::ReloadRules(root)
            | Call::Activity(root)
            | Call::WorkingIn(root)
            | Call::Recurring(root)
            | Call::Detail { root, .. }
            | Call::ReviewFiles { root, .. }
            | Call::New { root, .. }
            | Call::Command { root, .. }
            | Call::CheckIssue { root, .. }
            | Call::Spec { root, .. }
            | Call::Worktree { root, .. }
            | Call::OrderSession { root, .. }
            | Call::SaveDraft { root, .. }
            | Call::KeepFile { root, .. }
            | Call::DiscardDraft { root, .. }
            | Call::StartDraft { root, .. }
            | Call::ChooseSetup { root, .. }
            | Call::AutomationWork { root, .. }
            | Call::OrderFrom { root, .. }
            | Call::OrderStates { root, .. }
            | Call::WaitingIssues { root, .. }
            | Call::ReleaseIssue { root, .. } => Some(root),
            Call::StartUserSession { launch, .. } => Some(&launch.folder),
            Call::Settings { .. } | Call::StopTurn { .. } | Call::Running | Call::Tab { .. } => None,
        }
    }

    /// The client's id of the call, under which the server runs it at most once; `None` for one that may come twice.
    pub fn once(&self) -> Option<&str> {
        match self {
            Call::New { once, .. }
            | Call::Command { once, .. }
            | Call::StartDraft { once, .. }
            | Call::StopTurn { once, .. }
            | Call::AutomationWork { once, .. }
            | Call::OrderFrom { once, .. }
            | Call::ReleaseIssue { once, .. }
            | Call::StartUserSession { once, .. } => Some(once),
            Call::Attach(_)
            | Call::TrustChanged(_)
            | Call::Settings { .. }
            | Call::Panel(_)
            | Call::Board(_)
            | Call::Fleet(_)
            | Call::Metrics(_)
            | Call::Detail { .. }
            | Call::ReviewFiles { .. }
            | Call::Has(_)
            | Call::Notices(_)
            | Call::CheckIssue { .. }
            | Call::Spec { .. }
            | Call::Worktree { .. }
            | Call::OrderSession { .. }
            | Call::DraftContext(_)
            | Call::Drafts(_)
            | Call::DraftId(_)
            | Call::SaveDraft { .. }
            | Call::KeepFile { .. }
            | Call::DiscardDraft { .. }
            | Call::Setup(_)
            | Call::ChooseSetup { .. }
            | Call::TrySetup(_)
            | Call::ConfirmSetup(_)
            | Call::ReloadRules(_)
            | Call::Activity(_)
            | Call::WorkingIn(_)
            | Call::Running
            | Call::OrderStates { .. }
            | Call::WaitingIssues { .. }
            | Call::Recurring(_)
            | Call::Tab { .. } => None,
        }
    }
}

/// What the user did in an AI tab on an order's session, which the order's factory hears of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabEvent {
    Intervened,
    ModelSwitched(#[serde(with = "of_model")] String),
    Answered(#[serde(with = "of_request")] RequestId),
}

/// What the server tells its clients of the factory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Event {
    /// The folder's orders changed; the views read them anew.
    Changed(#[serde(with = "of_folder")] PathBuf),
    /// The sessions of the folder's orders changed, for the activity view.
    Activity(#[serde(with = "of_folder")] PathBuf),
    /// A draft started as an order, or the words of what kept it back.
    DraftStarted {
        #[serde(rename = "folder")]
        root: PathBuf,
        draft: String,
        #[serde(with = "As::<Outcome<Keep<OrderId>, Keep<Vec<String>>>>")]
        outcome: Result<OrderId, Vec<String>>,
    },
    /// A notification about an order, which a Mac client posts unless the user looks at the order's tab.
    Notify {
        #[serde(rename = "folder")]
        root: PathBuf,
        order: OrderId,
        title: String,
        body: String,
    },
}

/// What the server asks a Mac client back: secrets it never reads itself and what needs them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Ask {
    /// The account an order's session of the harness (`ide_session::accounts::Harness::id`) runs with; answers
    /// `Option<Account>`.
    Account(#[serde(with = "of_agent")] String),
    /// The own agent's model for a new thread and its endpoint; answers `Option<(ModelChoice, Endpoint)>`.
    OwnChoice,
    /// The own agent's sandboxed configuration; answers `Option<ide_agent::portable::PortableConfig>`.
    OwnConfig {
        thread: ide_thread::ThreadId,
        /// The folder the session works in.
        #[serde(rename = "folder")]
        root: PathBuf,
        choice: ide_agent::ModelChoice,
    },
    /// The folder's remote with its service and the token of its host; answers `Option<Forge>`.
    Forge(#[serde(with = "of_folder")] PathBuf),
    /// Whether the folder can publish to its service; answers `ForgeAccess`.
    Access(#[serde(with = "of_folder")] PathBuf),
    /// An account reached a limit; answers the name of the one that takes over, `Option<String>`.
    Limit(AccountLimit),
}

/// How far an agent's account used up its plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountLimit {
    /// `ide_session::accounts::Harness::id`.
    pub agent: String,
    /// `ide_session::accounts::Account::id`.
    pub account: String,
    /// Only the share orders may use, so the user's sessions go on with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub orders_share: bool,
    /// When it starts over, in seconds since 1970, where the agent said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets: Option<u64>,
}

/// An order's session as its AI tab shows it, across the socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundSession {
    /// The session in the factory's registry.
    #[serde(rename = "session")]
    pub id: SessionId,
    pub badge: String,
    pub title: String,
}

/// What the Leitstand tab shows above the fleet line, across the socket.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Notices {
    /// What is wrong with the workflow file.
    pub errors: Vec<ide_factory::workflow::WorkflowError>,
    /// The loosenings this Mac has not confirmed.
    pub loosenings: Vec<ide_factory::workflow::rules::Loosening>,
    /// Logs that could not be read in full at the start.
    pub problems: Vec<ide_factory::RestoreProblem>,
}

/// An account of an agent with its key, as the client chose it for the server's sessions.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// `ide_session::accounts::Account::to_json`.
    pub account: serde_json::Value,
    /// Where login accounts keep their configuration folders.
    pub accounts: PathBuf,
    pub key: Option<String>,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("account", &self.account)
            .field("accounts", &self.accounts)
            .field("key", &self.key.as_ref().map(|_| "…"))
            .finish()
    }
}

impl Drop for Account {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.key);
    }
}

impl Account {
    /// `chosen` across the socket.
    pub fn of(chosen: &ide_session::accounts::Chosen) -> Account {
        Account {
            account: chosen.account.to_json(),
            accounts: chosen.accounts.clone(),
            key: chosen.key.clone(),
        }
    }

    /// The account again, for `harness`.
    pub fn chosen(&self, harness: ide_session::accounts::Harness) -> Option<ide_session::accounts::Chosen> {
        Some(ide_session::accounts::Chosen {
            account: ide_session::accounts::Account::from_json(&self.account, harness)?,
            accounts: self.accounts.clone(),
            key: self.key.clone(),
        })
    }
}

/// A folder's remote on its service with the token of its host, across the socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forge {
    pub remote: String,
    /// GitLab rather than GitHub, for a peer that does not know `kind`.
    pub gitlab: bool,
    /// `ide_ci::Kind::word`; `None` from a peer that knows only GitHub and GitLab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// `ide_ci::Forge::host`.
    pub host: String,
    /// `ide_ci::Forge::web`.
    pub web: String,
    /// `ide_ci::Forge::api`.
    pub api: String,
    /// `ide_ci::Forge::project`.
    pub project: String,
    pub token: Option<String>,
}

impl Forge {
    pub fn of(remote: String, forge: &ide_ci::Forge, token: Option<String>) -> Forge {
        Forge {
            remote,
            gitlab: forge.kind == ide_ci::Kind::GitLab,
            kind: Some(forge.kind.word().to_string()),
            host: forge.host.clone(),
            web: forge.web.clone(),
            api: forge.api.clone(),
            project: forge.project.clone(),
            token,
        }
    }

    pub fn forge(&self) -> ide_ci::Forge {
        ide_ci::Forge {
            kind: self
                .kind
                .as_deref()
                .and_then(ide_ci::Kind::from_word)
                .unwrap_or(if self.gitlab {
                    ide_ci::Kind::GitLab
                } else {
                    ide_ci::Kind::GitHub
                }),
            host: self.host.clone(),
            web: self.web.clone(),
            api: self.api.clone(),
            project: self.project.clone(),
        }
    }
}

/// What a command's step refused; a refusal without an order when the folder has no factory.
pub fn not_now() -> Vec<Refusal> {
    vec![Refusal {
        order: None,
        why: ide_factory::Refused::NotNow,
    }]
}

#[cfg(test)]
mod tests;
