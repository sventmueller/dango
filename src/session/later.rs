//! The workspaces that were off screen at the last quit come back after the windows show, one per turn of the main
//! queue, each in its place of its group (E202); their rows show in the workspaces panel from the start.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use dispatch2::MainThreadBound;
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::{Restore, WindowRecord};
use crate::context::AppContext;
use crate::util::{main_on_run_loop, main_soon};
use crate::window::WindowController;
use crate::window::workspaces::Coming;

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
    later.cx.workspaces().expect(coming(&later));
    for group in later.waiting.groups.values() {
        crate::window::workspaces::refresh(&group.front);
    }
    next(later, mtm);
}

/// The rows of the workspaces still to come back, each at its place among all workspaces of its group.
fn coming(later: &Later) -> Vec<Coming> {
    let untitled = splat_i18n::t("Ohne Ordner");
    later
        .waiting
        .queue
        .iter()
        .filter_map(|&index| {
            let record = &later.windows[index];
            let group = record.group?;
            let front = later.waiting.groups.get(&group)?;
            Some(Coming {
                front: front.front.id(),
                slot: later.windows[..index]
                    .iter()
                    .filter(|other| other.group == Some(group))
                    .count(),
                id: Coming::id_of(index),
                title: ide_workspaces::windows::title(record.name.as_deref(), record.project.as_deref(), untitled),
                folder: record.project.clone(),
            })
        })
        .collect()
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
    let wanted = later.cx.workspaces().take_wanted();
    let asked = wanted.and_then(|id| later.waiting.queue.iter().position(|&index| Coming::id_of(index) == id));
    let queue = &mut later.waiting.queue;
    let picked = match asked {
        Some(at) => queue.remove(at),
        None => queue.pop_front(),
    };
    let Some(index) = picked else {
        finish(later);
        return;
    };
    later.cx.workspaces().arrived(Some(Coming::id_of(index)));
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
        if asked.is_some() {
            crate::window::workspaces::show(&controller);
        }
    }
    next(later, mtm);
}

fn finish(later: Later) {
    let Later {
        cx, restore, remotes, ..
    } = later;
    drop(remotes);
    cx.workspaces().arrived(None);
    cx.session().set_restoring(false);
    let files = restore.files;
    if !files.is_empty() {
        main_on_run_loop(move || crate::editor::check_recovered(&files));
    }
    crate::session::changed();
    crate::server_tabs::follow_all(&cx);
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
