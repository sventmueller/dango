//! What the snapshots say of the open thread: the session it is listed under, which its server may rename (E404), and
//! the server tab behind it: stopped, locked in an untrusted folder, or closed elsewhere (docs/phase-30.md, E442).

use std::collections::HashSet;
use std::time::Instant;

use ide_companion::{Session, Source, Status, followed_thread};
use splat_i18n::{t, tf};

use super::reading::Blank;
use crate::pending::PATIENCE;
use crate::tab_state::{self, Standing};
use crate::words::{agent_name, lowercase_first};

/// What a snapshot means for the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    Nothing,
    Redraw,
    /// The tab was closed elsewhere.
    Closed,
    /// The thread goes on under this session.
    Follow(String),
}

#[derive(Debug, Default)]
pub(crate) struct Listing {
    /// The session as the snapshot last listed it, with the ids of its workspace's sessions then.
    seen: Option<(Session, HashSet<String>)>,
    standing: Standing,
    closed: bool,
    /// When the thread was opened while the iPhone's command still starts it, so it does not show as stopped.
    starting: Option<Instant>,
}

impl Listing {
    /// Takes in the snapshots as `source` has them at `now` for the thread of `session`, while a prompt from this
    /// screen still `waits` to show in it or not.
    pub(crate) fn changed(&mut self, session: &str, source: &dyn Source, waits: bool, now: Instant) -> Change {
        let workspaces = source.workspaces();
        let workspace = match &self.seen {
            Some((last, _)) => workspaces.iter().find(|shown| shown.id == last.workspace),
            None => (workspaces.iter()).find(|shown| source.sessions(&shown.id).iter().any(|s| s.id == session)),
        };
        // A server that does not answer leaves its workspace out, which closes none of its tabs.
        let Some(workspace) = workspace else {
            return Change::Nothing;
        };
        let runs = workspace.runs();
        let listed = source.sessions(&workspace.id);
        let ids = || listed.iter().map(|s| s.id.clone()).collect::<HashSet<_>>();
        if let Some(own) = listed.iter().find(|s| s.id == session) {
            return if self.listed(own, ids(), runs, now) {
                Change::Redraw
            } else {
                Change::Nothing
            };
        }
        let Some((last, before)) = &self.seen else {
            return Change::Nothing;
        };
        if followed_thread::closed(last, &listed) {
            return if std::mem::replace(&mut self.closed, true) {
                Change::Nothing
            } else {
                Change::Closed
            };
        }
        let Some(next) = followed_thread::successor(last, before, &listed, waits) else {
            return Change::Nothing;
        };
        self.seen = None;
        if let Some(own) = listed.iter().find(|s| s.id == next) {
            self.listed(own, ids(), runs, now);
        }
        Change::Follow(next)
    }

    /// Notes the thread's session as its workspace lists it at `now`, with the ids of the workspace's sessions, in a
    /// workspace that `runs` new work or not; whether that changes how its tab stands.
    pub(crate) fn listed(&mut self, listed: &Session, ids: HashSet<String>, runs: bool, now: Instant) -> bool {
        self.seen = Some((listed.clone(), ids));
        let starts = (self.starting).is_some_and(|at| now.saturating_duration_since(at) < PATIENCE);
        let standing = match tab_state::of(listed, runs) {
            Standing::Stopped if starts => Standing::Runs,
            standing => {
                self.starting = None;
                standing
            }
        };
        let closed = std::mem::replace(&mut self.closed, false);
        std::mem::replace(&mut self.standing, standing) != standing || closed
    }

    /// The iPhone's command that opens the thread was not answered yet at `now`: until it is, or its patience ran out,
    /// the thread starts rather than stands stopped. Whether that changes how its tab stands.
    pub(crate) fn starting(&mut self, now: Instant) -> bool {
        self.starting = Some(now);
        std::mem::replace(&mut self.standing, Standing::Runs) != Standing::Runs
    }

    /// The thread's session as the snapshot last listed it.
    pub(crate) fn last(&self) -> Option<&Session> {
        self.seen.as_ref().map(|(listed, _)| listed)
    }

    /// The server tab behind the thread, as the snapshot last listed it.
    pub(crate) fn tab(&self) -> Option<&str> {
        self.last()?.tab.as_deref()
    }

    pub(crate) fn closed(&self) -> bool {
        self.closed
    }

    /// Whether a prompt can go: the tab was not closed elsewhere and its folder lets it start.
    pub(crate) fn takes_prompts(&self) -> bool {
        !self.closed && self.standing != Standing::Locked
    }

    /// How the server tab stands in a word for the subtitle, where that says more than the thread's `status`.
    pub(crate) fn word(&self, status: Option<Status>) -> Option<String> {
        if self.closed {
            return Some(t("geschlossen").to_owned());
        }
        let rests = status.is_none_or(|status| matches!(status, Status::Idle | Status::Failed));
        match self.standing {
            Standing::Locked => Some(t("Ordner nicht vertraut").to_owned()),
            Standing::Stopped if rests => Some(lowercase_first(t("Gestoppt"))),
            Standing::Stopped | Standing::Runs => None,
        }
    }

    /// What shows in place of an empty thread of a server tab that does not run, if it is one.
    pub(crate) fn blank(&self) -> Option<Blank> {
        if self.closed {
            return Some(Blank {
                symbol: "xmark.circle",
                text: t("Die Sitzung gibt es auf dem Server nicht mehr."),
                more: String::new(),
            });
        }
        match self.standing {
            Standing::Runs => None,
            Standing::Stopped => Some(Blank {
                symbol: "pause.circle",
                text: t("Gestoppt"),
                more: t("Eine Nachricht setzt die Sitzung fort.").to_owned(),
            }),
            Standing::Locked => {
                let agent = self.last().and_then(|listed| listed.agent.as_deref());
                let agent = agent.map_or_else(|| t("Agent").to_owned(), agent_name);
                Some(Blank {
                    symbol: "lock",
                    text: t("Ordner nicht vertraut"),
                    more: tf("{} startet nur in einem vertrauten Arbeitsbereich.", &[&agent]),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests;
