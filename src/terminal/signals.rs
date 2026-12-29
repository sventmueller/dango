//! What the program of a terminal asks of a user who may look elsewhere, shown as Tapa shows it (Tapa's F55, F56,
//! F63, F225) with the app's own means: the red dot on its tab for the bell and for a notification while the terminal
//! is not in front (E71), the notification of OSC 9, OSC 777 or OSC 99 with the names of its workspace and tab, posted as an
//! AI tab posts its own (I9, E206), and the progress of OSC 9;4 as a ring on its tab and a bar on the Dock icon. For OSC 99 a
//! click, a button and the closing go back to the program where it asked for that; a notification that only the red
//! dot shows closes once the user looks. A terminal sends a few to macOS at once and then one every few seconds; the
//! red dot alone shows the rest.

use std::time::{Duration, Instant};

use ide_terminal::event::{Notification, Progress, Urgency};
use ide_ui_common::notify::{self, Look, Message, Response};
use ide_ui_common::workspace_host::AgentStatus;
use ide_ui_terminal::TerminalView;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};

use crate::window::AppContext;
use crate::window::{TabId, WindowController};
use ide_window_model::terminals::asked::{self, Asked, PREFIX};
use ide_window_model::terminals::progress::Ring;

/// The program of `view` rang the bell, which the view rang itself: its tab shows the red dot while the user does
/// not see it.
pub(super) fn rang(cx: &AppContext, view: u64) {
    if !cx.terminals().views().find(view).is_some_and(|found| in_front(&found)) {
        show_dot(cx, view, true);
    }
}

/// The program of `view` asked for `notification`: while the terminal is not in front its tab shows the red dot and
/// the notification goes to macOS.
pub(super) fn asked(cx: &AppContext, view: u64, notification: &Notification) {
    let Some(found) = cx.terminals().views().find(view) else {
        return;
    };
    let answers = asked::asks_back(notification);
    let id = notification.id.clone().unwrap_or_else(|| "0".into());
    if in_front(&found) {
        if notification.report_close {
            answer(cx, view, &asked::closed_reply(&id));
        }
        return;
    }
    show_dot(cx, view, true);
    let message = message(cx, view, notification, &heading(&found));
    let posted = !cx.central().keeps_quiet() && cx.terminals().allowances().admitted(view, Instant::now());
    let identifier = cx.terminals().asks().identifier(view, notification);
    if answers {
        let asked = Asked {
            view,
            id,
            focus: notification.focus,
            report: notification.report,
            report_close: notification.report_close,
            posted,
        };
        cx.terminals().asks().keep(identifier.clone(), asked);
    }
    if posted {
        let look = look(cx, notification);
        let back = cx.back();
        let refused = identifier.clone();
        notify::post_with(&identifier, &message, &look, move || {
            let (back, identifier) = (back.clone(), refused.clone());
            crate::util::main_soon(move || {
                back.with(|cx| close_shown(cx, &identifier));
            });
        });
    }
    if let Some(ms) = notification.expire_ms {
        let back = cx.back();
        let expired = identifier.clone();
        ide_ui_common::util::main_after(Duration::from_millis(u64::from(ms)), move || {
            back.with(|cx| close_shown(cx, &expired));
        });
    }
    #[cfg(feature = "selftest")]
    cx.terminals()
        .note_heard(crate::state::heard::Heard { view, message, posted });
}

/// How `notification` comes: quietly where it asked to or is not urgent, with its buttons where it has any.
fn look(cx: &AppContext, notification: &Notification) -> Look {
    let (category, register) = cx
        .terminals()
        .asks()
        .category(&notification.buttons, notification.report_close);
    if let Some(categories) = register {
        let categories: Vec<notify::Category> = (categories.into_iter())
            .map(|category| notify::Category {
                id: category.id,
                buttons: category.buttons,
                reports_dismissal: category.reports_dismissal,
            })
            .collect();
        notify::set_categories(&categories);
    }
    Look {
        silent: notification.silent || notification.urgency == Urgency::Low,
        passive: notification.urgency == Urgency::Low,
        category,
    }
}

/// The program of `view` asked to close its notification `id` of OSC 99.
pub(super) fn close(cx: &AppContext, view: u64, id: &str) {
    close_shown(cx, &format!("{PREFIX}{view}:{id}"));
}

/// Takes notification `identifier` away, telling its program where it asked for that.
fn close_shown(cx: &AppContext, identifier: &str) {
    let Some(asked) = cx.terminals().asks().take(identifier) else {
        return;
    };
    if asked.posted {
        notify::remove(identifier);
    }
    if asked.report_close {
        answer(cx, asked.view, &asked::closed_reply(&asked.id));
    }
}

/// Answers which notifications of `view` still show, as OSC 99 `p=alive` asked under `query`: those the red dot shows
/// and those macOS still shows.
pub(super) fn alive(cx: &AppContext, view: u64, query: String) {
    let dotted: Vec<String> = cx.terminals().asks().dotted(view);
    let back = cx.back();
    notify::delivered(move |delivered| {
        let ids: Vec<String> = dotted
            .iter()
            .chain(&delivered)
            .filter_map(|identifier| asked::program_id(view, identifier))
            .map(str::to_string)
            .collect();
        let (back, reply) = (back.clone(), asked::alive_reply(&query, &ids));
        crate::util::main_soon(move || {
            back.with(|cx| answer(cx, view, &reply));
        });
    });
}

/// The user clicked notification `identifier` of `view`, or one of its buttons, or dismissed it.
fn responded(cx: &AppContext, view: u64, identifier: &str, response: Response) {
    let Some(asked) = cx.terminals().asks().get(identifier) else {
        if response == Response::Opened {
            bring_forward(cx, view);
        }
        return;
    };
    match response {
        Response::Dismissed => {}
        Response::Opened => {
            if asked.report {
                answer(cx, view, &asked::activated_reply(&asked.id, None));
            }
            if asked.focus {
                bring_forward(cx, view);
            }
        }
        Response::Button(number) => {
            if asked.report {
                answer(cx, view, &asked::activated_reply(&asked.id, Some(number)));
            }
        }
    }
    close_shown(cx, identifier);
}

fn answer(cx: &AppContext, view: u64, reply: &str) {
    #[cfg(feature = "selftest")]
    cx.terminals().answers().note(view, reply);
    if let Some(found) = cx.terminals().views().find(view) {
        let bytes = reply.as_bytes().to_vec();
        found.with_session(move |session| session.write(bytes));
    }
}

/// The user looks at the terminal `view` now, which took the keyboard focus: its red dot goes, and with it the
/// notifications only the dot showed.
pub(super) fn seen(cx: &AppContext, view: u64) {
    show_dot(cx, view, false);
}

/// The window tab in front of `controller`'s window, or the window itself, came to the front: its terminals learn
/// whether they show now, which AppKit does not tell them for a native tab, and those the user sees lose their red dot.
pub(crate) fn came_to_front(controller: &WindowController) {
    let window = controller.id().get();
    let cx = controller.context();
    for view in cx.terminals().views().all() {
        if view.window_id().get() == window {
            view.shown();
        }
    }
    for view in cx.terminals().waiting_in(controller.id().get()) {
        if cx.terminals().views().find(view).is_some_and(|found| in_front(&found)) {
            show_dot(cx, view, false);
        }
    }
}

/// The program of `view` reported `progress`, or with `None` that its work ended: its tab and the Dock icon show it.
pub(super) fn reported(cx: &AppContext, view: u64, progress: Option<Progress>) {
    let terminals = cx.terminals();
    if !terminals.set_progress(view, progress) {
        return;
    }
    if let Some((controller, tab)) = tab_of(cx, view) {
        controller.tabs().set_progress(tab, progress.map(Ring::of));
    }
    if let Some(mtm) = MainThreadMarker::new() {
        terminals.show_progress_on_dock(mtm);
    }
}

/// The document `id` of `controller`'s window closes: what its terminal reported goes, from the Dock icon too.
pub(super) fn forget(controller: &WindowController, id: TabId) {
    let terminals = controller.context().terminals();
    if terminals.forget_tab(controller.id().get(), id) {
        terminals.show_progress_on_dock(controller.mtm());
    }
}

/// Whether the user sees `view`: the app in front, its window the key window, and the view not behind another.
fn in_front(view: &TerminalView) -> bool {
    !notify::app_in_background()
        && !view.isHiddenOrHasHiddenAncestor()
        && view.window().is_some_and(|window| window.isKeyWindow())
}

/// Shows the red dot on the tab of `view`, or takes it away together with the notifications only it showed.
fn show_dot(cx: &AppContext, view: u64, waits: bool) {
    if !waits {
        for identifier in cx.terminals().asks().dotted(view) {
            close_shown(cx, &identifier);
        }
    }
    if !cx.terminals().set_waits(view, waits) {
        return;
    }
    if let Some((controller, tab)) = tab_of(cx, view) {
        let status = if waits { AgentStatus::Waiting } else { AgentStatus::Idle };
        controller.tabs().set_status(tab, status);
    }
}

fn tab_of(cx: &AppContext, view: u64) -> Option<(Retained<WindowController>, TabId)> {
    let tab = cx.terminals().tab_of(view)?;
    let controller = cx.windows().get(cx.terminals().views().find(view)?.window_id().get())?;
    Some((controller, tab))
}

/// What names the terminal `view` in its notifications: the title its program set, else its folder from `~`.
fn heading(view: &TerminalView) -> String {
    view.title()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| ide_ui_common::panel::display_path(&view.cwd()))
}

/// What the notification of `view` says: its workspace, its tab as `heading` names it, and the program's own title and
/// text.
fn message(cx: &AppContext, view: u64, notification: &Notification, heading: &str) -> Message {
    let body = text(notification, heading);
    match tab_of(cx, view) {
        Some((controller, _)) => Message {
            title: crate::window::workspaces::title_of(&controller),
            subtitle: heading.to_string(),
            body,
        },
        None => Message {
            title: heading.to_string(),
            subtitle: String::new(),
            body,
        },
    }
}

/// The program's title and text in one line; `heading` where it gave neither.
fn text(notification: &Notification, heading: &str) -> String {
    let title = notification.title.as_deref().filter(|title| !title.is_empty());
    match (title, notification.body.as_str()) {
        (Some(title), "") => title.to_string(),
        (Some(title), body) => format!("{title}: {body}"),
        (None, "") => heading.to_string(),
        (None, body) => body.to_string(),
    }
}

/// Has a click on a terminal's notification, one of its buttons or its dismissal reach the terminal, and notifications
/// show while the app is in front; called once as the app launches, as macOS asks the delegate before it shows one.
pub(crate) fn follow_clicks(cx: &AppContext) {
    let back = cx.back();
    cx.terminals().keep_clicks(move || {
        notify::follow_clicks(move |identifier, response| {
            let Some(view) = asked::view_of(&identifier) else {
                return;
            };
            let back = back.clone();
            crate::util::main_soon(move || {
                back.with(|cx| responded(cx, view, &identifier, response));
            });
        })
    });
}

/// Brings the tab of `view` to the front with the keyboard in the terminal.
fn bring_forward(cx: &AppContext, view: u64) {
    let (Some((controller, tab)), Some(found)) = (tab_of(cx, view), cx.terminals().views().find(view)) else {
        return;
    };
    controller.tabs().select(tab);
    if let Some(window) = found.window() {
        window.makeFirstResponder(Some(&found));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notification(title: Option<&str>, body: &str) -> Notification {
        Notification {
            title: title.map(str::to_string),
            body: body.into(),
            ..Notification::default()
        }
    }

    #[test]
    fn a_notification_says_the_programs_title_and_text_in_one_line() {
        let text = |title, body| text(&notification(title, body), "~/Repos/dango");
        assert_eq!(text(None, "Build done"), "Build done");
        assert_eq!(text(Some("cargo"), "3 failed"), "cargo: 3 failed");
        assert_eq!(text(Some("Done"), ""), "Done");
        assert_eq!(text(None, ""), "~/Repos/dango");
    }

    #[test]
    fn a_notification_that_is_not_urgent_comes_quietly_and_without_buttons_has_no_category() {
        let cx = AppContext::default();
        let low = Notification {
            urgency: Urgency::Low,
            ..notification(None, "done")
        };
        let look_low = look(&cx, &low);
        assert!(look_low.silent && look_low.passive);
        assert_eq!(look_low.category, None);
        let normal = look(&cx, &notification(None, "done"));
        assert!(!normal.silent && !normal.passive);
        let silent = Notification {
            silent: true,
            ..notification(None, "done")
        };
        assert!(look(&cx, &silent).silent);
    }

    fn asked(view: u64, id: &str) -> Asked {
        Asked {
            view,
            id: id.into(),
            focus: false,
            report: false,
            report_close: false,
            posted: false,
        }
    }

    #[test]
    fn a_click_a_button_or_a_dismissal_closes_the_notification_it_answers() {
        let cx = AppContext::default();
        let asks = cx.terminals().asks();
        for response in [Response::Dismissed, Response::Opened, Response::Button(1)] {
            asks.keep("terminal-7:a".into(), asked(7, "a"));
            responded(&cx, 7, "terminal-7:a", response);
            assert!(asks.get("terminal-7:a").is_none(), "{response:?}");
        }
        responded(&cx, 7, "terminal-7:gone", Response::Dismissed);
    }

    #[test]
    fn the_program_closes_its_notification_and_looking_at_the_terminal_takes_the_dotted_ones_away() {
        let cx = AppContext::default();
        let asks = cx.terminals().asks();
        asks.keep("terminal-7:a".into(), asked(7, "a"));
        close(&cx, 7, "a");
        assert!(asks.get("terminal-7:a").is_none());
        asks.keep("terminal-7:b".into(), asked(7, "b"));
        asks.keep("terminal-8:c".into(), asked(8, "c"));
        seen(&cx, 7);
        assert!(asks.get("terminal-7:b").is_none(), "only the red dot showed it");
        assert!(asks.get("terminal-8:c").is_some(), "another terminal's");
        reported(&cx, 99, None);
    }
}
