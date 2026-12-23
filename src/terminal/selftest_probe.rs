//! The self-test's hooks of `terminal/mod.rs`.

pub(crate) use super::state::selftest_probe::*;
use super::*;
use ide_ui_common::workspace_host::AgentStatus;

pub(crate) fn tab_of_view(id: u64) -> Option<TabId> {
    crate::context::app().terminals().tab_of(id)
}

pub(crate) fn dev_server_banner(id: u64) -> Option<Retained<dev_server::DevServerBanner>> {
    crate::context::app().terminals().banner_of(id)
}

/// What the dev server banner above the terminal view `id` says while it shows.
pub(crate) fn dev_server_banner_says(id: u64) -> Option<String> {
    dev_server_banner(id)?.shown()
}

/// The answers the terminals' programs got about their notifications, by view.
#[derive(Default)]
pub(super) struct Answers(std::cell::RefCell<Vec<(u64, String)>>);

impl Answers {
    pub(super) fn note(&self, view: u64, reply: &str) {
        self.0.borrow_mut().push((view, reply.to_string()));
    }

    fn of(&self, view: u64) -> Vec<String> {
        let answers = self.0.borrow();
        let of_view = answers.iter().filter(|(of, _)| *of == view);
        of_view.map(|(_, reply)| reply.clone()).collect()
    }
}

/// What the tab of a terminal shows of its program's bell, notifications and progress.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Signals {
    /// Whether the app keeps the red dot for the tab, after a bell or a notification the user has not seen.
    pub(crate) waits: bool,
    pub(crate) red_dot: bool,
    /// The progress the program reported last, until it ended.
    pub(crate) progress: Option<ide_terminal::event::Progress>,
    /// The ring the tab shows beside its title.
    pub(crate) ring: Option<Ring>,
}

/// What the tab of the terminal view `id` shows of its program's signals.
pub(crate) fn signals_of_view(id: u64) -> Option<Signals> {
    let cx = crate::context::app();
    let terminals = cx.terminals();
    let (waits, progress) = terminals.signals_of(id)?;
    let tab = terminals.tab_of(id)?;
    let controller = cx.windows().get(find(id)?.window_id().get())?;
    let red_dot = crate::probe::tab_status(&controller, tab) == Some(AgentStatus::Waiting);
    Some(Signals {
        waits,
        red_dot,
        progress,
        ring: crate::probe::tab_ring(&controller, tab),
    })
}

/// The notifications the terminals' programs asked for while out of sight, oldest first.
pub(crate) fn heard_notifications() -> Vec<Heard> {
    crate::context::app().terminals().heard()
}

/// What the app answered the program of the terminal view `id` about its notifications of OSC 99, in order.
pub(crate) fn notification_answers(cx: &crate::context::AppContext, id: u64) -> Vec<String> {
    cx.terminals().answers().of(id)
}

/// How many notifications the app posted since it started, or would have where posting is not allowed (R12).
pub(crate) fn notifications_posted() -> usize {
    ide_ui_common::notify::posted()
}

/// The progress bar the Dock icon shows.
pub(crate) fn dock_progress() -> Option<Ring> {
    let mtm = objc2::MainThreadMarker::new()?;
    crate::context::app().terminals().dock_ring(mtm)
}
