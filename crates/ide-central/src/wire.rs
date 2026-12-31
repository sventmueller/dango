//! What the user's own app asks a server of its central workspace, and what it hears of it: the calls and events of the
//! add-on `ide_wire::capability::CENTRAL`. Nobody else learns that there is one (E649).

mod drafts;
mod memory;
mod plans;
mod runs;
mod sources;
mod talk;

use ide_automations::Automation;
use serde::{Deserialize, Serialize};

pub use drafts::{AttachedFile, Draft, DraftAttachment, DraftDeed, DraftKind, DraftState, DraftText, Drafts};
pub use memory::{Export, ExportedFile, Memory, Note, Version, Versions};
pub use plans::{PlanTemplate, Plans, ProjectPlans, QuietHours, TaskLine, Tasks};
pub use runs::{AutomationRuns, RunsOf};
pub use sources::{
    CentralSources, ConnectionChoice, FolderChoice, OfferedModel, Operator, OperatorChoice, Operators, SignInLine,
    VisibleConnections,
};
pub use talk::{
    Card, CardAsk, CardState, Entries, Marks, ProjectRef, SAID_BYTES, SAID_FILES, Said, SaidFile, SettingsPage, Spent,
    Talk, TalkEntry, Task, TaskState, Way, WorkFile,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// Answers [`CentralOverview`].
    Overview {},
    /// Answers [`CentralSettings`], as the two calls after it do.
    CentralSettings {},
    ChooseProjects {
        projects: VisibleProjects,
    },
    /// Switched off it shows and does nothing; its folder stays.
    SwitchCentral {
        on: bool,
    },
    /// Answers [`Talk`]: the entries that changed after revision `since`, or the latest ones without it.
    Talk {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
    },
    /// Answers [`Entries`]: those right before the entry `before`, across every new beginning.
    EarlierTalk {
        before: u64,
    },
    /// Answers [`Entries`], the latest first.
    SearchTalk {
        text: String,
    },
    /// The user says something, for one project where they picked it. Answers [`Talk`], as the calls up to
    /// `ClearTalk` do. One repeated with the same `once` counts once.
    Say {
        once: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        /// Whether it came by speech, which is refused where [`Talk::takes_speech`] does not say otherwise.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        spoken: bool,
        /// At most [`SAID_FILES`] of together [`SAID_BYTES`], with which the text may be empty; only for a server that
        /// says [`Talk::takes_files`], as an earlier one drops them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<SaidFile>,
    },
    /// Answers [`AttachedFile`]: the one with the id `file` of what the user said in `entry`.
    ReadSaidFile {
        entry: u64,
        file: String,
    },
    StopTalk {},
    /// Changes what the card, an entry by its id, would do. It is refused where the card no longer is at `revision`.
    ChangeCard {
        card: u64,
        revision: u64,
        text: String,
        project: String,
        agent: String,
    },
    /// Has the card do what it shows at `revision`, or drops it.
    AnswerCard {
        card: u64,
        revision: u64,
        go: bool,
        /// As that of `Say`; by speech only work goes, as [`crate::speech::may_go`] says.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        spoken: bool,
    },
    /// Deletes all of the conversation; the notes stay.
    ClearTalk {},
    /// Answers [`Memory`], as the calls up to `DeleteNote` do; with `search` only the notes that hold it.
    Memory {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        search: String,
    },
    SetInstructions {
        text: String,
    },
    /// Writes a note of the user's own, or the one with this id anew.
    SaveNote {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        text: String,
    },
    /// Takes over a note the agent proposed.
    AcceptNote {
        note: String,
    },
    DeleteNote {
        note: String,
    },
    /// Answers [`Versions`]: what the note said before, or the instructions without one.
    EarlierVersions {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Answers [`Export`]: the instructions and notes first, then a file for each part of the conversation, one
    /// call after the other with the `next` of the last answer.
    Export {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<u64>,
    },
    /// Answers [`Operators`], as the call after it does.
    Operators {},
    ChooseOperator {
        operator: Operator,
    },
    /// Refused since 6.10, as the agent of this id works with its normal sign-in; answered [`SignInLine`] before.
    SignInOperator {
        agent: String,
    },
    /// Refused since 6.10 as well.
    SignOutOperator {
        agent: String,
    },
    /// Answers [`CentralSources`], as the calls after it do.
    CentralSources {},
    ChooseConnections {
        connections: VisibleConnections,
    },
    /// The folders it may read besides the projects, all of them.
    ChooseFolders {
        folders: Vec<std::path::PathBuf>,
    },
    /// How many days the conversation is kept.
    KeepTalk {
        days: u32,
    },
    /// Answers [`Drafts`], as the call after it does.
    Drafts {},
    UseDraft {
        draft: String,
        revision: u64,
        deed: DraftDeed,
    },
    /// Answers [`AttachedFile`].
    ReadAttachment {
        draft: String,
        attachment: String,
    },
    /// Answers [`CentralSettings`]. Without hours nothing is kept back.
    KeepQuiet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hours: Option<QuietHours>,
    },
    /// Answers [`Plans`], as the calls up to `SeePlan` do.
    Plans {},
    /// Sets one of its own reminders or reports, whole. The user agrees with it to all it reads.
    SetPlan {
        automation: Automation,
    },
    SwitchPlan {
        plan: String,
        on: bool,
    },
    RemovePlan {
        plan: String,
    },
    RunPlan {
        plan: String,
    },
    /// The user has seen what the run that began at `started` brought.
    SeePlan {
        plan: String,
        started: u64,
    },
    /// Answers [`ide_automations::Run`]: the run that began at `started`, or the last one.
    ReadPlan {
        plan: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        started: Option<u64>,
    },
    /// Answers [`Tasks`].
    Tasks {},
    /// Answers [`AutomationRuns`], with the runs that go on or ended after `since`, in seconds since 1970.
    AutomationRuns {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
    },
    /// Answers [`ide_automations::Run`]: that of one of its own automations or of a visible project's, whole.
    ReadRun {
        automation: String,
        started: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Event {
    /// The overview or the settings read differently now.
    OverviewChanged {
        /// That of [`CentralOverview`].
        revision: u64,
    },
    /// The conversation reads differently now.
    TalkChanged {
        /// That of [`Talk`].
        revision: u64,
    },
    /// The instructions or the notes do.
    MemoryChanged {},
    DraftsChanged {},
    /// Its own reminders and reports, or a run of one. Those of the projects change with the overview.
    PlansChanged {},
}

/// Which projects it sees, by the ids of the server's workspaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "show", rename_all = "snake_case")]
pub enum VisibleProjects {
    /// Every one, also those still to come, but for these.
    All {
        except: Vec<String>,
    },
    Only {
        projects: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralSettings {
    /// The id of the workspace, which stays for good.
    pub central: String,
    pub on: bool,
    pub visible: VisibleProjects,
    /// The projects of the server, in the order of its list.
    pub choices: Vec<ProjectChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<QuietHours>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectChoice {
    pub workspace: String,
    pub name: String,
    /// Its folder as the sidebar shows it.
    pub path: String,
    pub visible: bool,
    /// Whether it holds credentials, so that it is never visible, whatever the user chooses.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub barred: bool,
}

/// What waits for the user, runs and comes next in the visible projects; each thing stands in it once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralOverview {
    /// The id of the workspace, which stays for good.
    pub central: String,
    /// While it is off the groups are empty.
    pub on: bool,
    /// Changes whenever the rest does; it starts anew with the server.
    pub revision: u64,
    /// How many projects it sees.
    #[serde(default)]
    pub projects: usize,
    pub waiting: Vec<WaitingEntry>,
    pub running: Vec<RunningEntry>,
    /// The soonest first.
    pub next: Vec<NextEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingEntry {
    /// Stays while the entry does, also over a restart of the server.
    pub id: String,
    pub why: WaitsFor,
    pub title: String,
    /// One line about it, which may be empty where `why` says all there is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// In seconds since 1970, where the server knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    pub place: EntryPlace,
}

/// What an entry waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitsFor {
    /// An answer.
    Question,
    /// Leave to do something, or to begin at all.
    Approval,
    /// The changes of an order are to be accepted.
    Acceptance,
    Finding,
    Failure,
    /// A service wants the user to sign in again.
    SignIn,
    /// Nobody knows whether a step was carried out.
    Unclear,
    /// A draft, for the user to read and send.
    Draft,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningEntry {
    /// As [`WaitingEntry::id`].
    pub id: String,
    pub what: RunningKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// In seconds since 1970, where the server knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    pub place: EntryPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunningKind {
    Thread,
    Order,
    /// An automation without a thread or an order of its own, such as a script.
    Automation,
    #[serde(other)]
    Unknown,
}

/// The next time of an automation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextEntry {
    /// As [`WaitingEntry::id`].
    pub id: String,
    pub title: String,
    /// In seconds since 1970.
    pub due: u64,
    pub place: EntryPlace,
}

/// Where an entry opens: in the project, the most exact of what it names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryPlace {
    /// The project, by the id of the server's workspace.
    pub workspace: String,
    /// The project's name.
    pub project: String,
    /// The server's tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    /// The conversation of an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<AutomationPlace>,
    /// A card in the conversation of the central workspace itself, by the id of its entry; `workspace` is that one then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<u64>,
    /// A draft of the central workspace by its id, among [`Drafts`] or among the replies to chats of the add-on
    /// `mac_sources`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    /// Whether `automation` is a reminder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reminder: bool,
}

/// The automation an entry comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationPlace {
    pub automation: String,
    pub name: String,
    /// The run, by when it began in seconds since 1970; none where no run is meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
}
