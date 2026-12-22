//! The thread screen follows its thread when the snapshot lists it under another session id (E404), and the server
//! tab behind it: stopped, locked in an untrusted folder, or closed elsewhere (docs/phase-30.md, E442).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::time::Instant;

use ide_companion::{Session, Source, Status, ThreadCopy};
use objc2::{DefinedClass, MainThreadOnly};
use splat_i18n::t;

use super::ThreadController;
use crate::appearance::lowercase_first;
use crate::pending::PATIENCE;
use crate::tab_state::{self, Standing};

/// What the snapshots say of a thread's session.
#[derive(Default)]
pub(super) struct Listing {
    /// The session as the snapshot last listed it, with the ids of its workspace's sessions then.
    seen: RefCell<Option<(Session, HashSet<String>)>>,
    /// How the server tab behind it stands, and whether it was closed elsewhere.
    standing: Cell<Standing>,
    pub(super) closed: Cell<bool>,
    /// When the thread was opened while the iPhone's command still starts it, so it does not show as stopped.
    starting: Cell<Option<Instant>>,
}

impl ThreadController {
    /// Takes in the snapshots as `source` has them now: notes the thread's session while it is listed, and moves to the
    /// session that takes its place once it is not.
    pub(crate) fn snapshot_changed(&self, source: &dyn Source) {
        if self.ivars().demo {
            return;
        }
        let session = self.session();
        let seen = self.ivars().listing.seen.borrow().clone();
        let workspace = seen.as_ref().map(|(last, _)| last.workspace.clone()).or_else(|| {
            (source.workspaces().into_iter())
                .find(|workspace| source.sessions(&workspace.id).iter().any(|s| s.id == session))
                .map(|workspace| workspace.id)
        });
        let Some(workspace) = workspace else { return };
        // A server that does not answer leaves its workspace out, which closes none of its tabs.
        let Some(runs) = (source.workspaces().into_iter())
            .find(|shown| shown.id == workspace)
            .map(|shown| shown.runs())
        else {
            return;
        };
        let now = source.sessions(&workspace);
        let ids = || now.iter().map(|s| s.id.clone()).collect::<HashSet<_>>();
        if let Some(listed) = now.iter().find(|s| s.id == session) {
            self.listed(listed, ids(), runs);
            return;
        }
        let Some((last, before)) = seen else { return };
        if ide_companion::followed_thread::closed(&last, &now) {
            if !self.ivars().listing.closed.replace(true) {
                eprintln!("companion: the tab of thread {session} was closed");
                self.redraw();
            }
            return;
        }
        let waits = (self.ivars().rows.borrow().iter()).any(|row| matches!(row, crate::feed::Row::Prompt { .. }));
        let Some(next) = ide_companion::followed_thread::successor(&last, &before, &now, waits) else {
            return;
        };
        let listed = now.iter().find(|s| s.id == next).cloned();
        *self.ivars().listing.seen.borrow_mut() = None;
        if let Some(listed) = &listed {
            self.listed(listed, ids(), runs);
        }
        self.rebind(&next);
    }

    /// The thread's session as its workspace lists it, with the ids of the workspace's sessions, in a workspace that
    /// `runs` new work or not.
    pub(crate) fn listed(&self, listed: &Session, ids: HashSet<String>, runs: bool) {
        *self.ivars().listing.seen.borrow_mut() = Some((listed.clone(), ids));
        let standing = match tab_state::of(listed, runs) {
            Standing::Stopped if (self.ivars().listing.starting.get()).is_some_and(|at| at.elapsed() < PATIENCE) => {
                Standing::Runs
            }
            standing => {
                self.ivars().listing.starting.set(None);
                standing
            }
        };
        let closed = self.ivars().listing.closed.replace(false);
        if self.ivars().listing.standing.replace(standing) != standing || closed {
            self.redraw();
        }
    }

    /// The iPhone's command that opens the thread was not answered yet: until it is, or its patience ran out, the
    /// thread starts rather than stands stopped.
    pub(crate) fn starting(&self) {
        self.ivars().listing.starting.set(Some(Instant::now()));
        if self.ivars().listing.standing.replace(Standing::Runs) != Standing::Runs {
            self.redraw();
        }
    }

    /// The thread's session as the snapshot last listed it.
    pub(super) fn listed_now(&self) -> Option<Session> {
        let seen = self.ivars().listing.seen.borrow();
        seen.as_ref().map(|(listed, _)| listed.clone())
    }

    /// The server tab behind the thread, as the snapshot last listed it.
    pub(super) fn tab(&self) -> Option<String> {
        self.listed_now().and_then(|listed| listed.tab)
    }

    /// Whether a prompt can go: the tab was not closed elsewhere and its folder lets it start.
    pub(super) fn takes_prompts(&self) -> bool {
        !self.ivars().listing.closed.get() && self.ivars().listing.standing.get() != Standing::Locked
    }

    /// How the server tab stands in a word for the subtitle, where that says more than the thread's `status`.
    pub(super) fn tab_word(&self, status: Option<Status>) -> Option<String> {
        if self.ivars().listing.closed.get() {
            return Some(t("geschlossen").to_owned());
        }
        let rests = status.is_none_or(|status| matches!(status, Status::Idle | Status::Failed));
        match self.ivars().listing.standing.get() {
            Standing::Locked => Some(t("Ordner nicht vertraut").to_owned()),
            Standing::Stopped if rests => Some(lowercase_first(t("Gestoppt"))),
            _ => None,
        }
    }

    /// What the table shows behind an empty thread of a server tab that does not run, if it is one: the symbol, the
    /// text and the line under it.
    pub(super) fn tab_empty(&self) -> Option<(&'static str, &'static str, String)> {
        if self.ivars().listing.closed.get() {
            let gone = t("Die Sitzung gibt es auf dem Server nicht mehr.");
            return Some(("xmark.circle", gone, String::new()));
        }
        match self.ivars().listing.standing.get() {
            Standing::Runs => None,
            Standing::Stopped => Some((
                "pause.circle",
                t("Gestoppt"),
                t("Eine Nachricht setzt die Sitzung fort.").to_owned(),
            )),
            Standing::Locked => {
                let seen = self.ivars().listing.seen.borrow();
                let listed = seen.as_ref().and_then(|(listed, _)| listed.agent.as_deref());
                let agent = listed.map_or_else(|| t("Agent").to_owned(), crate::appearance::agent_name);
                let why = splat_i18n::tf("{} startet nur in einem vertrauten Arbeitsbereich.", &[&agent]);
                Some(("lock", t("Ordner nicht vertraut"), why))
            }
        }
    }

    /// Shows the thread of session `next` from now on, which is this thread under the id its server gives it now.
    fn rebind(&self, next: &str) {
        eprintln!("companion: the thread {} is now {next}", self.session());
        let old = self.ivars().session.replace(next.to_owned());
        let mtm = self.mtm();
        // The prompts that wait for the old id go to the new one, and their rows stay (C10).
        crate::outbox::send::rebind(mtm, &old, next);
        crate::voice::rebind_dictation(mtm, &old, next);
        self.restore_outbox();
        if self.ivars().appeared.get().is_some() && self.viewIfLoaded().is_some_and(|v| v.window().is_some()) {
            crate::app::shown(mtm, &old, false);
            crate::app::shown(mtm, next, true);
        }
        let changes = crate::changes::item(self, next, false);
        self.navigationItem().setRightBarButtonItem(Some(&changes));
        // A read under way belongs to the old session; its tag no longer counts, so its answer is dropped (E417).
        self.ivars().reads.borrow_mut().rebound();
        *self.ivars().copy.borrow_mut() = ThreadCopy::default();
        self.load();
    }
}
