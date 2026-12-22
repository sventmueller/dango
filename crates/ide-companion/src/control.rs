//! An agent thread as the iPhone shows it, and the commands the iPhone and its voice assistant send the Mac about
//! threads, workspaces and orders (E241, E245, E248). Both travel as JSON in records of the shared CloudKit container.

use serde::{Deserialize, Serialize};

use crate::{OrderAct, Status, Want, lenient};

/// The record type of an agent thread; one record per agent tab, named [`thread_record`].
pub const THREAD_TYPE: &str = "Thread";
/// The field holding the [`ThreadView`] as JSON.
pub const THREAD_FIELD: &str = "thread";
/// The record type of a command for a Mac; one record per command, named `cmd-<id>`.
pub const COMMAND_TYPE: &str = "Command";
/// The field holding the [`Command`] as JSON.
pub const COMMAND_FIELD: &str = "command";
/// What starts the name of the record among the commands that says when the iPhone app was last in front.
pub const HERE_PREFIX: &str = "here-";
/// That record's number field, in milliseconds since 1970.
pub const SEEN_FIELD: &str = "seen";
/// How long after the app was last seen in front the Macs read the commands every few seconds, in milliseconds.
pub const HERE_LIFETIME_MS: f64 = 2.0 * 60.0 * 1000.0;
/// How often an iPhone in front says which sessions it shows, in milliseconds (E277).
pub const WATCH_EVERY_MS: f64 = 10.0 * 1000.0;
/// How long a Mac keeps writing a session's thread after an iPhone last said it shows it, in milliseconds.
pub const WATCH_LIFETIME_MS: f64 = 20.0 * 1000.0;
/// How many sessions one iPhone watches at most.
pub const WATCH_MOST: usize = 2;
/// What starts the name of the record among the commands that says when the app on a Mac last answered, followed by the
/// Mac's prefix; its [`SEEN_FIELD`] holds the time (E261).
pub const ALIVE_PREFIX: &str = "alive-";
/// How often the Mac app writes that record while the iPhone app is in front, in milliseconds.
pub const ALIVE_EVERY_MS: f64 = 10.0 * 1000.0;
/// How old that record may be for the iPhone to count the Mac reachable, in milliseconds.
pub const ALIVE_FRESH_MS: f64 = 25.0 * 1000.0;

/// The prefix of the Mac that workspace or session id `id` belongs to.
pub fn mac_prefix(id: &str) -> &str {
    id.split('-').next().unwrap_or(id)
}
/// How many images a prompt carries at most.
pub const MAX_IMAGES: usize = 4;

/// The asset field of a command's record that holds its image `index`.
pub fn image_field(index: usize) -> String {
    format!("image{index}")
}

/// How much of a thread's history a record carries, newest entries first kept.
pub const THREAD_BYTES: usize = 200_000;
/// How long a command waits for its Mac before it no longer counts, in milliseconds.
pub const COMMAND_LIFETIME_MS: f64 = 10.0 * 60.0 * 1000.0;
/// How far a command's sending time may lie ahead of the Mac's clock, in milliseconds; one further ahead never counts,
/// as it would otherwise never expire.
pub const COMMAND_AHEAD_MS: f64 = 5.0 * 60.0 * 1000.0;
/// The record type that tells the iPhone an agent waits for an answer; created once per request, named
/// [`wait_record`], its creation shows a notification.
pub const WAIT_TYPE: &str = "Wait";
/// The string field with the notification's title, the workspace and thread.
pub const WAIT_TITLE: &str = "title";
/// The string field with the notification's text, what the agent asks.
pub const WAIT_TEXT: &str = "text";
/// The string field with the session the request belongs to, for opening its thread.
pub const WAIT_SESSION: &str = "session";

/// The record type of a notice that an agent asks for permission, which the iPhone shows with the buttons of
/// [`ASK_CATEGORY`] (E251); named [`wait_record`] like a `Wait`, with its fields and those below.
pub const ASK_TYPE: &str = "Ask";
/// The notification category whose buttons allow or refuse an `Ask` once.
pub const ASK_CATEGORY: &str = "ask";
/// The number field with the request's entry id.
pub const ASK_ENTRY: &str = "entry";
/// The string field with the id of the choice that allows once.
pub const ASK_ALLOW: &str = "allow";
/// The string field with the id of the choice that refuses.
pub const ASK_DENY: &str = "deny";
/// The string field with the request's [`Request::token`], which an answer from the notification names.
pub const ASK_TOKEN: &str = "token";

/// What a notice opens when tapped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The thread of agent session `0`, which waits for the user.
    Waits(String),
    /// The thread of agent session `0`, which finished.
    Done(String),
    /// Order session `0`, which waits for the user.
    Order(String),
    /// The CI of workspace `0`, whose pipeline failed.
    Ci(String),
    /// Several requests of the Mac whose ids start with `0` wait, more than it tells one by one (E275); a tap opens the
    /// overview.
    Many(String),
}

impl Notice {
    /// The record name of the notice; `n` tells notices of the same session apart.
    pub fn record(&self, n: u64) -> String {
        match self {
            Notice::Waits(session) => wait_record(session, &n.to_string()),
            Notice::Done(session) => format!("done-{session}-{n}"),
            Notice::Order(session) => format!("order-{session}-{n}"),
            Notice::Ci(workspace) => format!("ci-{workspace}-{n}"),
            Notice::Many(prefix) => format!("many-{prefix}-{n}"),
        }
    }

    /// The notice record `record` is, `None` for a name of another kind.
    pub fn of_record(record: &str) -> Option<Notice> {
        let (kind, rest) = record.split_once('-')?;
        let (target, n) = rest.rsplit_once('-')?;
        if target.is_empty() || n.parse::<u64>().is_err() {
            return None;
        }
        let target = target.to_owned();
        match kind {
            "wait" => Some(Notice::Waits(target)),
            "done" => Some(Notice::Done(target)),
            "order" => Some(Notice::Order(target)),
            "ci" => Some(Notice::Ci(target)),
            "many" => Some(Notice::Many(target)),
            _ => None,
        }
    }
}

/// The record name of the notice that the request with [`Request::token`] `token` of session `session` waits, so that
/// a new request under an old entry id gets a notice of its own.
pub fn wait_record(session: &str, token: &str) -> String {
    format!("wait-{session}-{token}")
}

/// The record name of the thread that is session `session` of the Macs' snapshots.
pub fn thread_record(session: &str) -> String {
    format!("thread-{session}")
}

/// An agent thread: its history and the requests that wait for the user.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadView {
    /// The session id of the Macs' snapshots.
    pub session: String,
    pub workspace: String,
    pub title: String,
    /// The agent's id, such as `claude` or `codex`.
    pub agent: String,
    #[serde(deserialize_with = "lenient::or_default")]
    pub status: Status,
    /// The newest entries in order, as many as fit [`THREAD_BYTES`].
    #[serde(deserialize_with = "lenient::entries")]
    pub lines: Vec<Line>,
    /// What waits for the user's answer.
    #[serde(deserialize_with = "lenient::entries")]
    pub requests: Vec<Request>,
    #[serde(default)]
    pub model: Option<Setting>,
    #[serde(default)]
    pub effort: Option<Setting>,
    /// The models an [`Action::Configure`] can choose.
    #[serde(default)]
    pub models: Vec<Setting>,
    /// The efforts an [`Action::Configure`] can choose.
    #[serde(default)]
    pub efforts: Vec<Setting>,
    /// The permission modes an [`Action::SetMode`] can choose; empty where the thread offers none or the Mac predates
    /// them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<ModeChoice>,
    /// The work the agent keeps running beside its turn, then the latest that ended.
    #[serde(default, deserialize_with = "lenient::entries")]
    pub tasks: Vec<Task>,
    /// Older lines were left out to keep the record within [`THREAD_BYTES`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trimmed: bool,
    /// Whether the agent compacts its context now, which the thread shows as its last line (E286).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compacting: bool,
}

/// Work an agent keeps running beside its turn, such as a shell command or a subagent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// The agent's task id, which an [`Action::StopTask`] names.
    pub id: String,
    pub kind: TaskKind,
    /// What the user reads, such as the command.
    pub label: String,
    pub state: TaskState,
    /// When it started, in milliseconds since 1970.
    pub started: Option<u64>,
    /// When it ended, in milliseconds since 1970.
    pub ended: Option<u64>,
}

/// What sort of work a [`Task`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    #[serde(alias = "Shell")]
    Shell,
    /// A command watched for output.
    #[serde(alias = "Monitor")]
    Monitor,
    #[serde(alias = "Subagent")]
    Subagent,
    #[serde(alias = "Workflow")]
    Workflow,
    #[serde(alias = "Other")]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    #[serde(alias = "Pending")]
    Pending,
    #[serde(alias = "Running")]
    Running,
    #[serde(alias = "Paused")]
    Paused,
    #[serde(alias = "Completed")]
    Completed,
    #[serde(alias = "Failed")]
    Failed,
    /// Stopped before it finished.
    #[serde(alias = "Stopped")]
    Stopped,
}

impl TaskState {
    pub fn ended(self) -> bool {
        matches!(self, TaskState::Completed | TaskState::Failed | TaskState::Stopped)
    }
}

/// A model or reasoning effort a thread offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    /// What [`Action::Configure`] sends back.
    pub id: String,
    /// What the Mac's picker calls it.
    pub label: String,
}

/// A permission mode a thread offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeChoice {
    /// What [`Action::SetMode`] sends back.
    pub id: String,
    /// What the Mac's mode pill calls it.
    pub label: String,
    /// The SF Symbol of the pill's entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// The group of the pill's menu it stands in; the own agent's profile and its approval are two.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub section: u8,
    /// The thread runs in it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
    /// Whether it can be picked now; the own agent's approvals cannot while it only asks.
    #[serde(default = "yes", skip_serializing_if = "Clone::clone")]
    pub enabled: bool,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

fn yes() -> bool {
    true
}

/// One entry of a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// The entry's id in the thread, stable while the entry changes.
    pub id: u64,
    pub role: Role,
    /// The message, the thought, a tool's title, a to-do list or a notice as plain text or markdown.
    pub text: String,
    /// Where a tool call stands; `None` for other entries.
    #[serde(default, deserialize_with = "lenient::or_default")]
    pub tool: Option<Step>,
    /// The agent still writes it.
    pub streaming: bool,
    /// The id of the iPhone's [`Command`] that sent this message of the user, so the iPhone matches its pending prompt
    /// even when the Mac masked or reworded the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[serde(alias = "User")]
    User,
    #[serde(alias = "Agent")]
    Agent,
    /// The agent's reasoning.
    #[serde(alias = "Thought")]
    Thought,
    #[serde(alias = "Tool")]
    Tool,
    /// The agent's to-do list.
    #[serde(alias = "Todos")]
    Todos,
    /// A status line: an error, a retry, a limit.
    #[serde(alias = "Notice")]
    Notice,
    /// A request, answered or open; open ones are also in [`ThreadView::requests`].
    #[serde(alias = "Request")]
    Request,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    #[serde(alias = "Pending")]
    Pending,
    #[serde(alias = "Running")]
    Running,
    #[serde(alias = "Done")]
    Done,
    #[serde(alias = "Failed")]
    Failed,
}

/// A request that waits for the user: a permission, questions or a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// The entry's id, which an [`Action::Answer`] names.
    pub entry: u64,
    pub kind: RequestKind,
    /// What is asked, in one line.
    pub title: String,
    /// More about it: the command, the file, the question or the plan.
    pub detail: String,
    /// The answers, in the order the Mac shows them.
    pub choices: Vec<Choice>,
    /// Whether the Mac takes [`TEXT_CHOICE`], [`ANSWERS_CHOICE`] and [`CANCEL_CHOICE`] for it; an older Mac leaves
    /// it false.
    #[serde(default)]
    pub takes_text: bool,
    /// A question request's questions with their options, which [`ANSWERS_CHOICE`] answers; empty from an older Mac.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Asked>,
    /// What tells this request from another with the same entry id, which an [`Action::Answer`] names (E283); empty
    /// from an older Mac.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    /// Whether [`CANCEL_CHOICE`] declines the request without stopping the agent's turn, which the card's close button
    /// offers (E284); false from an older Mac.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub declinable: bool,
}

impl Request {
    /// The choices of a permission request that allow it once and refuse it once, when it has both, which an `Ask`
    /// record's buttons send.
    pub fn allow_and_deny(&self) -> Option<(String, String)> {
        if self.kind != RequestKind::Permission {
            return None;
        }
        let allow = self.choices.iter().find(|c| c.allows && !c.always)?;
        let deny = self.choices.iter().find(|c| !c.allows && !c.always)?;
        Some((allow.id.clone(), deny.id.clone()))
    }
}

/// The [`Request::token`] of the request in entry `entry` of thread `thread`, asked by the agent as `request_id` at
/// `at_ms`; a new thread or an agent's new request under the same entry id gets another one.
pub fn request_token(thread: &str, entry: u64, request_id: &str, at_ms: u64) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in [
        thread.as_bytes(),
        &entry.to_le_bytes(),
        request_id.as_bytes(),
        &at_ms.to_le_bytes(),
    ]
    .into_iter()
    .flat_map(|part| part.iter().chain(&[0xff]))
    {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    hash.to_string()
}

/// A question the agent asks, with the options it offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub question: String,
    /// Its short title, if the agent gave one.
    pub header: Option<String>,
    pub options: Vec<Offered>,
    /// Several options may be chosen together.
    pub multi: bool,
}

/// An option a question offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    /// What the option says, and the answer the agent gets.
    pub label: String,
    /// What it means, if the agent said.
    pub description: Option<String>,
}

/// The choice of an [`Action::Answer`] whose `text` answers the request: a question's own answer, the reason a
/// permission is refused, the comment a plan is revised by.
pub const TEXT_CHOICE: &str = "text";
/// The choice of an [`Action::Answer`] whose `answers` answer a question request's questions, one each.
pub const ANSWERS_CHOICE: &str = "answers";
/// The choice of an [`Action::Answer`] that cancels a question as Esc does on the Mac: declined, and the turn stops.
pub const CANCEL_CHOICE: &str = "cancel";
/// The answer an order's agent reads when the user declines its question, as an agent hears a declined question on
/// the Mac.
pub const DECLINED_ANSWER: &str = "The user declined to answer this question.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    /// The agent asks to use a tool.
    #[serde(alias = "Permission")]
    Permission,
    /// The agent asks questions with options.
    #[serde(alias = "Question")]
    Question,
    /// The agent asks to carry out its plan.
    #[serde(alias = "Plan")]
    Plan,
}

/// One answer to a request; its id is what [`Action::Answer`] sends back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// What the Mac maps back to the answer.
    pub id: String,
    /// What the button says.
    pub label: String,
    /// Allows something, as opposed to refusing or rejecting it.
    pub allows: bool,
    /// Allows it for good, beyond this one request; voice never gives such an answer.
    #[serde(default)]
    pub always: bool,
}

/// A command for the Mac whose workspace or thread it names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Command {
    /// Unique; the record is `cmd-<id>`.
    pub id: String,
    /// When it was sent, in milliseconds since 1970.
    pub sent: f64,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    /// Its file name, if it had one.
    pub name: Option<String>,
    /// Its type, such as `image/jpeg`.
    pub media_type: String,
    /// The asset field of the command's record that holds it, one of [`image_field`].
    pub field: String,
    /// Its bytes in standard base64, where the command carries them itself, as on the direct way to a server; `None`
    /// over iCloud, where they are the record's asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Sends `text` with `images` to thread `session` as the user's message, queued while a turn runs.
    #[serde(alias = "Prompt")]
    Prompt {
        session: String,
        text: String,
        /// The images attached, at most [`MAX_IMAGES`]; their files are assets of the command's record.
        #[serde(default)]
        images: Vec<Image>,
    },
    /// Answers request `entry` of thread `session` with choice `choice`.
    #[serde(alias = "Answer")]
    Answer {
        session: String,
        /// The request's entry id.
        entry: u64,
        /// The id of the chosen [`Choice`], or [`TEXT_CHOICE`], [`ANSWERS_CHOICE`] or [`CANCEL_CHOICE`].
        choice: String,
        /// What the user typed, for [`TEXT_CHOICE`]; an older Mac ignores the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// The answer to each question in turn, for [`ANSWERS_CHOICE`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        answers: Vec<String>,
        /// The answered request's [`Request::token`]; the Mac refuses an answer without it or with another (E283).
        #[serde(default, skip_serializing_if = "String::is_empty")]
        token: String,
    },
    /// Stops the turn that runs in thread `session`.
    #[serde(alias = "Stop")]
    Stop { session: String },
    /// Stops background task `task` of thread `session`.
    #[serde(alias = "StopTask")]
    StopTask {
        session: String,
        /// The [`Task::id`].
        task: String,
    },
    /// Has thread `session` run with `model` and `effort`, ids of its [`ThreadView::models`] and
    /// [`ThreadView::efforts`]; `None` keeps what it runs with.
    #[serde(alias = "Configure")]
    Configure {
        session: String,
        model: Option<String>,
        effort: Option<String>,
    },
    /// Has thread `session` run in permission mode `mode`, an id of its [`ThreadView::modes`].
    #[serde(alias = "SetMode")]
    SetMode { session: String, mode: String },
    /// Opens a thread of agent `agent` in workspace `workspace`, sending `prompt` if there is one.
    #[serde(alias = "NewThread")]
    NewThread {
        workspace: String,
        /// The agent's id, such as `claude` or `codex`.
        agent: String,
        /// The first message.
        prompt: Option<String>,
        /// Its images, as a prompt's; only where the server names [`crate::CAN_OPEN_WITH_IMAGES`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<Image>,
    },
    /// Has the Mac write what `want` names as the command's `Detail` record (E248).
    #[serde(alias = "Fetch")]
    Fetch(Want),
    /// Restores the project of agent thread `session` to checkpoint `checkpoint`, refused when HEAD is no longer
    /// `head` (E249, E250).
    #[serde(alias = "Restore")]
    Restore {
        session: String,
        /// The [`crate::Checkpoint::id`].
        checkpoint: String,
        /// The HEAD commit the iPhone saw.
        head: String,
    },
    /// Commits every change of workspace `workspace` with `message`, refused when HEAD is no longer `head` (E252).
    #[serde(alias = "Commit")]
    Commit {
        workspace: String,
        message: String,
        /// The HEAD commit the iPhone saw.
        head: String,
    },
    /// Pushes workspace `workspace`'s branch, refused when HEAD is no longer `head` (E252).
    #[serde(alias = "Push")]
    Push {
        workspace: String,
        /// The HEAD commit the iPhone saw.
        head: String,
    },
    /// Runs the failed jobs of CI run `run` of workspace `workspace` again.
    #[serde(alias = "RerunCi")]
    RerunCi {
        workspace: String,
        /// The [`crate::CiRun::id`].
        run: String,
    },
    /// Opens an agent thread in workspace `workspace` with the end of CI job `job`'s log, as the Mac's CI panel does.
    #[serde(alias = "FixCi")]
    FixCi {
        workspace: String,
        /// The [`crate::CiJob::id`].
        job: String,
    },
    /// Stops what terminal `session` runs, as Ctrl-C does (E253).
    #[serde(alias = "Interrupt")]
    Interrupt { session: String },
    /// Closes terminal or agent thread `session` on the Mac, as its tab's close button does (E270).
    #[serde(alias = "Close")]
    Close {
        /// The terminal's or thread's session id.
        session: String,
    },
    /// Does `act` with order `session` of the Software Factory (E254).
    #[serde(alias = "Order")]
    Order { session: String, act: OrderAct },
    /// Starts an order in workspace `workspace` from `text`, its first line the title.
    #[serde(alias = "NewOrder")]
    NewOrder {
        workspace: String,
        /// What the order asks for.
        text: String,
    },
    /// Creates file `path` of workspace `workspace` with `text`, refused when it exists (E258).
    #[serde(alias = "CreateFile")]
    CreateFile {
        workspace: String,
        /// The file's path in the project.
        path: String,
        text: String,
    },
    /// Replaces the text of file `path` of workspace `workspace` with `text`, refused when the file no longer has the
    /// content `revision` names or an editor on the Mac holds unsaved changes of it (E263).
    #[serde(alias = "SaveFile")]
    SaveFile {
        workspace: String,
        /// The file's path in the project.
        path: String,
        /// What the file holds from now on.
        text: String,
        /// The [`crate::FileText::revision`] the iPhone changed.
        revision: String,
    },
    /// The sessions an iPhone shows now, at most [`WATCH_MOST`], whose threads the Macs keep writing (E277). It travels
    /// only in the iPhone's presence record, every [`WATCH_EVERY_MS`] while the app is in front, and is never stored as a
    /// command of its own nor answered.
    #[serde(alias = "Watch")]
    Watch {
        /// The session ids, of any Mac.
        sessions: Vec<String>,
    },
    /// Opens a terminal in workspace `workspace` that runs `command` if there is one; the Mac answers with the
    /// terminal's lines as a detail, whose [`crate::TextTail::session`] names it (E259).
    #[serde(alias = "NewTerminal")]
    NewTerminal { workspace: String, command: Option<String> },
    /// Types `text` and Enter into terminal `session` (E259): a command when `running` is `None` and the shell
    /// waits, else an answer to the program `running` names, refused when another one runs by then.
    #[serde(alias = "TypeLine")]
    TypeLine {
        session: String,
        /// The line.
        text: String,
        /// The program the iPhone saw running.
        running: Option<String>,
    },
    /// Makes account `account` of agent `agent` the one the agent's new sessions run with on the Mac that
    /// [`crate::Accounts::target`] `target` names (E238).
    #[serde(alias = "UseAccount")]
    UseAccount {
        /// The Mac's [`crate::Accounts::target`].
        target: String,
        /// The agent's id, such as `claude`.
        agent: String,
        /// The [`crate::AccountShown::id`].
        account: String,
    },
    /// Has the Mac that `target` names read the usage of its logins whose report is old, which its next snapshot
    /// carries; answered at once.
    #[serde(alias = "ReadUsage")]
    ReadUsage {
        /// The Mac's [`crate::Accounts::target`].
        target: String,
    },
    /// Puts folder `folder` on the list of the server that `server` names, [`crate::server_target`], made first with
    /// `make_folder` and trusted with `trust` (E388).
    #[serde(alias = "CreateWorkspace")]
    CreateWorkspace {
        server: String,
        /// The folder's path on the server, absolute or under its home folder.
        folder: String,
        /// The name the list shows, the folder's name when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        make_folder: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        trust: bool,
    },
    /// Takes workspace `workspace` off its server's list, leaving its files; the server answers with a
    /// [`crate::Detail::Busy`] naming what still runs there unless `stop` ends it.
    #[serde(alias = "RemoveWorkspace")]
    RemoveWorkspace {
        workspace: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        stop: bool,
    },
    /// Trusts the folder of workspace `workspace`, or takes the trust back (E22).
    #[serde(alias = "TrustWorkspace")]
    TrustWorkspace { workspace: String, trusted: bool },
}

impl Action {
    /// The workspace or session the command is about, whose id starts with its Mac's prefix.
    pub fn target(&self) -> &str {
        match self {
            Action::Prompt { session, .. }
            | Action::Answer { session, .. }
            | Action::Stop { session }
            | Action::StopTask { session, .. }
            | Action::Configure { session, .. }
            | Action::SetMode { session, .. }
            | Action::Restore { session, .. }
            | Action::Interrupt { session }
            | Action::Close { session }
            | Action::TypeLine { session, .. }
            | Action::Order { session, .. } => session,
            Action::NewThread { workspace, .. }
            | Action::Commit { workspace, .. }
            | Action::Push { workspace, .. }
            | Action::RerunCi { workspace, .. }
            | Action::FixCi { workspace, .. }
            | Action::NewOrder { workspace, .. }
            | Action::CreateFile { workspace, .. }
            | Action::SaveFile { workspace, .. }
            | Action::NewTerminal { workspace, .. }
            | Action::RemoveWorkspace { workspace, .. }
            | Action::TrustWorkspace { workspace, .. } => workspace,
            Action::CreateWorkspace { server, .. } => server,
            Action::Fetch(want) => want.target(),
            Action::Watch { sessions } => sessions.first().map_or("", String::as_str),
            Action::UseAccount { target, .. } | Action::ReadUsage { target } => target,
        }
    }

    /// The id [`Action::target`] reads, to readdress the command, as the server does for what a Mac client carries out;
    /// `None` for a `Watch`, which names many.
    pub fn target_mut(&mut self) -> Option<&mut String> {
        match self {
            Action::Prompt { session, .. }
            | Action::Answer { session, .. }
            | Action::Stop { session }
            | Action::StopTask { session, .. }
            | Action::Configure { session, .. }
            | Action::SetMode { session, .. }
            | Action::Restore { session, .. }
            | Action::Interrupt { session }
            | Action::Close { session }
            | Action::TypeLine { session, .. }
            | Action::Order { session, .. } => Some(session),
            Action::NewThread { workspace, .. }
            | Action::Commit { workspace, .. }
            | Action::Push { workspace, .. }
            | Action::RerunCi { workspace, .. }
            | Action::FixCi { workspace, .. }
            | Action::NewOrder { workspace, .. }
            | Action::CreateFile { workspace, .. }
            | Action::SaveFile { workspace, .. }
            | Action::NewTerminal { workspace, .. }
            | Action::RemoveWorkspace { workspace, .. }
            | Action::TrustWorkspace { workspace, .. } => Some(workspace),
            Action::CreateWorkspace { server, .. } => Some(server),
            Action::Fetch(want) => Some(want.target_mut()),
            Action::Watch { .. } => None,
            Action::UseAccount { target, .. } | Action::ReadUsage { target } => Some(target),
        }
    }
}

/// The record name of command `id`.
pub fn command_record(id: &str) -> String {
    format!("cmd-{id}")
}

impl Command {
    pub fn record(&self) -> String {
        command_record(&self.id)
    }

    /// Whether the command is for the Mac whose ids start with `prefix`.
    pub fn is_for(&self, prefix: &str) -> bool {
        self.action.target().starts_with(&format!("{prefix}-"))
    }

    /// Whether the command waited too long to be carried out at `now`, or claims to be sent too far after it.
    pub fn expired(&self, now: f64) -> bool {
        now - self.sent > COMMAND_LIFETIME_MS || self.sent - now > COMMAND_AHEAD_MS
    }
}

/// Serialises `value` as a record's field holds it.
pub fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// The value a record's field holds, `None` for one this version cannot read.
pub fn from_json<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    serde_json::from_str(text).ok()
}

mod fit;
mod hint;
mod images;
pub use fit::fit;
pub use hint::{HINT_BYTES, HINT_KEEP, HINT_KEEP_MS, hint_json, hinted};
pub use images::{IMAGES_MARK, jpegs, with_images, without_images};

#[cfg(test)]
mod tests;
