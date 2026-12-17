//! The calls a client makes about the server's agent and terminal tabs, typed (docs/phase-30.md, E436–E439): list,
//! open, start again, close, rename, move and register; [`ide_wire::Event::TabsChanged`] tells a client the tabs of a
//! workspace changed. A server older than [`TABS_PROTOCOL`] knows none of them, which [`Client::keeps_tabs`] tells.

use std::time::Duration;

use ide_session::PortableLaunch;
use ide_wire::{Call, KnownTab, NewTab, Opening, Reply, TABS_PROTOCOL, TabEntry, TabList, TerminalSpec};

use super::session::outcome_of;
use super::{AskError, Client, SessionOutcome};

/// What a client asks [`Client::open_tab`] to open.
#[derive(Debug, Clone)]
pub enum TabOpening<'a> {
    /// A session of `agent`, from the client's launch, or as the server starts one when `None`.
    Agent {
        agent: &'a str,
        launch: Option<&'a PortableLaunch>,
    },
    /// A terminal as `spec` says, the server's login shell in the workspace's folder when `None`.
    Terminal { spec: Option<TerminalSpec> },
}

/// What became of [`Client::rename_tab`] or [`Client::move_tab`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabChange {
    Done,
    /// The workspace's tabs moved past the revision the client named and are at this one; the client reads them again
    /// and repeats.
    Stale(u64),
}

impl Client {
    /// Whether the server keeps the agent and terminal tabs and takes the calls of this module.
    pub fn keeps_tabs(&self) -> bool {
        self.speaks(TABS_PROTOCOL)
    }

    /// The tabs of workspace `workspace`, of every workspace of the list when `None`.
    pub fn tabs(&self, workspace: Option<&str>, wait: Duration) -> Result<Vec<TabList>, AskError> {
        let call = Call::Tabs {
            workspace: workspace.map(str::to_owned),
        };
        match self.ask(call, wait)? {
            Reply::Tabs(lists) => Ok(lists),
            other => Err(unexpected(&other)),
        }
    }

    /// Opens a tab in workspace `workspace` running `opening` at place `at` among its tabs, the end when `None`, under
    /// the client's `key`, made before the first try: asking again with the same key opens no second tab (E437). In
    /// an untrusted folder the tab is opened and nothing runs ([`TabEntry::runs`]).
    pub fn open_tab(
        &self,
        key: &str,
        workspace: &str,
        opening: TabOpening<'_>,
        title: Option<&str>,
        at: Option<usize>,
        wait: Duration,
    ) -> SessionOutcome<TabEntry> {
        let opening = match opening {
            TabOpening::Agent { agent, launch } => Opening::Agent {
                agent: agent.to_owned(),
                launch: match launch.map(serde_json::to_string).transpose() {
                    Ok(launch) => launch,
                    Err(error) => return SessionOutcome::Refused(error.to_string()),
                },
            },
            TabOpening::Terminal { spec } => Opening::Terminal { spec },
        };
        let call = Call::OpenTab(NewTab {
            key: key.to_owned(),
            workspace: workspace.to_owned(),
            opening,
            title: title.map(str::to_owned),
            at,
        });
        tab_outcome(self.ask(call, wait))
    }

    /// Starts tab `tab` where nothing runs in it, as after a restart of the server or once its folder is trusted, under
    /// the client's `key`; an agent resumes its conversation, from `launch` when the client gives one.
    pub fn start_tab(
        &self,
        key: &str,
        tab: &str,
        launch: Option<&PortableLaunch>,
        wait: Duration,
    ) -> SessionOutcome<TabEntry> {
        let launch = match launch.map(serde_json::to_string).transpose() {
            Ok(launch) => launch,
            Err(error) => return SessionOutcome::Refused(error.to_string()),
        };
        let call = Call::StartTab {
            key: key.to_owned(),
            tab: tab.to_owned(),
            launch,
        };
        tab_outcome(self.ask(call, wait))
    }

    /// Closes tab `tab` on every device and ends what runs in it (E438); one that is gone already counts as closed, so
    /// the call may be repeated.
    pub fn close_tab(&self, tab: &str, wait: Duration) -> Result<(), AskError> {
        match self.ask(Call::CloseTab { tab: tab.to_owned() }, wait)? {
            Reply::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    /// Names tab `tab` anew, as long as its workspace's tabs are still at `revision`.
    pub fn rename_tab(&self, tab: &str, title: &str, revision: u64, wait: Duration) -> Result<TabChange, AskError> {
        let call = Call::RenameTab {
            tab: tab.to_owned(),
            title: title.to_owned(),
            revision,
        };
        change_of(self.ask(call, wait)?)
    }

    /// Puts tab `tab` at place `to` among its workspace's tabs, as long as they are still at `revision`.
    pub fn move_tab(&self, tab: &str, to: usize, revision: u64, wait: Duration) -> Result<TabChange, AskError> {
        let call = Call::MoveTab {
            tab: tab.to_owned(),
            to,
            revision,
        };
        change_of(self.ask(call, wait)?)
    }

    /// Puts a tab the client opened without the server on the list, or gives the one the server has of the same
    /// session, terminal or conversation, so repeating it adds none (R162).
    pub fn register_tab(&self, known: &KnownTab, wait: Duration) -> Result<TabEntry, AskError> {
        match self.ask(Call::RegisterTab(known.clone()), wait)? {
            Reply::Tab(entry) => Ok(entry),
            other => Err(unexpected(&other)),
        }
    }
}

fn unexpected(reply: &Reply) -> AskError {
    AskError::Unreadable(format!("an answer the call does not take: {reply:?}"))
}

fn change_of(reply: Reply) -> Result<TabChange, AskError> {
    match reply {
        Reply::Done => Ok(TabChange::Done),
        Reply::Stale(revision) => Ok(TabChange::Stale(revision)),
        other => Err(unexpected(&other)),
    }
}

/// What the server's answer `asked` to opening or starting a tab says.
fn tab_outcome(asked: Result<Reply, AskError>) -> SessionOutcome<TabEntry> {
    match asked {
        Ok(Reply::Tab(entry)) => SessionOutcome::Answered(entry),
        asked => outcome_of(asked),
    }
}
