//! Rewinding from a prompt's card: the menu of what to take back, restoring the checkpoint of the code, and the
//! conversation's rewind through the CLI. The self-test answers the questions this asks.

use ide_git::{Restore, RestoreOptions};
use ide_thread::{Entry, EntryKind, Status};
use ide_ui_common::alert::{Alert, Role};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSMenu, NSView};
use splat_i18n::{t, tf};

use super::acp::Agent;
use super::actions::pop_up;
use super::cards::pack;
use super::tab::AgentTab;
use ide_ui_common::util::{main_soon, ns};
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

impl AgentTab {
    /// The rewind menu of user message `id`: the conversation, the code, or both; only while the session rests.
    pub(crate) fn rewind_menu(&self, id: u64, view: Option<&NSView>) {
        if self.is_driven() {
            return;
        }
        let Some(entry) = self.entry(id) else { return };
        let EntryKind::UserMessage(message) = &entry.kind else {
            return;
        };
        let menu = self.rewind_items(&entry, message.message_id.as_deref());
        if let Some(view) = view {
            pop_up(&menu, view);
        }
    }

    /// The rewind menu of the prompt `entry`, whose id is `uuid`, without showing it.
    pub(super) fn rewind_items(&self, entry: &Entry, uuid: Option<&str>) -> objc2::rc::Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm);
        menu.setAutoenablesItems(false);
        let resting = self.status() == Status::Idle && !self.state.borrow().is_sending();
        for (title, what, possible) in self.rewind_choices(entry, uuid) {
            let item = self.menu_item(&menu, title, sel!(ideAgentRewindPick:), pack(entry.id, what));
            item.setEnabled(possible && resting);
            if !resting {
                item.setToolTip(Some(&ns(&tf("Erst wenn {} fertig ist", &[self.agent.name()]))));
            }
        }
        menu
    }

    /// Whether the agent can go back in its own conversation: Claude, and Codex and OpenCode over their own protocols,
    /// which cut their stored thread (E147).
    fn rewinds_conversation(&self) -> bool {
        let state = self.state.borrow();
        matches!(self.agent, Agent::Claude) || state.source().codex().is_some() || state.source().opencode().is_some()
    }

    /// What the rewind menu of user message `entry` offers: the conversation, the code (I6), both; another agent over
    /// ACP and the own agent can only take the code back, from the app's own checkpoint (E40). A prompt without the
    /// app's id, such as one an OpenCode command sent, has no checkpoint; its conversation goes back once the agent
    /// named the turn.
    pub(super) fn rewind_choices(&self, entry: &Entry, uuid: Option<&str>) -> Vec<(&'static str, u8, bool)> {
        let state = self.state.borrow();
        let checkpoint = uuid.is_some_and(|uuid| state.checkpoints().contains_key(uuid));
        if !self.rewinds_conversation() {
            return vec![(t("Code auf den Stand vor dieser Nachricht"), 2, checkpoint)];
        }
        let cli = matches!(self.agent, Agent::Claude) && state.source().is_live() && uuid.is_some();
        let has_code = checkpoint || cli;
        drop(state);
        let has_conversation = self.conversation_rewindable(entry);
        vec![
            (t("Unterhaltung bis hierher zurückspulen"), 1, has_conversation),
            (t("Code auf den Stand vor dieser Nachricht"), 2, has_code),
            (t("Beides zurückspulen"), 3, has_conversation && has_code),
        ]
    }

    /// Rewinds to before user message `id`: `what` 1 the conversation, 2 the code, 3 both.
    pub fn rewind(&self, id: u64, what: u8) {
        if self.is_driven() || self.status() != Status::Idle || (!self.rewinds_conversation() && what != 2) {
            return;
        }
        if what == 2 || what == 3 {
            self.rewind_code(id);
        }
        if what == 1 || what == 3 {
            self.rewind_conversation(id);
        }
    }

    /// Brings the files back to how they were before user message `id`: the app's checkpoint, else the CLI's own
    /// file history.
    fn rewind_code(&self, id: u64) {
        let Some(entry) = self.entry(id) else { return };
        let EntryKind::UserMessage(message) = &entry.kind else {
            return;
        };
        let Some(uuid) = message.message_id.clone() else { return };
        let checkpoint = self.state.borrow().checkpoints().get(&uuid).cloned();
        match checkpoint {
            Some(checkpoint) => self.restore(checkpoint, RestoreOptions::default()),
            None if matches!(self.agent, Agent::Claude) => self.rewind_with_cli(&uuid),
            None => {}
        }
    }

    fn restore(&self, checkpoint: ide_git::Checkpoint, options: RestoreOptions) {
        let key = self.key;
        let again = checkpoint.clone();
        self.store.restore(checkpoint, options, move |outcome| {
            main_soon(move || {
                let state = crate::host::state();
                if let Some(tab) = state.tab(key) {
                    tab.restored(&state, again, outcome);
                }
            });
        });
    }

    /// Tells how restoring `checkpoint` went and asks what to do with files the user changed since; `state` holds the
    /// answers the self-test gives.
    fn restored(
        &self,
        state: &crate::State,
        checkpoint: ide_git::Checkpoint,
        outcome: Result<Restore, super::checkpoint::RestoreError>,
    ) {
        let alert = match outcome {
            Ok(Restore::UserChanges(files)) => {
                let names: Vec<String> = files.iter().take(12).map(|f| f.display().to_string()).collect();
                let alert = Alert::new(
                    self.mtm,
                    &tf(
                        "Du hast seitdem {} Dateien selbst geändert.",
                        &[&files.len().to_string()],
                    ),
                )
                .informative(&names.join("\n"))
                .button(t("Deine Änderungen behalten"), Role::Plain)
                .button(t("Trotzdem überschreiben"), Role::Plain)
                .button(t("Abbrechen"), Role::Plain);
                let response = run_alert(state, alert);
                if response == NSAlertFirstButtonReturn {
                    let options = RestoreOptions {
                        keep: files,
                        ..RestoreOptions::default()
                    };
                    self.restore(checkpoint, options);
                } else if response == NSAlertSecondButtonReturn {
                    let options = RestoreOptions {
                        force: true,
                        ..RestoreOptions::default()
                    };
                    self.restore(checkpoint, options);
                }
                return;
            }
            Ok(Restore::Restored(done)) => {
                if let Some(controller) = self.controller() {
                    crate::host::host().take_back_buffers(controller.id(), done.buffers.clone());
                }
                Alert::new(self.mtm, t("Code zurückgespult")).informative(&tf(
                    "{} Dateien wiederhergestellt, {} entfernt.",
                    &[&done.written.len().to_string(), &done.removed.len().to_string()],
                ))
            }
            Err(error) => Alert::new(self.mtm, t("Zurückspulen fehlgeschlagen"))
                .informative(&ide_core::explain::Explain::explain(&error)),
        };
        run_alert(state, alert);
    }

    /// Without a checkpoint of the app, as for a resumed session: the CLI's own file history (experimental).
    fn rewind_with_cli(&self, uuid: &str) {
        let Some(session) = self.state.borrow().source().session() else {
            return;
        };
        let key = self.key;
        session.rewind_files(uuid).then(move |result| {
            main_soon(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                if super::get(key).is_none() {
                    return;
                }
                let alert = match result {
                    Ok(done) if done.can_rewind => Alert::new(mtm, t("Code zurückgespult"))
                        .informative(&tf("{} Dateien geändert.", &[&done.files_changed.len().to_string()])),
                    Ok(done) => {
                        Alert::new(mtm, t("Zurückspulen fehlgeschlagen")).informative(&done.error.unwrap_or_default())
                    }
                    Err(error) => Alert::new(mtm, t("Zurückspulen fehlgeschlagen"))
                        .informative(&ide_core::explain::Explain::explain(&error)),
                };
                alert.run_modal();
            });
        });
    }
}

/// Shows `alert` and waits for the answer; in the self-test, the answer it set up in `state`, if any.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unused_variables, reason = "only the self-test answers from the state")
)]
fn run_alert(state: &crate::State, alert: Alert) -> objc2_app_kit::NSModalResponse {
    #[cfg(feature = "selftest")]
    if let Some(answer) = answer_from(&state.rewind_alerts, &alert) {
        return answer;
    }
    alert.run_modal()
}
