//! Claude's way out where its own CLI is missing or does not start (E147): a tab over ACP takes the place of the
//! Claude tab, with its conversation, the messages that wait and the draft.

use std::time::Duration;

use ide_session::agents::CLAUDE_ACP;
use ide_ui_common::util::main_after;
use ide_ui_common::workspace_host::Notices;
use splat_i18n::t;

use crate::source::Resume;
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;
use crate::{AcpAgent, Agent};

/// How long a tab that still reads its outbox waits before it goes over.
const READ_AGAIN: Duration = Duration::from_millis(100);

/// Whether `agent`, as its tab names it, is the one that can go on over ACP.
pub(crate) fn offered(agent: &str) -> bool {
    agent == Agent::Claude.name()
}

/// Has a tab over ACP go on in place of `tab`, whose session does not run; one whose adapter is missing offers to
/// install it.
pub(crate) fn go_over(tab: &AgentTab) {
    if tab.is_driven() || !matches!(tab.identity.agent(), Agent::Claude) || tab.state.borrow().source().is_live() {
        return;
    }
    if tab.outbox.hand_on(tab, take_over) || tab.outbox.keeping.borrow().is_closed() {
        return;
    }
    let back = TabRef::of(tab);
    main_after(READ_AGAIN, move || {
        if let Some(tab) = back.get() {
            go_over(&tab);
        }
    });
}

/// Opens the tab that goes on in place of `tab` and closes that one.
fn take_over(tab: &AgentTab) {
    let waiting = crate::handover::take_queue(tab);
    let give_back = || (waiting.iter().rev()).for_each(|message| crate::sending::give_back(tab, message));
    let (Some(agent), Some(controller)) = (AcpAgent::find(CLAUDE_ACP), tab.controller()) else {
        return give_back();
    };
    let Some(next) = tab.opener.open_over(&controller, Agent::Acp(agent), continued(tab)) else {
        return give_back();
    };
    if tab.state.borrow().sandbox() != next.state.borrow().sandbox() {
        next.state.borrow_mut().toggle_sandbox();
    }
    let from = tab.views.composer();
    next.views.composer().set_text(&from.text());
    next.views.composer().field.set_attachments(from.field.attachments());
    for message in waiting {
        crate::sending::dispatch(&next, message);
    }
    crate::commands::close_own_tab(tab);
    controller.show_notice(t("Claude läuft in diesem Tab über ACP"));
}

/// The conversation of `tab` as the tab over ACP continues it, under the same thread; none for a new one.
fn continued(tab: &AgentTab) -> Option<Resume> {
    let session = tab.session_id()?;
    let state = tab.state.borrow();
    Some(Resume {
        session,
        thread: Some(tab.thread_id().clone()),
        title: state.custom_title().map(str::to_string),
        // The adapter replays the conversation itself.
        transcript: None,
        agent: Some(CLAUDE_ACP.to_string()),
    })
}
