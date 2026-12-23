//! The app's account of its memory across sessions (E315): what terminals, images and transfers, agent timelines,
//! editors and their layout and waiting payloads hold, with each kind's peak, read every `READ_EVERY` looks off the
//! main thread; and the answer to the system's memory pressure, which frees the rebuildable data of tabs out of view for
//! long, those out of view longest first. Each tab builds what is in view first once it shows again; history,
//! scrollback, selection and unsaved text are never touched.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_core::memory::held::{Ledger, Part, Reading};
use ide_core::memory::pressure::{self, Level, Unseen};
use ide_ui_agent::AgentKey;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::WindowId;

use crate::context::AppContext;
use crate::leitstand::Back;

/// How often the tabs out of view are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// Every how many looks the account is read, which measures every timeline entry on a worker.
const READ_EVERY: u32 = 5;

/// The account, the tabs out of view and the system's pressure source, in the app context.
#[derive(Default)]
pub(crate) struct Memory {
    ledger: Cell<Ledger>,
    editors: RefCell<Unseen<EditorSerial>>,
    agents: RefCell<Unseen<AgentKey>>,
    workspaces: RefCell<Unseen<WindowId>>,
    watch: RefCell<Option<pressure::Watch>>,
}

impl Memory {
    /// The readings so far: the last, and each kind's peak.
    pub(crate) fn ledger(&self) -> Ledger {
        self.ledger.get()
    }
}

/// Follows the system's memory pressure, looks at the tabs out of view and reads the account, from launch on.
pub(crate) fn start(cx: &Rc<AppContext>) {
    let back = cx.back();
    let watch = pressure::watch(move |level| {
        back.with(|cx| pressed(cx, level));
    });
    cx.memory().watch.replace(Some(watch));
    tick(cx.back(), 1);
}

fn tick(back: Back, n: u32) {
    ide_core::main_after(LOOK_EVERY, move || {
        back.with(|cx| {
            look(cx);
            if n.is_multiple_of(READ_EVERY) {
                read(cx, |_| {});
            }
        });
        tick(back, n.wrapping_add(1));
    });
}

/// The system reported `level`: under pressure the tabs out of view long enough for it give up what they rebuild,
/// and `app.log` notes what the app held at the last reading and after the relief.
fn pressed(cx: &Rc<AppContext>, level: Level) {
    let Some(after) = level.relieve_after() else {
        return;
    };
    let ledger = cx.memory().ledger();
    relieve(cx, after);
    read(cx, move |now| {
        let detail = format!(
            "{level:?}; held {} at the last reading, {now} after relief, peak {:.1} MiB",
            ledger.last(),
            ledger.peak_total() as f64 / (1024.0 * 1024.0)
        );
        let _ = ide_core::lane::DISK.try_run(move || ide_health::app_log::append("memory pressure", &detail));
    });
}

/// Notes which editors and agent tabs are out of view, and forgets those that closed.
fn look(cx: &AppContext) {
    let now = Instant::now();
    let memory = cx.memory();
    let editors = ide_ui_editor::memory::editors(cx.editor());
    let mut unseen = memory.editors.borrow_mut();
    unseen.retain(|serial| editors.iter().any(|view| view.serial() == *serial));
    for view in &editors {
        unseen.observe(view.serial(), ide_ui_editor::memory::seen(view), now);
    }
    let agents = ide_ui_agent::memory::seen(cx.agent());
    let mut unseen = memory.agents.borrow_mut();
    unseen.retain(|key| agents.iter().any(|(open, _)| open == key));
    for (key, seen) in agents {
        unseen.observe(key, seen, now);
    }
    let windows = cx.windows().all();
    let mut unseen = memory.workspaces.borrow_mut();
    unseen.retain(|id| windows.iter().any(|window| window.id() == *id));
    for window in windows {
        unseen.observe(window.id(), !window.workspace().is_away(), now);
    }
}

/// Has every tab out of view for at least `after` give up the data it builds again once it shows: browser tabs their
/// web views, agent tabs their cards, editors their layout records, workspaces off screen the views of their panels;
/// terminals park their surfaces on their own within half a minute. The freed pages go back to the system shortly
/// after.
pub(crate) fn relieve(cx: &AppContext, after: Duration) {
    look(cx);
    let now = Instant::now();
    let memory = cx.memory();
    let due = memory.editors.borrow().due(after, now);
    if !due.is_empty() {
        for view in ide_ui_editor::memory::editors(cx.editor()) {
            if due.contains(&view.serial()) {
                ide_ui_editor::memory::relieve(&view);
                memory.editors.borrow_mut().relieved(view.serial(), now);
            }
        }
    }
    let due = memory.agents.borrow().due(after, now);
    for key in due {
        ide_ui_agent::memory::relieve(cx.agent(), key);
        memory.agents.borrow_mut().relieved(key, now);
    }
    let due = memory.workspaces.borrow().due(after, now);
    for id in due {
        if let Some(window) = cx.windows().get(id.get()) {
            window.folder().release_panels();
        }
        memory.workspaces.borrow_mut().relieved(id, now);
    }
    ide_ui_browser::relieve(cx.browser(), after);
    ide_core::memory::give_back_soon();
}

/// What every open object holds now, gathered on the main thread and summed off it; `then` gets the reading on the
/// main thread once the ledger noted it. With the work lane full, nothing is read until the next look.
pub(crate) fn read(cx: &AppContext, then: impl FnOnce(Reading) + 'static) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let mut parts: Vec<Part> = cx.terminals().views().held();
    parts.extend(ide_ui_agent::memory::held(cx.agent()));
    parts.extend(ide_ui_editor::memory::held(cx.editor()));
    parts.extend(ide_ui_lsp::undo_held(cx.lsp()));
    let back = cx.back();
    let then = dispatch2::MainThreadBound::new(then, mtm);
    let _ = ide_core::lane::WORK.ask(
        move || Reading::of(parts),
        move |reading| {
            let Some(reading) = reading else { return };
            ide_core::main_soon(move || {
                back.with(|cx| {
                    let mut ledger = cx.memory().ledger.get();
                    ledger.record(reading);
                    cx.memory().ledger.set(ledger);
                    if let Some(mtm) = objc2::MainThreadMarker::new() {
                        (then.into_inner(mtm))(reading);
                    }
                });
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_open_tabs_pressure_frees_nothing_and_off_the_main_thread_nothing_is_read() {
        let cx = Rc::new(AppContext::default());
        pressed(&cx, Level::Normal);
        pressed(&cx, Level::Critical);
        relieve(&cx, Duration::ZERO);
        assert!(
            cx.memory()
                .editors
                .borrow()
                .due(Duration::ZERO, Instant::now())
                .is_empty()
        );
        assert!(
            cx.memory()
                .agents
                .borrow()
                .due(Duration::ZERO, Instant::now())
                .is_empty()
        );
        assert_eq!(cx.memory().ledger().peak_total(), 0, "nothing was read");
    }
}
