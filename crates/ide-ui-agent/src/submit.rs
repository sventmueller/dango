//! Sending what the composer holds: the text with the files, the terminal and the page it mentions resolved, or the
//! command it is.

use ide_thread::{Attachment, UserMessage};
use ide_ui_common::util::main_soon;
use ide_ui_common::workspace_host::Notices;
use splat_i18n::t;

use crate::context;
use crate::mention::{self, Mention};
use crate::model::arriving::Ticket;
use crate::sending::dispatch;
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;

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
    let ticket = tab
        .state
        .borrow_mut()
        .arriving
        .begin(message(typed.clone(), attached.clone()));
    if !reads_files(&typed, &attached) {
        tab.views.composer().clear();
        tab.refresh_chips();
        let (text, attachments) = resolve(&typed, attached, tab.cwd());
        return send_typed(tab, ticket, text, attachments);
    }
    let (sender, cwd) = (TabRef::of(tab), tab.cwd().to_path_buf());
    let queued = ide_core::lane::DISK.ask(
        move || resolve(&typed, attached, &cwd),
        move |resolved| {
            main_soon(move || {
                let Some(tab) = sender.get() else { return };
                match resolved {
                    Some((text, attachments)) => send_typed(&tab, ticket, text, attachments),
                    None => take_back(&tab, ticket),
                }
            });
        },
    );
    if queued.is_err() {
        ide_core::diag::report("sending a message with files", "the read lane took no work");
        objc2_app_kit::NSBeep();
        let unsent = tab.state.borrow_mut().arriving.take_back(ticket);
        let attached = unsent.map(|unsent| unsent.attachments).unwrap_or_default();
        tab.views.composer().field.set_attachments(attached);
        return;
    }
    tab.views.composer().clear();
    tab.refresh_chips();
}

fn message(text: String, attachments: Vec<Attachment>) -> UserMessage {
    UserMessage {
        text,
        attachments,
        message_id: None,
        actor: None,
    }
}

/// Puts the message of `ticket`, which could not be read for sending, back into the composer before what the user typed
/// there since, and says so.
fn take_back(tab: &AgentTab, ticket: Ticket) {
    let unsent = tab.state.borrow_mut().arriving.take_back(ticket);
    if let Some(unsent) = unsent {
        crate::sending::give_back(tab, &unsent);
        tab.refresh_send(&tab.views.composer().text());
        tab.place
            .workspace()
            .show_notice(t("Die Nachricht wurde nicht gesendet und steht wieder im Eingabefeld."));
    }
    send_arrived(tab);
}

/// The composer's text with `typed`, a message that comes back or a picked command, before `since`, the draft there.
pub(crate) fn before(typed: &str, since: &str) -> String {
    if since.trim().is_empty() {
        typed.to_string()
    } else {
        format!("{typed}\n\n{since}")
    }
}

/// Sends the message of `ticket` as `text` with `attachments`, the output of the terminal and the page of the browser it
/// mentions along.
fn send_typed(tab: &AgentTab, ticket: Ticket, text: String, mut attachments: Vec<Attachment>) {
    let controller = tab.controller();
    if let Some(controller) = &controller
        && mention::mentions(&text, &Mention::Terminal)
    {
        attachments.extend(context::terminal(controller));
    }
    let message = message(text, attachments);
    let browser = controller.filter(|_| mention::mentions(&message.text, &Mention::Browser));
    match browser.zip(tab.agents()) {
        Some((controller, agents)) => {
            let (key, tabs) = (tab.key, std::rc::Rc::downgrade(&agents));
            context::browser(&agents, &controller, move |page| {
                if let Some(tab) = tabs.upgrade().and_then(|tabs| tabs.tab(key)) {
                    let mut message = message;
                    message.attachments.extend(page);
                    arrived(&tab, ticket, message);
                }
            });
        }
        None => arrived(tab, ticket, message),
    }
}

/// The message of `ticket` is complete as `message`: it goes out behind those sent before it.
fn arrived(tab: &AgentTab, ticket: Ticket, message: UserMessage) {
    tab.state.borrow_mut().arriving.complete(ticket, message);
    send_arrived(tab);
}

fn send_arrived(tab: &AgentTab) {
    loop {
        let next = tab.state.borrow_mut().arriving.take_next();
        let Some(message) = next else { return };
        dispatch(tab, message);
    }
}

#[cfg(test)]
mod tests {
    use super::before;

    #[test]
    fn a_message_that_comes_back_leaves_what_was_typed_since() {
        assert_eq!(before("Fix @a.rs", " \n"), "Fix @a.rs");
        assert_eq!(before("Fix @a.rs", "And this"), "Fix @a.rs\n\nAnd this");
    }
}
