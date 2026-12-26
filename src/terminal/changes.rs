//! What a terminal reports to the app and what the user opened from it, shown where it belongs: the title on the tab,
//! a dev server in the banner, the bell, notifications and progress on the tab, in macOS and on the Dock icon, a link
//! in the browser tab, a file in the editor, the input field's state on the toolbar's switch.

use std::rc::Rc;

use ide_ui_common::workspace_host::WindowId;
use ide_ui_terminal::{Change, Opened};
use objc2::rc::Retained;
use splat_i18n::t;

use super::signals;
use crate::window::AppContext;

pub(crate) fn changed(cx: &Rc<AppContext>, view: u64, change: Change) {
    let terminals = cx.terminals();
    match change {
        Change::Title(title) => show_title(cx, view, title),
        Change::Directory(folder) => terminals.moved(view, folder, cx.back()),
        Change::Prompt => {
            terminals.prompted(view, cx.back());
            signals::reported(cx, view, None);
        }
        Change::CommandStarted(line) => {
            terminals.started(view, line);
            ide_ui_companion::changed(cx.companion());
        }
        Change::CommandFinished(code) => {
            terminals.finished(view, code);
            ide_ui_companion::changed(cx.companion());
            signals::reported(cx, view, None);
            if let Some(controller) = controller_of(cx, view) {
                crate::window::remote::sync(&controller, ide_ui_remote::Trigger::CommandEnd);
            }
        }
        Change::DevServer(url) => {
            if let Some(banner) = terminals.banner_of(view) {
                banner.show(&url);
            }
        }
        Change::Bell => signals::rang(cx, view),
        Change::Notification(notification) => signals::asked(cx, view, &notification),
        Change::NotificationClose(id) => signals::close(cx, view, &id),
        Change::NotificationsAlive(query) => signals::alive(cx, view, query),
        Change::Progress(progress) => signals::reported(cx, view, progress),
        Change::Exited(_) => signals::reported(cx, view, None),
        Change::Focused => signals::seen(cx, view),
        Change::Field => show_field(cx, view),
        Change::Elsewhere(folder) => moved_there(cx, view, &folder),
        Change::Input | Change::ProgramStatus(_) => {}
    }
}

fn controller_of(cx: &AppContext, view: u64) -> Option<Retained<crate::window::WindowController>> {
    let window = cx.terminals().views().find(view)?.window_id();
    cx.windows().get(window.get())
}

/// The shell of view `view` reported `folder` on another machine (OSC 7): in a remote workspace the terminal is in
/// the folder of the copy that stands for it.
fn moved_there(cx: &AppContext, view: u64, folder: &std::path::Path) {
    let here = controller_of(cx, view)
        .and_then(|controller| crate::window::remote_of(&controller))
        .and_then(|remote| remote.here(folder));
    if let Some(here) = here {
        cx.terminals().moved(view, here, cx.back());
    }
}

/// Shows on the toolbar's switch of view `view`'s window what its input field does now.
fn show_field(cx: &AppContext, view: u64) {
    let window = cx.terminals().views().find(view).map(|v| v.window_id());
    if let Some(controller) = window.and_then(|window| cx.windows().get(window.get())) {
        crate::window::toolbar::show_field(&controller);
    }
}

/// Names the tab of view `view` after `title`, else after the server's tab it shows, else the terminal.
fn show_title(cx: &AppContext, view: u64, title: Option<String>) {
    let (Some(tab), Some(window)) = (
        cx.terminals().tab_of(view),
        cx.terminals().views().find(view).map(|v| v.window_id()),
    ) else {
        return;
    };
    let title = title.or_else(|| cx.server_tabs().title_of(view));
    if let Some(controller) = cx.windows().get(window.get()) {
        controller
            .tabs()
            .set_title(tab, title.as_deref().unwrap_or_else(|| t("Terminal")));
    }
}

/// Shows what the user opened from a terminal of window `window`.
pub(crate) fn opened(cx: &Rc<AppContext>, window: WindowId, what: Opened) {
    let Some(controller) = cx.windows().get(window.get()) else {
        return;
    };
    match what {
        Opened::Url(url) => crate::browser::open_tab(&controller, Some(&url)),
        Opened::File { path, line, column } => crate::remote::open_via_copy(&controller, &path, move |c, path| {
            crate::editor::reveal_position(c.context().editor(), c, path, line, column);
        }),
        Opened::TerminalHere(folder) => super::open_tab(&controller, Some(&folder)),
        Opened::ClosePane(view) => {
            // The view asks from its own context menu, which must not see it go before the menu is done.
            let back = cx.back();
            crate::util::main_soon(move || {
                back.with(|cx| {
                    if let (Some(tab), Some(controller)) = (cx.terminals().tab_of(view), cx.windows().get(window.get()))
                    {
                        controller.tabs().close(tab);
                    }
                });
            });
        }
    }
}
