//! The tabs beside the conversation: how each is known, opens and comes back with the window.

use ide_central::wire::{Call, Drafts};
use ide_core::explain::Explained;
use ide_ui_common::workspace_host::{Notices, TabKind, Tabs, Workspace, WorkspaceId};
use objc2::rc::Retained;
use splat_i18n::t;

use crate::draft::{self, DraftView};
use crate::host::{ask, host};
use crate::overview::OverviewView;
use crate::plans::PlansView;

const TASKS: &str = "central-tasks";
const PLANS: &str = "central-plans";

/// Whether `key` is that of a tab [`reopen`] opens.
pub fn is_kept(key: &str) -> bool {
    key.starts_with(draft::KEY) || key == TASKS || key == PLANS
}

/// Opens the tab that `key` named when it was kept, in the central workspace `workspace`; whether there is such a tab.
pub fn reopen(workspace: WorkspaceId, key: &str) -> bool {
    match key.strip_prefix(draft::KEY) {
        Some(draft) => show_draft(workspace, draft),
        None if key == TASKS => open_tasks(workspace),
        None if key == PLANS => open_plans(workspace, None),
        None => return false,
    }
    true
}

/// Shows the draft `draft` in the central workspace `workspace`: in its tab, or a reply to a chat in its sheet.
pub fn open_draft(workspace: WorkspaceId, draft: &str) {
    if Workspace::new(workspace).select_tab(&draft::key(draft)) {
        return;
    }
    let draft = draft.to_owned();
    ask(Call::Drafts {}, move |answer: Result<Drafts, Explained>| match answer {
        Ok(drafts) if drafts.drafts.iter().any(|one| one.id == draft) => show_draft(workspace, &draft),
        Ok(_) => host().show_reply(workspace, draft),
        Err(why) => Workspace::new(workspace).show_notice(&why.0),
    });
}

fn show_draft(workspace: WorkspaceId, draft: &str) {
    let window = Workspace::new(workspace);
    let key = draft::key(draft);
    if !window.select_tab(&key) {
        let view = DraftView::new(window.mtm(), window, draft.to_owned());
        window.add_tab(TabKind::Draft, Some(key), t("Entwurf"), Retained::into_super(view));
    }
}

/// Shows the threads and orders of every project in the central workspace `workspace`.
pub fn open_tasks(workspace: WorkspaceId) {
    let window = Workspace::new(workspace);
    if !window.select_tab(TASKS) {
        let view = OverviewView::tasks(window.mtm(), workspace);
        window.add_tab(
            TabKind::Tasks,
            Some(TASKS.to_owned()),
            t("Aufgaben"),
            Retained::into_super(view),
        );
    }
}

/// Shows the automations of every project and the central workspace's own in the central workspace `workspace`, with
/// its own one `plan` in view.
pub fn open_plans(workspace: WorkspaceId, plan: Option<&str>) {
    let window = Workspace::new(workspace);
    if !window.select_tab(PLANS) {
        let view = PlansView::new(window.mtm(), window);
        let key = Some(PLANS.to_owned());
        window.add_tab(TabKind::Automation, key, t("Automationen"), Retained::into_super(view));
    }
    if let Some((plan, window)) = plan.zip(window.window()) {
        crate::plans::reveal(&window, plan);
    }
}
