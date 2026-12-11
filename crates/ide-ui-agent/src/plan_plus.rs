//! Plan+: Claude plans in its own plan mode while the tab allows every permission request itself, except destructive
//! git commands (E27); the plan still goes to the user, and once they approve it the session goes on in
//! `bypassPermissions`.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use ide_session::PermissionAnswer;
use ide_thread::{EntryKind, PermissionRequest, Status, Thread};

use super::tab::AgentTab;

/// The tab's name for Plan+, which the CLI does not know.
pub(crate) const PLAN_PLUS: &str = "planPlus";
/// The CLI's plan mode.
const PLAN: &str = "plan";
/// The mode the session goes on in after the user approved a plan made in Plan+.
const AFTER_PLAN: &str = "bypassPermissions";

/// The mode the CLI runs in for the mode `picked` in the composer.
pub(crate) fn wire(picked: &str) -> &str {
    if picked == PLAN_PLUS { PLAN } else { picked }
}

/// Whether the tab runs Plan+ now: picked, and the CLI still plans.
pub(crate) fn active(picked: &str, thread: &Thread) -> bool {
    picked == PLAN_PLUS && thread.mode().is_none_or(|mode| mode == PLAN)
}

/// Whether Plan+ allows `request` without asking.
fn allows(request: &PermissionRequest) -> bool {
    !request.default_to_no && super::cards::request::destructive(request).is_none()
}

/// What Plan+ keeps between updates of the thread: the requests allowed already, which the thread may still show as
/// waiting until the session's answer is in, and whether the user approved a plan and the session is not in
/// `bypassPermissions` yet.
#[derive(Default)]
pub(crate) struct PlanPlus {
    allowed: RefCell<HashSet<String>>,
    leaving: Cell<bool>,
}

impl PlanPlus {
    /// Allows the requests of `tab` Plan+ allows, and moves the session on after an approved plan.
    pub(super) fn moved(&self, tab: &AgentTab) {
        if tab.is_driven() {
            return;
        }
        let (picked, thread) = {
            let state = tab.state.borrow();
            (state.picks().mode().to_string(), state.thread().clone())
        };
        if self.leaving.get() {
            self.leave_plan(tab, &thread);
        }
        if thread.status() != Status::RequiresAction || !active(&picked, &thread) {
            return;
        }
        for entry in thread.pending_requests() {
            let EntryKind::PermissionRequest(request) = &entry.kind else {
                continue;
            };
            if allows(request) && self.allowed.borrow_mut().insert(request.request_id.clone()) {
                let settled = tab
                    .request(entry.id.get())
                    .settle(&request.request_id, PermissionAnswer::allow());
                if settled.is_err() {
                    self.allowed.borrow_mut().remove(&request.request_id);
                }
            }
        }
    }

    /// The user approved a plan in `tab`: Plan+ ends and the session goes on in `bypassPermissions`.
    pub(super) fn approved(&self, tab: &AgentTab) {
        let picked_plus = tab.state.borrow().picks().mode() == PLAN_PLUS;
        if !picked_plus || tab.is_driven() {
            return;
        }
        self.allowed.borrow_mut().clear();
        self.leaving.set(true);
        tab.state.borrow_mut().pick_mode(AFTER_PLAN.to_string());
        tab.menus.switch_mode(tab, AFTER_PLAN);
        tab.refresh_composer();
    }

    /// Asks for `bypassPermissions` again when the CLI left plan mode for another mode after the approval; done once
    /// the session runs in it.
    fn leave_plan(&self, tab: &AgentTab, thread: &Thread) {
        match thread.mode() {
            Some(AFTER_PLAN) => self.leaving.set(false),
            Some(PLAN) | None => {}
            Some(_) => {
                self.leaving.set(false);
                tab.menus.switch_mode(tab, AFTER_PLAN);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{RequestState, ThreadId, Update};

    fn request(command: &str) -> PermissionRequest {
        PermissionRequest {
            request_id: "r".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::json!({ "command": command }),
            options: Vec::new(),
            default_to_no: false,
            state: RequestState::Pending,
        }
    }

    #[test]
    fn plan_plus_runs_the_cli_in_plan_mode_and_allows_all_but_destructive_git() {
        assert_eq!(wire(PLAN_PLUS), "plan");
        assert_eq!(wire("acceptEdits"), "acceptEdits");
        let mut thread = Thread::new(ThreadId::new(), "claude", "/tmp");
        assert!(active(PLAN_PLUS, &thread));
        assert!(!active("plan", &thread));
        thread.apply(Update::Mode("default".into()));
        assert!(!active(PLAN_PLUS, &thread), "the CLI left plan mode");
        assert!(allows(&request("cargo test")));
        assert!(!allows(&request("git push --force")));
        assert!(!allows(&PermissionRequest {
            default_to_no: true,
            ..request("ls")
        }));
    }
}
