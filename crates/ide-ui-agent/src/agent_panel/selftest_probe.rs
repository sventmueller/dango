//! What the self-test reads from and does with the parts of `mod.rs`, kept out of its production code.

use super::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSStackView, NSView};

/// The configuration folder of Claude Code, where it keeps its sessions.
pub fn claude_config_dir() -> std::path::PathBuf {
    ide_session::history::config_dir(&crate::thread_records::environment())
}

fn panel_of(controller: &(impl AsWorkspace + ?Sized)) -> Option<Rc<AgentPanel>> {
    crate::host::state().agent_panels.of(&controller.as_workspace())
}

/// The panel of `controller` with its lists read again.
fn reloaded(controller: &(impl AsWorkspace + ?Sized)) -> Option<Rc<AgentPanel>> {
    let panel = panel_of(controller)?;
    panel.reload(&crate::host::state());
    Some(panel)
}

/// The quiet texts of the session rows of `controller`'s panel, for the self-test.
pub fn session_details(controller: &(impl AsWorkspace + ?Sized)) -> Vec<String> {
    reloaded(controller).map_or_else(Vec::new, |panel| panel.sessions_source.session_details())
}

/// The context menu of row `row` of the session list of `controller`'s panel, for the self-test.
pub fn session_menu(controller: &(impl AsWorkspace + ?Sized), row: isize) -> Option<Retained<objc2_app_kit::NSMenu>> {
    let panel = reloaded(controller)?;
    panel.sessions_source.context_menu(row)
}

/// Opens the session of row `row` of `controller`'s panel, as a click does, for the self-test.
pub fn open_session_row(controller: &(impl AsWorkspace + ?Sized), row: usize) {
    if let Some(panel) = panel_of(controller) {
        panel.sessions_source.open_row(row);
    }
}

pub struct Inspection {
    /// The rows top to bottom: "AI" or "CLI", whether the session is open, and its title.
    pub rows: Vec<(&'static str, bool, String)>,
    /// The titles of the "new session" menu.
    pub new_session: Vec<String>,
    /// Whether the panel says the folder has no session yet.
    pub empty_state: bool,
}

/// In the panel's coordinates, where the content of each row of the list begins and where it ends.
pub fn edges(controller: &(impl AsWorkspace + ?Sized)) -> Option<Vec<(f64, f64)>> {
    let panel = reloaded(controller)?;
    panel.view.layoutSubtreeIfNeeded();
    let frame = |view: &NSView| view.convertRect_toView(view.bounds(), Some(&panel.view));
    let mut rows = Vec::new();
    for row in 0..panel.sessions.numberOfRows() {
        let Some(cell) = panel.sessions.viewAtColumn_row_makeIfNecessary(0, row, true) else {
            continue;
        };
        cell.layoutSubtreeIfNeeded();
        let views = cell
            .subviews()
            .iter()
            .find_map(|view| view.downcast::<NSStackView>().ok())
            .map(|stack| stack.arrangedSubviews());
        if let Some((first, last)) = views.and_then(|v| v.firstObject().zip(v.lastObject())) {
            let last = frame(&last);
            rows.push((frame(&first).origin.x, last.origin.x + last.size.width));
        }
    }
    Some(rows)
}

/// The titles of the session rows in `controller`'s panel as they are, without the reload of [`inspect`].
pub fn shown_titles(controller: &(impl AsWorkspace + ?Sized)) -> Vec<String> {
    let rows = panel_of(controller).map(|panel| panel.sessions_source.rows());
    rows.unwrap_or_default()
        .into_iter()
        .map(|(_, _, title)| title)
        .collect()
}

/// What the self-test reads from the agents panel of `controller`'s window.
pub fn inspect(controller: &(impl AsWorkspace + ?Sized)) -> Option<Inspection> {
    let panel = reloaded(controller)?;
    Some(Inspection {
        rows: panel.sessions_source.rows(),
        new_session: panel.agents.menu_titles(),
        empty_state: !panel.empty.isHidden(),
    })
}

/// Whether the user bookmarked the thread `id`, as far as the bookmarks were read; they are read on first asking.
pub fn is_bookmarked(id: &ide_thread::ThreadId) -> bool {
    is_bookmarked_in(&crate::host::state(), id)
}
