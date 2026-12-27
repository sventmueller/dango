//! How a message leaves an agent tab: what the composer holds, resolved and with what it mentions, goes to the session,
//! into the running turn or the queue, and comes back to the composer where it did not go out.

use ide_thread::UserMessage;
use ide_ui_common::workspace_host::Notices;
use splat_i18n::t;

use crate::Agent;
use crate::model::outbox;
use crate::tab::AgentTab;

/// Sends `message` now, into the running turn where the agent takes it there, or queues it while a turn runs or
/// the session is not there yet.
pub(crate) fn dispatch(tab: &AgentTab, message: UserMessage) {
    // The user goes on here, so the thread no longer counts as handed over.
    if is_handed_over(tab) {
        ide_session::handover::remember(tab.thread_id().as_str(), None);
    }
    if tab.launcher.yields.get() {
        if makes_room(tab, &message) {
            tab.state.borrow_mut().enqueue(message);
            tab.refresh_queue();
        }
        return;
    }
    let route = crate::flow::route(&tab.state.borrow());
    match route {
        crate::flow::Route::Deliver => deliver(tab, message),
        crate::flow::Route::Send => send_message(tab, message),
        crate::flow::Route::Queue => {
            if !makes_room(tab, &message) {
                return;
            }
            if tab.launcher.waits_for_start(tab) {
                tab.launcher.wait_for_start(tab, message);
            } else {
                tab.state.borrow_mut().enqueue(message);
            }
            tab.refresh_queue();
            tab.parking.resume(tab);
        }
    }
}

fn is_handed_over(tab: &AgentTab) -> bool {
    ide_session::handover::handed_to(tab.thread_id().as_str()).is_some()
}

/// Sends the first queued message once the session rests, unless another agent takes or took the thread over: two must
/// not work in one folder at once.
pub(crate) fn send_queued(tab: &AgentTab) {
    if tab.launcher.yields.get() || is_handed_over(tab) {
        return;
    }
    let Some(next) = tab.state.borrow_mut().next_queued() else {
        return;
    };
    // The prompt is on its way before the outbox is saved again, so one write takes it from waiting to sending.
    send_message(tab, next);
    tab.refresh_queue();
}

/// Sends `message`: to the tab's own session in the registry, else as the source takes it.
fn send_message(tab: &AgentTab, message: UserMessage) {
    let own = tab.state.borrow().source().tab_session().cloned();
    match own {
        Some(driven) => hand_over(tab, &driven, message),
        None => deliver(tab, message),
    }
}

fn deliver(tab: &AgentTab, message: UserMessage) {
    crate::flow::deliver(tab, message);
}

/// Hands `message` to the tab's own session in the registry, which takes the checkpoint before it where the app
/// takes them and tells with `Signal::Delivered` that it went out; the session's answer comes after the commands
/// before it, off the main thread where a server runs it.
fn hand_over(tab: &AgentTab, driven: &crate::driven::Driven, mut message: UserMessage) {
    if app_ids(tab.identity.agent()) && message.message_id.is_none() {
        message.message_id = Some(format!("app-{}", ide_thread::ThreadId::new()));
    }
    tab.state.borrow_mut().begin_send();
    let prompt = ide_session::Prompt {
        message,
        #[cfg(feature = "checkpoints")]
        buffers: crate::host::host().unsaved_buffers(tab.cwd()),
        ..ide_session::Prompt::default()
    };
    crate::flow::hand_over(tab, driven, prompt);
    tab.refresh_composer();
}

/// Puts the text and attachments of `message`, which did not go out, back into the composer, before what the user
/// typed since.
pub(crate) fn give_back(tab: &AgentTab, message: &UserMessage) {
    let composer = tab.views.composer();
    let (text, attachments) = outbox::returned(message, &composer.text(), composer.field.attachments());
    composer.set_text(&text);
    composer.field.set_attachments(attachments);
    tab.refresh_chips();
}

/// Whether `message` fits into the outbox; if not, it goes back to the composer and the window says why.
fn makes_room(tab: &AgentTab, message: &UserMessage) -> bool {
    if tab.state.borrow().has_room(message) {
        return true;
    }
    give_back(tab, message);
    tab.place
        .workspace()
        .show_notice(t("Die Warteschlange ist voll; die Nachricht wurde nicht gesendet"));
    false
}

/// Whether `agent` gives prompts no id of its own, as ACP agents do, so the app's own id names a prompt.
pub(crate) fn app_ids(agent: &Agent) -> bool {
    agent.is_acp() || agent.is_own()
}
