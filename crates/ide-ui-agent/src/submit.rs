//! Sending what the composer holds: the text with the files, the terminal and the page it mentions resolved, or the
//! command it is.

use ide_thread::{Attachment, UserMessage};
use ide_ui_common::util::main_soon;
use ide_ui_common::workspace_host::Notices;
use splat_i18n::t;

use crate::context;
use crate::mention::{self, Mention};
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
    if !reads_files(&typed, &attached) {
        tab.views.composer().clear();
        tab.refresh_chips();
        let (text, attachments) = resolve(&typed, attached, tab.cwd());
        return send_typed(tab, text, attachments);
    }
    let (sender, cwd) = (TabRef::of(tab), tab.cwd().to_path_buf());
    let kept = attached.clone();
    let unsent = (typed.clone(), attached.clone());
    let queued = ide_core::lane::DISK.ask(
        move || resolve(&typed, attached, &cwd),
        move |resolved| {
            main_soon(move || {
                let Some(tab) = sender.get() else { return };
                match resolved {
                    Some((text, attachments)) => send_typed(&tab, text, attachments),
                    None => take_back(&tab, &unsent.0, unsent.1),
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

/// Puts the message `typed` with `attached`, which could not be read for sending, back into the composer before what the
/// user typed there since, and says so.
fn take_back(tab: &AgentTab, typed: &str, mut attached: Vec<Attachment>) {
    let composer = tab.views.composer();
    composer.set_text(&before(typed, &composer.text()));
    attached.extend(composer.field.take_attachments());
    composer.field.set_attachments(attached);
    tab.refresh_send(&composer.text());
    tab.place
        .workspace()
        .show_notice(t("Die Nachricht wurde nicht gesendet und steht wieder im Eingabefeld."));
}

/// The composer's text with the unsent message `typed` before `since`, what was typed after it.
fn before(typed: &str, since: &str) -> String {
    if since.trim().is_empty() {
        typed.to_string()
    } else {
        format!("{typed}\n\n{since}")
    }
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

#[cfg(test)]
mod tests {
    use super::before;

    #[test]
    fn a_message_that_comes_back_leaves_what_was_typed_since() {
        assert_eq!(before("Fix @a.rs", " \n"), "Fix @a.rs");
        assert_eq!(before("Fix @a.rs", "And this"), "Fix @a.rs\n\nAnd this");
    }
}
