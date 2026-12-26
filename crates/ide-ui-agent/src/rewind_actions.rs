//! Rewinding from a prompt's card: the menu of what to take back, restoring the checkpoint of the code, and the
//! conversation's rewind through the CLI. The self-test answers the questions this asks.

use ide_thread::{Entry, EntryKind};
use ide_ui_common::alert::Alert;
use objc2::sel;
use objc2_app_kit::{NSMenu, NSView};
use splat_i18n::{t, tf};

use super::cards::pack;
use super::tab::AgentTab;
use crate::Agent;
use crate::popup::pop_up;
use ide_ui_common::util::{main_soon, ns};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// The rewind menu of user message `id`: the conversation, the code, or both; only while the session rests.
pub(crate) fn rewind_menu(tab: &AgentTab, id: u64, view: Option<&NSView>) {
    if tab.is_driven() {
        return;
    }
    let Some(entry) = tab.entry(id) else { return };
    let EntryKind::UserMessage(message) = &entry.kind else {
        return;
    };
    let menu = crate::rewind_actions::rewind_items(tab, &entry, message.message_id.as_deref());
    if let Some(view) = view {
        pop_up(&menu, view);
    }
}

/// The rewind menu of the prompt `entry`, whose id is `uuid`, without showing it.
pub(crate) fn rewind_items(tab: &AgentTab, entry: &Entry, uuid: Option<&str>) -> objc2::rc::Retained<NSMenu> {
    let menu = NSMenu::new(tab.mtm);
    menu.setAutoenablesItems(false);
    let resting = !tab.state.borrow().running();
    for (title, what, possible) in crate::rewind_actions::rewind_choices(tab, entry, uuid) {
        let item = crate::tab_menu::menu_item(tab, &menu, title, sel!(ideAgentRewindPick:), pack(entry.id, what));
        item.setEnabled(possible && resting);
        if !resting {
            item.setToolTip(Some(&ns(&tf(
                "Erst wenn {} fertig ist",
                &[tab.identity.agent().name()],
            ))));
        }
    }
    menu
}

/// Whether the agent can go back in its own conversation: Claude, and Codex and OpenCode over their own protocols,
/// which cut their stored thread (E147).
pub(crate) fn rewinds_conversation(tab: &AgentTab) -> bool {
    let state = tab.state.borrow();
    let path = state.source().handle().map(|handle| handle.kind());
    matches!(tab.identity.agent(), Agent::Claude) || path.is_some_and(|kind| kind.traits().reverts)
}

/// What the rewind menu of user message `entry` offers: the conversation, the code (I6), both; another agent over
/// ACP and the own agent can only take the code back, from the app's own checkpoint (E40). A prompt without the
/// app's id, such as one an OpenCode command sent, has no checkpoint; its conversation goes back once the agent
/// named the turn.
pub(crate) fn rewind_choices(tab: &AgentTab, entry: &Entry, uuid: Option<&str>) -> Vec<(&'static str, u8, bool)> {
    let state = tab.state.borrow();
    let checkpoint = uuid.is_some_and(|uuid| state.checkpoints().contains_key(uuid));
    if !crate::rewind_actions::rewinds_conversation(tab) {
        return vec![(t("Code auf den Stand vor dieser Nachricht"), 2, checkpoint)];
    }
    let cli = matches!(tab.identity.agent(), Agent::Claude) && state.source().is_live() && uuid.is_some();
    let has_code = checkpoint || cli;
    drop(state);
    let has_conversation = crate::rewind::conversation_rewindable(tab, entry);
    vec![
        (t("Unterhaltung bis hierher zurückspulen"), 1, has_conversation),
        (t("Code auf den Stand vor dieser Nachricht"), 2, has_code),
        (t("Beides zurückspulen"), 3, has_conversation && has_code),
    ]
}

/// Rewinds to before user message `id`: `what` 1 the conversation, 2 the code, 3 both.
pub(crate) fn rewind(tab: &AgentTab, id: u64, what: u8) {
    if tab.is_driven() || tab.state.borrow().busy() || (!crate::rewind_actions::rewinds_conversation(tab) && what != 2)
    {
        return;
    }
    if what == 2 {
        crate::rewind_actions::rewind_code(tab, id, false);
        return;
    }
    crate::leave::to_end(tab, move |tab| {
        if tab.state.borrow().busy() {
            return;
        }
        if what == 3 && crate::rewind_actions::rewind_code(tab, id, true) {
            return;
        }
        crate::rewind::rewind_conversation(tab, id);
    });
}

/// Brings the files back to how they were before user message `id`: the app's checkpoint, else the CLI's own
/// file history. With `both` the conversation follows once they are back, and stays as it is when they do not come
/// back. False where nothing can bring them back.
pub(crate) fn rewind_code(tab: &AgentTab, id: u64, both: bool) -> bool {
    let Some(entry) = tab.entry(id) else { return false };
    let EntryKind::UserMessage(message) = &entry.kind else {
        return false;
    };
    let Some(uuid) = message.message_id.clone() else {
        return false;
    };
    let conversation = both.then_some(id);
    let checkpoint = tab.state.borrow().checkpoints().get(&uuid).cloned();
    match checkpoint {
        #[cfg(feature = "checkpoints")]
        Some(checkpoint) => crate::checkpoint::restore(tab, checkpoint, Default::default(), conversation),
        #[cfg(not(feature = "checkpoints"))]
        Some(never) => match never {},
        None if matches!(tab.identity.agent(), Agent::Claude) => {
            crate::rewind_actions::rewind_with_cli(tab, &uuid, conversation)
        }
        None => false,
    }
}

/// Without a checkpoint of the app, as for a resumed session: the CLI's own file history (experimental). The
/// conversation before the prompt `conversation` follows; false where no session runs.
pub(crate) fn rewind_with_cli(tab: &AgentTab, uuid: &str, conversation: Option<u64>) -> bool {
    let Some(session) = tab.state.borrow().source().session() else {
        return false;
    };
    let key = tab.key;
    session.rewind_files(uuid, move |result| {
        main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            let Some(tab) = crate::tabs::get(key) else {
                return;
            };
            let alert = match result {
                Ok(files) => {
                    if let Some(id) = conversation {
                        crate::rewind::code_is_back(&tab, id);
                    }
                    Alert::new(mtm, t("Code zurückgespult"))
                        .informative(&tf("{} Dateien geändert.", &[&files.len().to_string()]))
                }
                Err(why) => Alert::new(mtm, t("Zurückspulen fehlgeschlagen")).informative(&why.0),
            };
            alert.run_modal();
        });
    });
    true
}
