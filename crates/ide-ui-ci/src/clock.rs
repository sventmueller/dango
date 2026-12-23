//! The times the CI list shows, how long ago a run or merge request changed and how long a job runs, kept current in
//! the cells it built instead of building them again.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSTextField, NSUserInterfaceItemIdentification, NSView};
use objc2_foundation::NSString;

use super::model::{Key, PanelState, Phase};
use super::panel::{CiPanel, with_panel};
use ide_ui_common::panel::KeyedTree;
use ide_ui_common::util::{main_after, ns};

/// The identifier of a cell's second line.
pub(super) const DETAIL: &str = "ideCiDetail";
/// The identifier of the value at a cell's end.
pub(super) const VALUE: &str = "ideCiValue";

/// How often the times advance while a job runs, whose duration shows seconds.
const RUNNING_TICK: Duration = Duration::from_secs(1);
/// How often they advance otherwise, when only ages in minutes and more show.
const IDLE_TICK: Duration = Duration::from_secs(30);

/// Which cells show the times as of the last tick, and whether ticks are planned.
#[derive(Default)]
pub(crate) struct Clock {
    /// Counts the ticks that bring the times the rows show up to now.
    tick: Cell<u64>,
    /// The tick each kept cell's times are as of.
    timed: RefCell<HashMap<Key, u64>>,
    /// Whether ticks are planned.
    ticking: Cell<bool>,
}

impl Clock {
    /// Keeps the times of the rows on screen advancing while the list is in view, unless that runs already.
    pub(crate) fn start(&self, panel: &CiPanel) {
        if !self.ticking.replace(true) {
            plan(panel);
        }
    }

    fn tick(&self, panel: &CiPanel) {
        if ide_ui_common::panel::out_of_view(&panel.ui().page) || panel.read().phase != Phase::Ready {
            self.ticking.set(false);
            return;
        }
        self.retime_shown(panel);
        plan(panel);
    }

    fn advance(&self) {
        self.tick.set(self.tick.get() + 1);
    }

    /// Brings the times of the rows on screen up to now; the others catch up when they show again.
    pub(crate) fn retime_shown(&self, panel: &CiPanel) {
        self.advance();
        let outline = &panel.ui().outline;
        let shown = outline.rowsInRect(outline.visibleRect());
        for row in shown.location..shown.location + shown.length {
            let row = row.cast_signed();
            let Some(key) = KeyedTree::key_at(outline, row) else {
                continue;
            };
            if let Some(cell) = outline.viewAtColumn_row_makeIfNecessary(0, row, false) {
                self.retime(panel, &key, &cell);
            }
        }
    }

    /// Notes that the cell of `key` shows the times as of now.
    pub(crate) fn note(&self, key: Key) {
        self.timed.borrow_mut().insert(key, self.tick.get());
    }

    /// Whether the cell of `key` shows times older than the last tick.
    pub(crate) fn is_stale(&self, key: &Key) -> bool {
        self.timed.borrow().get(key) != Some(&self.tick.get())
    }

    /// Forgets which cells show the times as of now, so each brings them up to now the next time it shows.
    pub(crate) fn forget(&self) {
        self.timed.borrow_mut().clear();
        self.advance();
    }

    /// Puts the times of `key`'s row as of now into its `cell`.
    pub(crate) fn retime(&self, panel: &CiPanel, key: &Key, cell: &NSView) {
        self.note(*key);
        if matches!(key, Key::Stage(..) | Key::Step(..)) {
            return;
        }
        let Some(texts) = super::rows::texts(&panel.read(), key) else {
            return;
        };
        let mut moved = false;
        for (id, text) in [(DETAIL, &texts.detail), (VALUE, &texts.value)] {
            if let (Some(field), Some(text)) = (labelled(cell, &ns(id)), text)
                && field.stringValue().to_string() != *text
            {
                field.setStringValue(&ns(text));
                moved = true;
            }
        }
        if moved {
            let spoken = ns(&texts.spoken());
            cell.setAccessibilityLabel(Some(&spoken));
            cell.setToolTip(Some(&spoken));
        }
    }
}

fn plan(panel: &CiPanel) {
    let wait = wait(&panel.read());
    let id = panel.id();
    main_after(wait, move || {
        with_panel(id, |panel| panel.list().clock().tick(panel));
    });
}

/// How long until the times of `state` are said again.
fn wait(state: &PanelState) -> Duration {
    let running = state.runs.iter().any(|r| {
        r.jobs
            .iter()
            .any(|j| j.started.is_some() && j.finished.is_none() && j.state.is_active())
    });
    if running { RUNNING_TICK } else { IDLE_TICK }
}

fn labelled(view: &NSView, id: &NSString) -> Option<Retained<NSTextField>> {
    for sub in view.subviews() {
        if sub.identifier().is_some_and(|own| own.isEqualToString(id)) {
            return sub.downcast::<NSTextField>().ok();
        }
        if let Some(found) = labelled(&sub, id) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_stale_after_each_tick_until_its_times_are_noted_again() {
        let clock = Clock::default();
        let key = Key::Run(1);
        assert!(clock.is_stale(&key), "a cell never timed is stale");
        clock.note(key);
        assert!(!clock.is_stale(&key) && clock.is_stale(&Key::Run(2)));
        clock.advance();
        assert!(clock.is_stale(&key));
        clock.note(key);
        clock.forget();
        assert!(clock.is_stale(&key));
    }

    #[test]
    fn the_times_advance_every_second_only_while_a_job_runs() {
        let mut state = crate::rows::rules::testing::state();
        assert_eq!(wait(&state), RUNNING_TICK);
        for run in &mut state.runs {
            for job in &mut run.jobs {
                job.finished = Some(2);
            }
        }
        assert_eq!(wait(&state), IDLE_TICK);
        assert_eq!(wait(&PanelState::new()), IDLE_TICK);
    }
}
