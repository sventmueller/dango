//! The questions whether an agent may do something that has no thread of the server's to ask in, one sheet at a time on
//! the window of the workspace it is about.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ide_agent_core::language::Cancellation;
use ide_mcp::wire::{ANSWERING, Ask, Verdict};
use ide_ui_common::alert::{self, Alert, Role};
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAlertSecondButtonReturn, NSApplication, NSModalResponse, NSRequestUserAttentionType, NSWindow};
use splat_i18n::t;

use crate::state::tool_server::Question;
use crate::util::{main_after, main_soon};
use crate::window::AppContext;

/// How soon a question that finds another sheet on its window tries again.
const AGAIN: Duration = Duration::from_secs(1);

/// Asks the user in the window of `workspace`; `then` hears the answer, no where the question is taken back, nobody
/// answers in time or the window is gone.
pub(super) fn ask(
    cx: &Rc<AppContext>,
    workspace: WorkspaceId,
    asked: Ask,
    cancel: &Cancellation,
    then: impl FnOnce(Verdict) + 'static,
) {
    let server = cx.tool_server();
    let id = server.next.get();
    server.next.set(id + 1);
    server.waiting.borrow_mut().push_back(Question {
        id,
        workspace,
        asked,
        cancel: cancel.clone(),
        then: Box::new(then),
    });
    let back = cx.back();
    cancel.on_cancel(move || {
        main_soon(move || {
            back.with(|cx| withdraw(cx, id));
        });
    });
    let back = cx.back();
    main_after(ANSWERING, move || {
        back.with(|cx| withdraw(cx, id));
    });
    next(cx);
}

/// Shows the first question that waits, unless one shows already.
fn next(cx: &Rc<AppContext>) {
    let server = cx.tool_server();
    // A sheet that went with its window tells nobody.
    let shows = |(_, sheet): &(u64, Retained<NSWindow>)| sheet.sheetParent().is_some();
    if server.shown.borrow().as_ref().is_some_and(shows) {
        return;
    }
    server.shown.borrow_mut().take();
    let Some(question) = server.waiting.borrow_mut().pop_front() else {
        return;
    };
    let window = Workspace::open(question.workspace).and_then(|workspace| workspace.window());
    let (Some(window), Some(mtm)) = (
        window.filter(|_| !question.cancel.is_cancelled()),
        MainThreadMarker::new(),
    ) else {
        (question.then)(Verdict::No);
        return next(cx);
    };
    if window.attachedSheet().is_some() {
        server.waiting.borrow_mut().push_front(question);
        let back = cx.back();
        return main_after(AGAIN, move || {
            back.with(next);
        });
    }
    NSApplication::sharedApplication(mtm).requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
    let always = question.asked.always;
    let mut alert = Alert::new(mtm, &question.asked.title)
        .informative(&question.asked.detail)
        .button(t("Einmal erlauben"), Role::Plain);
    if always {
        alert = alert.button(t("Immer erlauben"), Role::Plain);
    }
    let alert = alert.button(t("Nicht erlauben"), Role::CancelOnEscape);
    let sheet = alert.ns().window();
    let id = question.id;
    *server.shown.borrow_mut() = Some((id, sheet));
    let back = cx.back();
    let then = RefCell::new(Some(question.then));
    alert.sheet(&window, move |response| {
        back.with(|cx| {
            cx.tool_server().shown.borrow_mut().take_if(|(shown, _)| *shown == id);
            if let Some(then) = then.borrow_mut().take() {
                then(verdict(response, always));
            }
            next(cx);
        });
    });
}

fn verdict(response: NSModalResponse, always: bool) -> Verdict {
    if alert::first(response) {
        Verdict::Once
    } else if always && response == NSAlertSecondButtonReturn {
        Verdict::Always
    } else {
        Verdict::No
    }
}

/// Takes back the question `id`, which then counts as refused.
fn withdraw(cx: &Rc<AppContext>, id: u64) {
    let server = cx.tool_server();
    let waiting = {
        let mut waiting = server.waiting.borrow_mut();
        let at = waiting.iter().position(|question| question.id == id);
        at.and_then(|at| waiting.remove(at))
    };
    if let Some(question) = waiting {
        return (question.then)(Verdict::No);
    }
    let shown = server
        .shown
        .borrow()
        .as_ref()
        .filter(|(shown, _)| *shown == id)
        .map(|(_, sheet)| sheet.clone());
    match shown.map(|sheet| (sheet.sheetParent(), sheet)) {
        Some((Some(window), sheet)) => window.endSheet(&sheet),
        Some((None, _)) => next(cx),
        None => {}
    }
}
