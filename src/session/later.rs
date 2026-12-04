//! The workspaces that were off screen at the last quit come back after the windows show, one per turn of the main
//! queue, each in its place of its group (E202).

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use dispatch2::MainThreadBound;
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::{Restore, WindowRecord};
use crate::context::AppContext;
use crate::util::{main_on_run_loop, main_soon};
use crate::window::WindowController;

/// The workspaces still to come back, by their place among the windows, and the groups they join.
#[derive(Default)]
pub(super) struct Waiting {
    queue: VecDeque<usize>,
    groups: HashMap<usize, Group>,
}

/// A group whose workspace that shows is back.
struct Group {
    front: Retained<WindowController>,
    /// The name of `front`, which a group of one does not keep.
    name: Option<String>,
    /// The places among the windows of the workspaces of the group that are back.
    placed: Vec<usize>,
}

impl Waiting {
    /// Workspace `index` of `group` comes back later.
    pub(super) fn wait(&mut self, index: usize) {
        self.queue.push_back(index);
    }

    /// `front`, at `index`, is the workspace of `group` that shows.
    pub(super) fn front(
        &mut self,
        group: usize,
        index: usize,
        front: Retained<WindowController>,
        name: Option<String>,
    ) {
        self.groups.insert(
            group,
            Group {
                front,
                name,
                placed: vec![index],
            },
        );
    }
}

/// The places among `windows` of the workspaces that come back at once: of each group the one that showed, else its
/// first.
pub(super) fn fronts(windows: &[WindowRecord]) -> HashSet<usize> {
    let mut fronts: HashMap<usize, usize> = HashMap::new();
    for (index, window) in windows.iter().enumerate() {
        if let Some(group) = window.group {
            let first = *fronts.entry(group).or_insert(index);
            if window.shown && !windows[first].shown {
                fronts.insert(group, index);
            }
        }
    }
    fronts.into_values().collect()
}

/// What the workspaces still to come back need.
pub(super) struct Later {
    pub(super) cx: Rc<AppContext>,
    pub(super) restore: Restore,
    pub(super) windows: Vec<WindowRecord>,
    pub(super) waiting: Waiting,
    /// The machines of the remote workspaces, held until their windows hold them.
    pub(super) remotes: Vec<Rc<ide_ui_remote::Remote>>,
}

/// Puts the waiting workspaces back, one per turn of the main queue; the record of the windows is not written until
/// they are all back, so that a crash before keeps the last run's.
pub(super) fn start(later: Later, mtm: MainThreadMarker) {
    later.cx.session().set_restoring(true);
    next(later, mtm);
}

fn next(later: Later, mtm: MainThreadMarker) {
    if later.waiting.queue.is_empty() {
        finish(later);
        return;
    }
    let later = MainThreadBound::new(later, mtm);
    main_soon(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            step(later.into_inner(mtm), mtm);
        }
    });
}

fn step(mut later: Later, mtm: MainThreadMarker) {
    // A quit keeps the record of the last run, which still holds the workspaces that did not come back.
    if later.cx.session().is_quitting() {
        return;
    }
    let Some(index) = later.waiting.queue.pop_front() else {
        finish(later);
        return;
    };
    let record = &later.windows[index];
    if let Some(group) = record.group.and_then(|group| later.waiting.groups.get_mut(&group))
        && !group.front.is_closed()
    {
        let controller = later.restore.window(&later.cx, mtm, record, true);
        let at = group.placed.iter().filter(|placed| **placed < index).count();
        group.placed.push(index);
        crate::window::workspaces::rejoin(
            &group.front,
            group.name.as_deref(),
            &controller,
            record.name.clone(),
            at,
        );
    }
    next(later, mtm);
}

fn finish(later: Later) {
    let Later {
        cx, restore, remotes, ..
    } = later;
    drop(remotes);
    cx.session().set_restoring(false);
    let files = restore.files;
    if !files.is_empty() {
        main_on_run_loop(move || crate::editor::check_recovered(&files));
    }
    crate::session::changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(group: Option<usize>, shown: bool) -> WindowRecord {
        WindowRecord {
            group,
            shown,
            ..WindowRecord::default()
        }
    }

    #[test]
    fn of_each_group_the_one_that_showed_comes_back_at_once_else_its_first() {
        let windows = [
            member(Some(0), false),
            member(None, false),
            member(Some(0), true),
            member(Some(1), false),
            member(Some(0), false),
            member(Some(1), false),
        ];
        let mut fronts: Vec<usize> = fronts(&windows).into_iter().collect();
        fronts.sort_unstable();
        assert_eq!(fronts, vec![2, 3]);
    }
}
