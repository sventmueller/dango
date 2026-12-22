//! The step of the `agent` scenario for commands from outside the window, as the iPhone sends them (E241).

use ide_ui_agent::{AgentKey, PlanReply, Refused, Reply};

use super::agent::{NAME, tab_of};
use super::{check, give_up};
use crate::window::WindowController;

/// What reaches the window from outside it: the toolbar's account menu, the iPhone's commands to the AI tab `key` and
/// to the workspace, and the server factory's registry.
pub(super) fn from_outside(controller: &WindowController, key: AgentKey) {
    super::agent_accounts_menu::run(controller);
    run(key);
    super::agent_companion::run(controller);
    super::agent_factory_sessions::run(controller);
}

/// The model pill's offer reads the same from outside, a choice it does not offer changes nothing, and an answer to
/// an entry that waits for none is refused.
fn run(key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let before = ide_ui_agent::settings(&tab);
    ide_ui_agent::configure(&tab, Some("no-such-model"), Some("no-such-effort"));
    let after = ide_ui_agent::settings(&tab);
    check(
        "the iPhone reads the model pill's offer, and a choice it does not offer changes nothing",
        before.model.is_some() && !(before.models.is_empty() && before.efforts.is_empty()) && before == after,
        format!("{before:?} → {after:?}"),
    );
    modes(&tab);
    let prompts =
        ide_ui_agent::probe::tab(&tab).entry_ids(|kind| matches!(kind, ide_thread::EntryKind::UserMessage(_)));
    let Some(&prompt) = prompts.first() else {
        return give_up(NAME, "the conversation has a prompt");
    };
    let refused = [
        ide_ui_agent::answer_request(&tab, prompt, Reply::Plan(PlanReply::Approve)),
        ide_ui_agent::answer_request_text(&tab, prompt, "yes"),
        ide_ui_agent::answer_questions(&tab, prompt, &["yes".to_string()]),
        ide_ui_agent::decline_request(&tab, prompt),
        ide_ui_agent::answer_request(&tab, u64::MAX, Reply::Permission(0)),
    ];
    check(
        "an answer from the iPhone to an entry that waits for none is refused",
        refused.iter().all(|r| *r == Err(Refused::NotWaiting)),
        format!("{refused:?}, finished {}", ide_ui_agent::finished(&tab)),
    );
}

/// The mode pill's offer reads the same from outside, Plan+ included, and a mode it does not offer is refused.
fn modes(tab: &ide_ui_agent::AgentTab) {
    let offered = ide_ui_agent::modes(tab);
    let running: Vec<&str> = (offered.iter()).filter(|m| m.checked).map(|m| m.id.as_str()).collect();
    let refused = ide_ui_agent::set_mode(tab, "no-such-mode");
    let again = running.first().map(|id| ide_ui_agent::set_mode(tab, id));
    check(
        "the iPhone reads the mode pill's offer with Plan+, picks the running mode again and cannot pick one it lacks",
        ide_session::modes::offers(&offered, ide_session::modes::PLAN_PLUS)
            && running.len() == 1
            && refused.is_err()
            && again == Some(Ok(()))
            && ide_ui_agent::modes(tab) == offered,
        format!("{offered:?}, {refused:?}, {again:?}"),
    );
}
