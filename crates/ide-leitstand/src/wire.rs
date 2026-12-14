//! The Leitstand over the server's socket (docs/phase-22.md, stage 4, E289): what a client asks of the factory that
//! runs in the server, what the server tells its clients after a change, and what it asks a Mac client back for what
//! only the client may read (R126). Each crosses as JSON text inside `ide_wire`'s factory call, event and question,
//! so `ide-server` carries them without knowing the Leitstand; [`Served`] answers the calls next to the runtime.

use std::path::PathBuf;

use ide_factory::options::NewOrder;
use ide_factory::workflow::{GateSandbox, UserDefaults};
use ide_factory::{OrderId, Refusal, SessionKey};
use serde::{Deserialize, Serialize};

use crate::api::Command;
use crate::model::draft::{Draft, KeptFile};

mod served;

pub use served::Served;

/// What a client asks of the factory in the server; [`Served::answer`] gives the JSON value each call names.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "call", content = "with", rename_all = "snake_case")]
pub enum Call {
    /// A window of the client shows the folder; its factory starts once the user trusts it, and keeps running when
    /// the window closes. Answers nothing.
    Attach(PathBuf),
    /// The user trusts the folder now (E22). Answers nothing.
    TrustChanged(PathBuf),
    /// The user's defaults of orders at the client's revision; an older revision than the last is ignored (E294).
    /// Answers the revision the server holds.
    Settings {
        /// Rises with every change the client sends.
        revision: u64,
        /// The defaults.
        defaults: UserDefaults,
    },
    /// Answers `Option<Panel>`.
    Panel(PathBuf),
    /// Answers `Option<Board>`.
    Board(PathBuf),
    /// Answers `Option<Fleet>`.
    Fleet(PathBuf),
    /// Answers `Option<Metrics>`.
    Metrics(PathBuf),
    /// Answers `Option<Detail>`.
    Detail(PathBuf, OrderId),
    /// Answers `Vec<ReviewFile>`.
    ReviewFiles(PathBuf, OrderId),
    /// Answers whether the folder's factory read its logs.
    Has(PathBuf),
    /// Answers [`Notices`].
    Notices(PathBuf),
    /// A new order from the sheet; answers `Result<OrderId, Vec<Refusal>>`.
    New(PathBuf, Box<NewOrder>),
    /// A user command; "Weiter" on an order that waits for changed gate commands confirms them. Answers the
    /// refusals of the step.
    Command(PathBuf, Command),
    /// Answers nothing.
    CheckIssue(PathBuf, OrderId),
    /// Answers the specification while the order has one, `Option<String>`.
    Spec(PathBuf, OrderId),
    /// Answers `Option<PathBuf>`.
    Worktree(PathBuf, OrderId),
    /// Answers `Option<FoundSession>`.
    OrderSession(PathBuf, OrderId),
    /// Answers `DraftContext`.
    DraftContext(PathBuf),
    /// Answers `Vec<Draft>`.
    Drafts(PathBuf),
    /// Answers a new draft id.
    DraftId(PathBuf),
    /// Answers nothing.
    SaveDraft(PathBuf, Draft),
    /// Answers the copy's path, `Option<PathBuf>`.
    KeepFile(PathBuf, String, KeptFile),
    /// Answers nothing.
    DiscardDraft(PathBuf, String),
    /// Answers nothing; the outcome comes as [`Event::DraftStarted`].
    StartDraft(PathBuf, Draft),
    /// Answers `Option<Setup>`.
    Setup(PathBuf),
    /// Answers nothing.
    ChooseSetup {
        /// The folder.
        root: PathBuf,
        /// The command lines in order.
        runs: Vec<String>,
        /// Which offered paths are copied.
        copied: Vec<bool>,
        /// The sandbox level.
        sandbox: GateSandbox,
    },
    /// Answers nothing.
    TrySetup(PathBuf),
    /// Answers nothing.
    ConfirmSetup(PathBuf),
    /// Answers nothing.
    ReloadRules(PathBuf),
    /// Answers `Vec<(String, Role, SessionKey)>`, the sessions of the folder's orders that work now.
    Activity(PathBuf),
    /// Answers nothing.
    StopTurn(SessionKey),
    /// Answers whether a session of an order works in the folder or below it.
    WorkingIn(PathBuf),
    /// Answers the names of every running order.
    Running,
    /// An `ide_session::Command` on a session of the factory's registry; answers `Option<ide_session::Reply>`.
    Session(u64, ide_session::Command),
    /// What the user did in an AI tab on an order's session. Answers nothing.
    Tab(u64, TabEvent),
    /// Starts the user's session in the factory's registry from an `ide_session::PortableLaunch`; answers
    /// `Result<u64, LaunchError>`.
    StartUserSession(Box<ide_session::PortableLaunch>),
    /// Answers nothing.
    EndUserSession(u64),
    /// An `ide_session::HandleCall` on a session of the factory's registry, such as stopping its turn; answers
    /// `Option<ide_session::HandleReply>` once the agent replied, through [`Served::handle`], as the agent may answer
    /// later on a thread of its own.
    Handle(u64, ide_session::HandleCall),
}

/// What the user did in an AI tab on an order's session, which the order's factory hears of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabEvent {
    /// The user intervened.
    Intervened,
    /// The user switched the model.
    ModelSwitched(String),
    /// The user answered the request.
    Answered(String),
}

/// What the server tells its clients of the factory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", content = "with", rename_all = "snake_case")]
pub enum Event {
    /// The folder's orders changed; the views read them anew.
    Changed(PathBuf),
    /// The sessions of the folder's orders changed, for the activity view.
    Activity(PathBuf),
    /// A session of the factory's registry has something for the AI tabs on it.
    SessionFed(u64),
    /// A draft started as an order, or the words of what kept it back.
    DraftStarted {
        /// The folder.
        root: PathBuf,
        /// The draft.
        draft: String,
        /// The order, or why not.
        outcome: Result<OrderId, Vec<String>>,
    },
    /// A notification about an order (E175), which a Mac client posts unless the user looks at the order's tab.
    Notify {
        /// The folder.
        root: PathBuf,
        /// The order.
        order: OrderId,
        /// The order's title.
        title: String,
        /// What happened.
        body: String,
    },
}

/// What the server asks a Mac client back: secrets it never reads itself (R126) and what needs them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ask", content = "with", rename_all = "snake_case")]
pub enum Ask {
    /// The account an order's session of the harness (`ide_session::accounts::Harness::id`) runs with; answers
    /// `Option<Account>`.
    Account(String),
    /// The own agent's model for a new thread and its endpoint; answers `Option<(ModelChoice, Endpoint)>`.
    OwnChoice,
    /// The own agent's sandboxed configuration; answers `Option<ide_agent::portable::PortableConfig>`.
    OwnConfig {
        /// The thread.
        thread: ide_thread::ThreadId,
        /// The folder the session works in.
        root: PathBuf,
        /// The model.
        choice: ide_agent::ModelChoice,
    },
    /// The folder's remote with its service and the token of its host; answers `Option<Forge>`.
    Forge(PathBuf),
    /// Whether the folder can publish to its service; answers `ForgeAccess`.
    Access(PathBuf),
}

/// An order's session as its AI tab shows it, across the socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundSession {
    /// The session in the factory's registry.
    pub id: u64,
    /// What the tab's badge says.
    pub badge: String,
    /// The order's title.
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
    /// The key of an API key account.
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
    /// The remote's name.
    pub remote: String,
    /// GitLab rather than GitHub.
    pub gitlab: bool,
    /// `ide_ci::Forge::host`.
    pub host: String,
    /// `ide_ci::Forge::web`.
    pub web: String,
    /// `ide_ci::Forge::api`.
    pub api: String,
    /// `ide_ci::Forge::project`.
    pub project: String,
    /// The token of the host.
    pub token: Option<String>,
}

impl Forge {
    /// The remote `remote` on `forge` with `token`.
    pub fn of(remote: String, forge: &ide_ci::Forge, token: Option<String>) -> Forge {
        Forge {
            remote,
            gitlab: forge.kind == ide_ci::Kind::GitLab,
            host: forge.host.clone(),
            web: forge.web.clone(),
            api: forge.api.clone(),
            project: forge.project.clone(),
            token,
        }
    }

    /// The service's repository again.
    pub fn forge(&self) -> ide_ci::Forge {
        ide_ci::Forge {
            kind: if self.gitlab {
                ide_ci::Kind::GitLab
            } else {
                ide_ci::Kind::GitHub
            },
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
