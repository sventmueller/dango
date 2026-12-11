//! What the activity view lists of the agent tabs: each session with its subagents and background work, which the
//! toolbar shows, and the session's own lists, which the buttons in an agent tab and `/tasks` open.

use std::rc::Rc;
use std::time::SystemTime;

use ide_thread::{BackgroundKind, Status, TaskStatus};
use ide_ui_activity::model::{Action, Line, Section, Tint};
use objc2_app_kit::NSView;
use splat_i18n::t;

use crate::AgentKey;
use crate::stop::Stop;
use crate::tab::AgentTab;
use crate::work::Part;

mod session;

/// Opens the list of `part` of the session in tab `key` below `anchor`.
pub(crate) fn show(tabs: &Rc<crate::State>, key: AgentKey, part: Part, anchor: &NSView) {
    let on = On {
        tabs: Rc::downgrade(tabs),
        key,
    };
    let sections = move || {
        vec![Section::new(
            part.heading(),
            session_lines(&on, part, SystemTime::now()),
        )]
    };
    ide_ui_activity::show_list(key.get(), Rc::new(sections), anchor);
}

/// Tells the activity view that the session in tab `key` changed.
pub(crate) fn changed(key: AgentKey) {
    ide_ui_activity::list_changed(key.get());
}

/// What the activity view lists of `tabs`: each session with what of its subagents and background work runs.
pub fn activity_section(tabs: &[Rc<AgentTab>], now: SystemTime) -> Section {
    let lines = tabs.iter().flat_map(|tab| agent_lines(tab, now, false)).collect();
    Section::new(t("Agenten"), lines)
}

/// How many things run in `tabs`: busy sessions, running subagents and background work.
pub fn activity_count(tabs: &[Rc<AgentTab>]) -> usize {
    tabs.iter()
        .map(|tab| {
            let thread = tab.view_snapshot();
            usize::from(thread.busy())
                + thread
                    .subagents()
                    .iter()
                    .filter(|s| s.status == TaskStatus::Running)
                    .count()
                + thread
                    .background()
                    .iter()
                    .filter(|b| !b.status.is_final() && !b.ambient && b.kind != BackgroundKind::Subagent)
                    .count()
        })
        .sum()
}

/// How a session stands; compacting outside a turn is work too (E286).
fn session_status(status: Status, busy: bool) -> &'static str {
    match status {
        Status::Idle if busy => t("Arbeitet"),
        Status::Idle => t("Bereit"),
        Status::Running => t("Arbeitet"),
        Status::RequiresAction => t("Wartet auf dich"),
    }
}

/// How a task stands.
fn task_status(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => t("Wartet"),
        TaskStatus::Running => t("Läuft"),
        TaskStatus::Paused => t("Pausiert"),
        TaskStatus::Completed => t("Fertig"),
        TaskStatus::Failed => t("Fehlgeschlagen"),
        TaskStatus::Stopped => t("Gestoppt"),
    }
}

fn background_symbol(kind: &BackgroundKind) -> &'static str {
    match kind {
        BackgroundKind::Shell => "terminal",
        BackgroundKind::Monitor => "eye",
        BackgroundKind::Subagent => "person.2",
        BackgroundKind::Workflow => "flowchart",
        BackgroundKind::Other(_) => "gearshape.2",
    }
}

/// The lines of the session in `tab`: the session, its subagents, the running or all of them, and its background work
/// that runs.
fn agent_lines(tab: &AgentTab, now: SystemTime, all_subagents: bool) -> Vec<Line> {
    let thread = tab.view_snapshot();
    let key = On {
        tabs: tab.agents.clone(),
        key: tab.key,
    };
    let tint = match thread.status() {
        Status::Running => Tint::Accent,
        Status::Idle if thread.busy() => Tint::Accent,
        Status::RequiresAction => Tint::Orange,
        Status::Idle => Tint::Tertiary,
    };
    let mut line = Line::new(
        "sparkle",
        tint,
        tab.title(),
        session_status(thread.status(), thread.busy()),
    )
    .button(
        t("Zeigen"),
        Action::new(format!("show-tab:{}", key.key.get()), {
            let on = key.clone();
            move || on.tab(AgentTab::select)
        }),
    );
    if thread.status() != Status::Idle {
        let on = key.clone();
        line = line.button(
            t("Stopp"),
            Action::new(format!("stop-turn:{}", key.key.get()), move || {
                on.tab(|tab| tab.stop_turn(Stop::Activity));
            }),
        );
    }
    let mut lines = vec![line];
    lines.extend(
        thread
            .subagents()
            .iter()
            .filter(|sub| all_subagents || sub.status == TaskStatus::Running)
            .map(|sub| session::subagent_line(&key, sub, now, true)),
    );
    let background = thread
        .background()
        .iter()
        .filter(|b| !b.status.is_final() && Part::All.holds(&b.kind));
    lines.extend(background.map(|item| session::background_line(&key, item, now, true)));
    lines
}

/// The lines of `part` of the session in tab `key`.
fn session_lines(key: &On, part: Part, now: SystemTime) -> Vec<Line> {
    let Some(tab) = key.open() else {
        return Vec::new();
    };
    match part {
        Part::All => agent_lines(&tab, now, true),
        Part::Subagents | Part::Background => session::lines(key, &tab.view_snapshot(), part, now),
    }
}

/// The tab with `key` among those `tabs` holds, for what acts on it later.
#[derive(Clone)]
struct On {
    tabs: std::rc::Weak<crate::State>,
    key: AgentKey,
}

impl On {
    /// The tab, if it is still open.
    fn open(&self) -> Option<Rc<AgentTab>> {
        self.tabs.upgrade()?.tab(self.key)
    }

    /// Does `act` to the tab, if it is still open.
    fn tab(&self, act: impl FnOnce(&AgentTab)) {
        if let Some(tab) = self.open() {
            act(&tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BackgroundKind, TaskStatus, background_symbol, task_status};

    #[test]
    fn every_task_status_has_words_of_its_own() {
        let all = [
            TaskStatus::Pending,
            TaskStatus::Running,
            TaskStatus::Paused,
            TaskStatus::Completed,
            TaskStatus::Failed,
            TaskStatus::Stopped,
        ];
        let words: std::collections::BTreeSet<&str> = all.into_iter().map(task_status).collect();
        assert_eq!(words.len(), all.len());
        assert_eq!(task_status(TaskStatus::Failed), "Fehlgeschlagen");
    }

    #[test]
    fn every_kind_of_background_work_has_a_symbol_of_its_own() {
        let kinds = [
            BackgroundKind::Shell,
            BackgroundKind::Monitor,
            BackgroundKind::Subagent,
            BackgroundKind::Workflow,
            BackgroundKind::Other("cron".into()),
        ];
        let symbols: std::collections::BTreeSet<&str> = kinds.iter().map(background_symbol).collect();
        assert_eq!(symbols.len(), kinds.len());
        assert_eq!(
            background_symbol(&BackgroundKind::Other("anything".into())),
            "gearshape.2"
        );
    }
}
