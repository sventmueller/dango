//! What the companion app shows of the workspaces open on the user's Macs and the sessions in them: terminals, agent
//! threads and Software Factory orders. Each Mac publishes a [`Snapshot`] of its own, the app reads them all as
//! [`Snapshots`] through the [`Source`] the screens use; [`Demo`] stands in for pictures and tests. What is too large or
//! too sensitive for the snapshot the app fetches on demand ([`Want`], [`Detail`]).

#![forbid(unsafe_code)]

mod accounts;
mod changed_lines;
mod control;
pub mod deliver;
mod demo;
mod fetch;
pub mod followed_thread;
mod grant;
mod lenient;
mod opened_by;
pub mod outbox;
mod overview;
mod preview;
pub mod prompts;
pub mod reading;
mod report;
mod servers;
mod snapshot;
mod tail;
mod typing;
mod widget;
pub mod wire;

pub use accounts::{ACCOUNTS_TARGET, AccountShown, Accounts, AgentAccounts, UsageShown};
pub use control::{
    ALIVE_EVERY_MS, ALIVE_FRESH_MS, ALIVE_PREFIX, ANSWERS_CHOICE, ASK_ALLOW, ASK_CATEGORY, ASK_DENY, ASK_ENTRY,
    ASK_TOKEN, ASK_TYPE, Action, Asked, CANCEL_CHOICE, COMMAND_AHEAD_MS, COMMAND_FIELD, COMMAND_LIFETIME_MS,
    COMMAND_TYPE, Choice, Command, DECLINED_ANSWER, HERE_LIFETIME_MS, HERE_PREFIX, HINT_BYTES, HINT_KEEP, HINT_KEEP_MS,
    IMAGES_MARK, Image, Line, MAX_IMAGES, ModeChoice, Notice, Offered, Pictured, Request, RequestKind, Role,
    SEEN_FIELD, Setting, Step, TEXT_CHOICE, THREAD_BYTES, THREAD_FIELD, THREAD_TYPE, Task, TaskKind, TaskState,
    ThreadView, TypedKey, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE, WATCH_EVERY_MS, WATCH_LIFETIME_MS,
    WATCH_MOST, command_record, fit, from_json, hint_json, hinted, image_field, jpegs, mac_prefix, request_token,
    thread_record, to_json, wait_record, with_images, without_images,
};
pub use demo::Demo;
pub use fetch::{
    Change, Changes, Checkpoint, CiJob, CiRun, CiView, DETAIL_ASSET, DETAIL_AT, DETAIL_FIELD, DETAIL_INLINE_BYTES,
    DETAIL_LIFETIME_MS, DETAIL_TYPE, Detail, DiffKind, DiffLine, DraftEdit, Entry, FileChange, FileDiff, FileText,
    FolderList, GitView, LIVE_WATCH_MS, Listing, MAX_FILE_BYTES, MAX_LINES, OrderAct, OrderAction, OrderCheck,
    OrderDraft, OrderRequest, OrderView, Outcome, Picture, RECEIPT_FIELD, RECEIPT_TYPE, Receipt, TERMINAL_LINES,
    TextTail, Want, detail_record, is_secret_file, live_record, receipt_record, relative_path,
};
pub use grant::{
    GRANT_DEVICE, GRANT_FIELD, GRANT_TYPE, Grant, GrantKey, GrantedPhone, KeyGrant, PHONE_KEY_LIFE, PhoneKey,
    RefusedPhone, grant_record, granted_fingerprint, handed_only, is_private, is_tailnet, is_tailnet_name, key_mark,
    phone_of_record, phone_record,
};
pub use opened_by::Born;
pub use overview::{Activity, Attention, activity, attention, working};
pub use preview::{FilePreview, MAX_PREVIEW_BYTES, previewable};
pub use report::{Answered, Backing, Forwarded, Report, ReportedTab, ReportedWorkspace};
use serde::{Deserialize, Serialize};
pub use servers::{
    CAN_BROWSE, CAN_CREATE, CAN_OPEN_WITH_IMAGES, CAN_REMOVE, CAN_TRUST, Host, SERVER_CAN, is_server_target,
    server_target,
};
pub use snapshot::{Abilities, Device, FIELD, Publication, RECORD_TYPE, Snapshot, Snapshots};
pub use tail::{TAIL_BYTES, Taken, ThreadCopy, ThreadRead, ThreadTail, tail_record, whole_json};
pub use typing::{MOST_KEYS, Typing, Unfit};
pub use widget::{WIDGET_ROWS, WidgetRow, WidgetState};

/// A workspace open on one of the user's Macs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// What the Mac knows it by.
    pub id: String,
    /// The name the sidebar shows.
    pub name: String,
    /// Its folder, as the Mac shows it.
    pub path: String,
    /// The name of the Mac it is open on.
    pub mac: String,
    /// The server it runs on, for a workspace on another machine.
    pub remote: Option<String>,
    /// The agents a new thread in it can run, as the Mac's menu offers them; empty from a Mac before this field.
    #[serde(default, deserialize_with = "lenient::entries")]
    pub agents: Vec<AgentOffer>,
    /// The user trusts its folder, so commits, pushes, orders and new threads may run there (E22).
    #[serde(default)]
    pub trusted: bool,
    /// New threads and terminals start in it without trust too, in an app whose trust only decides whether the
    /// project's own hooks and settings load; older Macs required trust.
    #[serde(default)]
    pub runs_untrusted: bool,
    /// Its Mac's app takes orders of the Software Factory; older Macs did not say, and all of them took orders.
    #[serde(default = "takes_orders")]
    pub orders: bool,
    /// Its branch and changes, for a folder under Git.
    #[serde(default)]
    pub git: Option<GitSummary>,
    /// Its branch's latest CI run, when the folder has CI.
    #[serde(default, deserialize_with = "lenient::or_default")]
    pub ci: Option<CiSummary>,
    /// The id the workspace's own Dango server shows it by, for a remote workspace a Mac shows too; a companion that
    /// sees that id fresh shows the workspace only there.
    #[serde(default)]
    pub served: Option<String>,
}

fn takes_orders() -> bool {
    true
}

impl Workspace {
    /// Whether new threads and terminals may start in it and its terminals take lines.
    pub fn runs(&self) -> bool {
        self.trusted || self.runs_untrusted
    }
}

/// A workspace's branch and changes as the Mac's Git panel last read them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSummary {
    /// The branch checked out, `None` for a detached HEAD.
    pub branch: Option<String>,
    /// How many files changed.
    pub changes: u32,
    /// Commits ahead of the upstream.
    pub ahead: u32,
    /// Commits behind it.
    pub behind: u32,
    /// Lines added and removed against HEAD; `None` from a Mac that does not count them.
    #[serde(default, with = "changed_lines")]
    pub lines: Option<(u32, u32)>,
}

/// A workspace branch's latest CI run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiSummary {
    pub status: Status,
    /// How it ended, when it is [`Status::Idle`].
    #[serde(default)]
    pub end: CiEnd,
    /// What the Mac's CI panel says about it, such as „2 of 5 jobs failed“.
    pub text: String,
}

/// How a CI run or job that is [`Status::Idle`] ended; a Mac that does not send it means success.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiEnd {
    #[default]
    #[serde(alias = "Success")]
    Success,
    /// Someone stopped it.
    #[serde(alias = "Cancelled")]
    Cancelled,
    /// It did not run, as its condition was false.
    #[serde(alias = "Skipped")]
    Skipped,
    /// It ended without a verdict.
    #[serde(alias = "Neutral")]
    Neutral,
}

/// An agent a workspace offers for a new thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentOffer {
    /// The id a `NewThread` command names, such as `claude`, `opencode` or `antigravity-acp`.
    pub id: String,
    /// The name the Mac shows.
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[serde(alias = "Terminal")]
    Terminal,
    #[serde(alias = "Agent")]
    Agent,
    /// A Software Factory order.
    #[serde(alias = "Order")]
    Order,
}

impl Kind {
    /// Every kind, in the order the app lists them.
    pub const ALL: [Kind; 3] = [Kind::Agent, Kind::Terminal, Kind::Order];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// It works: a command runs, an agent answers, an order is being done.
    #[serde(alias = "Running")]
    Running,
    /// It waits for the user, such as an agent asking for approval.
    #[serde(alias = "Waiting")]
    Waiting,
    /// Nothing runs.
    #[default]
    #[serde(alias = "Idle")]
    Idle,
    #[serde(alias = "Failed")]
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// What the Mac knows it by.
    pub id: String,
    pub workspace: String,
    pub kind: Kind,
    pub title: String,
    /// One line about it: a terminal's command, an agent's last step, an order's stage.
    pub detail: String,
    #[serde(deserialize_with = "lenient::or_default")]
    pub status: Status,
    /// The agent's id for an agent thread or order, such as `claude` or `codex`; for a terminal the executable of the
    /// agent in front, which only a server names.
    pub agent: Option<String>,
    /// How often the agent session has finished since the Mac opened it, counted only once its turn, subagents and
    /// background work rested long enough (E285); the iPhone tells the user it is done when this grows.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub finished: u64,
    /// The id of an agent thread's conversation, which stays when the session behind it, and with it [`Self::id`],
    /// changes; the iPhone follows an open thread by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// The id of the iPhone's command that opened the session, for as long as [`Born`] keeps it; the iPhone's row for
    /// the thread it asked for gives way to the session that names its command (E417).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The server's id of the tab, for an agent or terminal tab its server keeps (docs/phase-30.md, E442); it stays
    /// while the session behind the tab changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
}

impl Session {
    /// The agent that works in it; a terminal whose sender names none is known by the command it runs.
    pub fn agent_at_work(&self) -> Option<&str> {
        if self.agent.is_some() || self.kind != Kind::Terminal {
            return self.agent.as_deref();
        }
        // An idle terminal's detail is its folder, which may be called like an agent.
        if self.status != Status::Running {
            return None;
        }
        let program = self.detail.split_whitespace().next()?.rsplit('/').next()?;
        agent_colour(program).map(|_| program)
    }

    /// The command that runs in a terminal, `None` for an agent and while the shell waits.
    pub fn running_command(&self) -> Option<&str> {
        // A server without a client lists a waiting shell as running and gives its name.
        const SHELLS: [&str; 13] = [
            "zsh", "bash", "fish", "sh", "dash", "ksh", "mksh", "tcsh", "csh", "nu", "elvish", "xonsh", "pwsh",
        ];
        let command = self.detail.trim();
        let runs = self.kind == Kind::Terminal && self.status == Status::Running && self.agent_at_work().is_none();
        (runs && !command.is_empty() && !SHELLS.contains(&command)).then_some(command)
    }
}

fn is_zero(count: &u64) -> bool {
    *count == 0
}

/// Where the app reads the workspaces and sessions from.
pub trait Source {
    /// Every workspace, those of one Mac together.
    fn workspaces(&self) -> Vec<Workspace>;
    fn sessions(&self, workspace: &str) -> Vec<Session>;
}

/// The sessions of `sessions` grouped by kind in the order of [`Kind::ALL`], leaving out kinds without one.
pub fn sections(sessions: &[Session]) -> Vec<(Kind, Vec<Session>)> {
    Kind::ALL
        .into_iter()
        .map(|kind| {
            (
                kind,
                sessions.iter().filter(|s| s.kind == kind).cloned().collect::<Vec<_>>(),
            )
        })
        .filter(|(_, sessions)| !sessions.is_empty())
        .collect()
}

/// The workspaces of `workspaces` grouped by the Mac they are open on, in the order the Macs first appear.
pub fn macs(workspaces: &[Workspace]) -> Vec<(String, Vec<Workspace>)> {
    let mut out: Vec<(String, Vec<Workspace>)> = Vec::new();
    for workspace in workspaces {
        match out.iter_mut().find(|(mac, _)| *mac == workspace.mac) {
            Some((_, group)) => group.push(workspace.clone()),
            None => out.push((workspace.mac.clone(), vec![workspace.clone()])),
        }
    }
    out
}

/// The colours of the left, top, right and bottom point of agent `id`'s star, for Google's agents, which the Mac's
/// tabs show in Google's four colours.
pub fn agent_four_colours(id: &str) -> Option<[(u8, u8, u8); 4]> {
    matches!(id, "gemini" | "antigravity-acp" | "agy").then_some([
        (0xFB, 0xBC, 0x04),
        (0xEA, 0x43, 0x35),
        (0x42, 0x85, 0xF4),
        (0x34, 0xA8, 0x53),
    ])
}

/// The colour of agent `id` as red, green and blue, matching its tabs on the Mac.
pub fn agent_colour(id: &str) -> Option<(u8, u8, u8)> {
    match id {
        "claude" | "claude-acp" => Some((0xD9, 0x77, 0x57)),
        "codex" | "codex-acp" => Some((0x1F, 0x6F, 0xEB)),
        "opencode" => Some((0x3A, 0x3A, 0x3C)),
        "gemini" | "antigravity-acp" | "agy" => Some((0x42, 0x85, 0xF4)),
        _ => None,
    }
}

/// How many sessions of `sessions` wait for the user.
pub fn waiting(sessions: &[Session]) -> usize {
    sessions.iter().filter(|s| s.status == Status::Waiting).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_names_the_agent_in_front_or_the_one_its_command_starts() {
        let mut terminal = session("t", Kind::Terminal, Status::Running);
        for (detail, agent) in [
            ("claude --resume", Some("claude")),
            ("/opt/bin/codex", Some("codex")),
            ("vim claude", None),
            ("", None),
        ] {
            terminal.detail = detail.into();
            assert_eq!(terminal.agent_at_work(), agent, "{detail}");
        }
        (terminal.detail, terminal.status) = ("~/Repos/claude".into(), Status::Idle);
        assert_eq!(terminal.agent_at_work(), None, "a folder is no command");
        terminal.agent = Some("claude".into());
        assert_eq!(
            terminal.agent_at_work(),
            Some("claude"),
            "while it waits, without a detail"
        );
    }

    #[test]
    fn a_terminal_names_its_running_command_but_no_agent_shell_or_folder() {
        let mut terminal = session("t", Kind::Terminal, Status::Running);
        for (detail, status, command) in [
            ("cargo test", Status::Running, Some("cargo test")),
            ("zsh script.sh", Status::Running, Some("zsh script.sh")),
            ("zsh", Status::Running, None),
            ("claude --resume", Status::Running, None),
            ("~/Repos/app", Status::Idle, None),
            ("", Status::Running, None),
        ] {
            (terminal.detail, terminal.status) = (detail.into(), status);
            assert_eq!(terminal.running_command(), command, "{detail}");
        }
    }

    #[test]
    fn a_workspace_from_a_mac_without_agents_offers_none() {
        let old = r#"{"id":"a-1","name":"app","path":"~/app","mac":"Mac","remote":null}"#;
        let workspace: Workspace = serde_json::from_str(old).unwrap();
        assert!(workspace.agents.is_empty());
    }

    fn session(id: &str, kind: Kind, status: Status) -> Session {
        Session {
            id: id.into(),
            workspace: "w".into(),
            kind,
            title: id.into(),
            detail: String::new(),
            status,
            agent: None,
            finished: 0,
            thread: None,
            command: None,
            tab: None,
        }
    }

    #[test]
    fn sections_follow_the_kinds_order_and_skip_empty_ones() {
        let sessions = [
            session("a", Kind::Agent, Status::Running),
            session("t", Kind::Terminal, Status::Idle),
            session("t2", Kind::Terminal, Status::Waiting),
        ];
        let sections = sections(&sessions);
        let kinds: Vec<Kind> = sections.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, [Kind::Agent, Kind::Terminal]);
        assert_eq!(sections[1].1.len(), 2);
        assert_eq!(waiting(&sessions), 1);
    }

    #[test]
    fn workspaces_group_by_mac_in_their_order() {
        let groups = macs(&Demo.workspaces());
        let names: Vec<&str> = groups.iter().map(|(mac, _)| mac.as_str()).collect();
        assert_eq!(names, ["MacBook Pro", "Mac Studio"]);
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(agent_colour("claude"), Some((0xD9, 0x77, 0x57)));
        assert_eq!(agent_colour("unknown"), None);
        assert!(agent_four_colours("antigravity-acp").is_some());
        assert!(agent_four_colours("claude").is_none());
    }

    #[test]
    fn the_demo_has_a_workspace_with_every_kind_of_session() {
        let demo = Demo;
        let workspaces = demo.workspaces();
        assert!(!workspaces.is_empty());
        let every = workspaces
            .iter()
            .any(|w| sections(&demo.sessions(&w.id)).len() == Kind::ALL.len());
        assert!(every);
        assert!(demo.sessions("missing").is_empty());
    }
}
