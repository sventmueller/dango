//! How a message leaves an agent tab: what the composer holds, resolved and with what it mentions, goes to the session,
//! into the running turn or the queue, and comes back to the composer where it did not go out.

use ide_thread::{Attachment, UserMessage};
use ide_ui_common::util::main_soon;
use ide_ui_common::workspace_host::Notices;
use splat_i18n::t;

use crate::context;
use crate::mention::{self, Mention};
use crate::model::outbox;
use crate::tab::AgentTab;

/// The message `typed` with `attached`: the line ranges of its file mentions as attachments, and what lies outside
/// the project at `cwd` as outside text.
fn resolve(typed: &str, attached: Vec<Attachment>, cwd: &std::path::Path) -> (String, Vec<Attachment>) {
    let (text, resolved) = mention::resolve_files(typed, cwd);
    let attachments = resolved
        .into_iter()
        .chain(attached)
        .map(|a| crate::outside::classify(a, cwd))
        .collect();
    (text, attachments)
}

/// Whether resolving `typed` with `attached` looks at files, which only file mentions and attachments naming a file do.
fn reads_files(typed: &str, attached: &[Attachment]) -> bool {
    mention::parse(typed)
        .iter()
        .any(|(_, m)| matches!(m, Mention::File { .. }))
        || attached
            .iter()
            .any(|a| matches!(a, Attachment::File { .. } | Attachment::Selection { .. }))
}

/// Sends what the composer holds.
pub(crate) fn submit_typed(tab: &AgentTab) {
    let typed = tab.views.composer().text().trim_end().to_string();
    if crate::commands::run_typed(tab, &typed) {
        return tab.refresh_send(&tab.views.composer().text());
    }
    if tab.views.composer().field.holds_send() {
        return;
    }
    let attached = tab.views.composer().field.take_attachments();
    if typed.trim().is_empty() && attached.is_empty() {
        return;
    }
    if !reads_files(&typed, &attached) {
        tab.views.composer().clear();
        tab.refresh_chips();
        let (text, attachments) = resolve(&typed, attached, tab.cwd());
        return send_typed(tab, text, attachments);
    }
    let (key, cwd) = (tab.key, tab.cwd().to_path_buf());
    let kept = attached.clone();
    let queued = ide_core::lane::DISK.ask(
        move || resolve(&typed, attached, &cwd),
        move |resolved| {
            main_soon(move || {
                if let (Some(tab), Some((text, attachments))) = (crate::get(key), resolved) {
                    send_typed(&tab, text, attachments);
                }
            });
        },
    );
    if queued.is_err() {
        ide_core::diag::report("sending a message with files", "the read lane took no work");
        objc2_app_kit::NSBeep();
        tab.views.composer().field.set_attachments(kept);
        return;
    }
    tab.views.composer().clear();
    tab.refresh_chips();
}

/// Sends `text` with `attachments`, the output of the terminal and the page of the browser it mentions along.
fn send_typed(tab: &AgentTab, text: String, mut attachments: Vec<Attachment>) {
    let controller = tab.controller();
    if let Some(controller) = &controller
        && mention::mentions(&text, &Mention::Terminal)
    {
        attachments.extend(context::terminal(controller));
    }
    let message = UserMessage {
        text,
        attachments,
        message_id: None,
        actor: None,
    };
    let browser = controller.filter(|_| mention::mentions(&message.text, &Mention::Browser));
    match browser.zip(tab.agents()) {
        Some((controller, agents)) => {
            let (key, tabs) = (tab.key, std::rc::Rc::downgrade(&agents));
            context::browser(&agents, &controller, move |page| {
                if let Some(tab) = tabs.upgrade().and_then(|tabs| tabs.tab(key)) {
                    let mut message = message;
                    message.attachments.extend(page);
                    dispatch(&tab, message);
                }
            });
        }
        None => dispatch(tab, message),
    }
}

/// Sends `message` now, into the running turn where the agent takes it there, or queues it while a turn runs or
/// the session is not there yet.
pub(crate) fn dispatch(tab: &AgentTab, message: UserMessage) {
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

/// Sends the first queued message once the session rests.
pub(crate) fn send_queued(tab: &AgentTab) {
    let Some(next) = tab.state.borrow_mut().next_queued() else {
        return;
    };
    // The prompt is on its way before the outbox is saved again, so one write takes it from waiting to sending (E475).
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
/// before it, off the main thread where a server runs it (E430).
fn hand_over(tab: &AgentTab, driven: &crate::driven::Driven, mut message: UserMessage) {
    if crate::actions::app_ids(tab.identity.agent()) && message.message_id.is_none() {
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

/// Whether `message` fits into the outbox; if not, it goes back to the composer and the window says why (E435).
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
