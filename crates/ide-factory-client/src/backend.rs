//! What the app asks of the factory of one folder, wherever it runs, by concern.

use std::path::PathBuf;
use std::rc::Rc;

use ide_factory::options::NewOrder;
use ide_factory::panel::{Board, Fleet, Panel};
use ide_factory::workflow::rules::Loosening;
use ide_factory::workflow::{GateSandbox, WorkflowError};
use ide_factory::{HunkId, InputKind, OrderId, Refusal, RequestId, RestoreProblem, Role, SessionKey};
use ide_leitstand::Command;
use ide_leitstand::model::detail::Detail;
use ide_leitstand::model::draft::{Draft, DraftContext, KeptFile};
use ide_leitstand::model::setup::Setup;
use ide_leitstand::wire::not_now;
use ide_session::SessionId;

/// What hears the outcome of a call to the factory, on the main thread, later where a server runs the factory (E430).
pub type Then<T> = Box<dyn FnOnce(T)>;

/// The factory of one folder.
pub trait Backend: Lifecycle + Orders + Commands + Drafts + SetupSteps + Sessions {}

impl<T: Lifecycle + Orders + Commands + Drafts + SetupSteps + Sessions> Backend for T {}

/// What the factory hears of the folder's windows, trust and workflow file.
pub trait Lifecycle {
    /// A window shows the folder: its factory starts once the user trusts it, or hears that it has a window.
    fn attach(&self);
    /// The user trusts the folder now (E22).
    fn trust_changed(&self);
    /// A window lets the folder go; unless it is `shown_elsewhere`, the orders pause where they need a window (E166).
    fn folder_closed(&self, shown_elsewhere: bool);
    /// The names of the running orders that would pause if the folder lost a window.
    fn would_pause(&self, shown_elsewhere: bool) -> Vec<String>;
    /// Reads the folder's workflow file again.
    fn reload_rules(&self);
}

/// What the factory shows: its orders, their diffs and figures, and what the user should know about the folder. A read
/// that has no answer yet finds nothing, and the folder's views look again once one came.
pub trait Orders {
    /// The orders as the panel lists them; `None` while the folder has no factory yet.
    fn panel(&self) -> Option<Panel>;
    /// Every order as the Leitstand tab's strip and table show them, before the tab's filter and sort.
    fn board(&self) -> Option<Board>;
    /// The fleet line above the table.
    fn fleet(&self) -> Option<Fleet>;
    /// The figures of the folder's order logs (E180), as last computed; `None` before the first time.
    fn metrics(&self) -> Option<ide_factory::metrics::Metrics>;
    /// The order `order` as its tab shows it; `None` for one the folder does not know.
    fn order(&self, order: &OrderId) -> Option<Detail>;
    /// The diff of `order` by file with the id of each hunk, as last read for the diff it holds now; empty while it is
    /// being read (E224).
    fn review_files(&self, order: &OrderId) -> Vec<(ide_git::FileDiff, Vec<HunkId>)>;
    /// The specification of `order` while it has one.
    fn spec(&self, order: &OrderId) -> Option<String>;
    /// Hands `then` the folder of the worktree of `order`, while it has one.
    fn worktree(&self, order: &OrderId, then: Then<Option<PathBuf>>);
    /// Whether the factory has read its logs and drafts.
    fn loaded(&self) -> bool;
    /// What the user should know about the folder beyond its orders: errors of the workflow file, loosenings that
    /// wait for confirmation (E190) and logs that could not be read at the start (E167).
    fn notices(&self) -> FolderNotices;
}

/// The user's commands.
pub trait Commands {
    /// Starts the order `order` at the working copy's branch and HEAD; `then` hears its id, or why the factory refused
    /// it.
    fn new_order(&self, order: NewOrder, then: Then<Result<OrderId, Vec<Refusal>>>);
    /// Carries out `command`; `then` hears what it refused, nothing when the factory took it. "Weiter" on an order that
    /// waits for changed gate commands confirms them.
    fn command(&self, command: Command, then: Then<Vec<Refusal>>);
    /// Reads the issue of `order` again, if it came from one, to tell whether its text changed since the order came
    /// in (E176).
    fn check_issue(&self, order: &OrderId);
}

/// The drafts of orders, kept across restarts (E219).
pub trait Drafts {
    /// What a draft checks against: the stage its orders could run in, the rules, whether the working copy has
    /// uncommitted changes, and what is known about each path (E185, E220).
    fn draft_context(&self) -> DraftContext;
    /// The drafts, oldest first; `None` while they cannot be read.
    fn drafts(&self) -> Option<Vec<Draft>>;
    /// A new draft's id, for `then`; empty where none came.
    fn new_draft_id(&self, then: Then<String>);
    /// Keeps `draft` as it reads now.
    fn save_draft(&self, draft: Draft);
    /// Copies `file` into the folder of the draft `draft`; `then` hears the copy's path.
    fn keep_file(&self, draft: &str, file: KeptFile, then: Then<Option<PathBuf>>);
    /// Throws the draft `draft` away with its copies.
    fn discard_draft(&self, draft: &str);
    /// Starts `draft` as an order once its files are frozen; the outcome comes as the host's `draft_started`.
    fn start_draft(&self, draft: Draft);
}

/// The setup a folder needs before its first order (E227).
pub trait SetupSteps {
    /// The setup the folder still needs; `None` once its check commands are confirmed.
    fn setup(&self) -> Option<Setup>;
    /// Takes the user's choices: the command lines in order, which offered paths are copied and the sandbox level.
    fn choose_setup(&self, runs: &[String], copied: &[bool], sandbox: GateSandbox);
    /// Starts the trial run of the setup.
    fn try_setup(&self);
    /// Writes the workflow file from the setup and confirms its check commands, once the trial passed.
    fn confirm_setup(&self);
}

/// The sessions of the orders.
pub trait Sessions {
    /// Hands `then` the session of the current role of `order` as an AI tab opens it; `None` where none runs.
    fn order_tab(&self, order: &OrderId, then: Then<Option<OrderTab>>);
    /// The sessions of the folder's orders that work now, each with its order's title and role.
    fn activity(&self) -> Vec<(String, Role, SessionKey)>;
    /// Stops the turn of the session `key`.
    fn stop_turn(&self, key: &SessionKey);
    /// Whether a session of an order works in the folder or below it.
    fn working_in(&self) -> bool;
}

impl dyn Backend + '_ {
    /// [`Commands::command`] for `kind`, one of `InputKind`'s user commands; anything else is refused as not now.
    pub fn send(&self, kind: InputKind, then: Then<Vec<Refusal>>) {
        match Command::of(kind) {
            Some(command) => self.command(command, then),
            None => then(not_now()),
        }
    }

    /// Allows or refuses the permission request `request` of the session of `order` that waits for the user (C72).
    pub fn decide(&self, order: &OrderId, request: &RequestId, allow: bool, then: Then<Vec<Refusal>>) {
        let decide = Command::Decide {
            order: order.clone(),
            request: request.clone(),
            allow,
        };
        self.command(decide, then);
    }

    /// Confirms `loosening` on this Mac (E190).
    pub fn confirm_loosening(&self, loosening: &Loosening) {
        self.command(Command::ConfirmLoosening(loosening.clone()), Box::new(drop));
    }
}

/// An order's session as an AI tab opens it.
pub struct OrderTab {
    pub session: SessionId,
    /// What the tab's badge says.
    pub badge: String,
    pub title: String,
    /// The registry that runs the session.
    pub sessions: Rc<dyn ide_agent_host::reach::Sessions>,
}

/// What the Leitstand tab shows above the fleet line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FolderNotices {
    /// What is wrong with the workflow file; while it has errors, no new station starts.
    pub errors: Vec<WorkflowError>,
    /// The loosenings the workflow file asks for that this Mac has not confirmed.
    pub loosenings: Vec<Loosening>,
    /// Logs that could not be read in full at the start.
    pub problems: Vec<RestoreProblem>,
    /// The server that runs the folder's orders cannot be reached, so the views show none (docs/phase-22.md, E289).
    pub unreachable: bool,
    /// Why the folder's orders cannot run at all, said in place of everything else.
    pub blocked: Option<String>,
}
