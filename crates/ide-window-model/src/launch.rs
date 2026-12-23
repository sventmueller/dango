//! The order in which a launch brings back what does not show at once: the tabs of a layout after the one in front, and
//! the workspaces of a group after the one that shows (E202).

use std::collections::{HashMap, VecDeque};

use ide_layout::{Layout, Node, WindowTab};

use crate::record::WindowRecord;

/// Which tabs of `layout` open at once, by their index: the one in front, those `now` asks for, and all of them where
/// one is split. The others follow after the first frame.
pub fn at_once(layout: &Layout, now: impl Fn(&WindowTab) -> bool) -> Vec<bool> {
    let front = layout.selected.unwrap_or(0);
    let split = layout.tabs.iter().any(|tab| matches!(tab.root, Node::Split { .. }));
    (layout.tabs.iter().enumerate())
        .map(|(index, tab)| split || index == front || now(tab))
        .collect()
}

/// How a recorded editor comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comes {
    /// The layout opened it already.
    Open,
    /// From the copy a crash left.
    Copy,
    /// The layout opens it later.
    Later,
    /// From its file.
    File,
}

/// How an editor comes back that is `open` already, has a `copy` that can be read, or waits in the layout until `later`.
pub fn comes(open: bool, copy: impl FnOnce() -> bool, later: impl FnOnce() -> bool) -> Comes {
    if open {
        Comes::Open
    } else if copy() {
        Comes::Copy
    } else if later() {
        Comes::Later
    } else {
        Comes::File
    }
}

/// The place in its group of the workspace that shows, from whether each showed at the last quit and is on screen now:
/// the one that showed, else the first.
pub fn front_of_group(members: &[(bool, bool)]) -> Option<usize> {
    let shown = members.iter().position(|(shown, on_screen)| *shown && *on_screen);
    shown.or((!members.is_empty()).then_some(0))
}

/// The workspaces still to come back, by their place among the recorded windows, and the groups they join; `F` is the
/// window of a group that is back.
pub struct Returning<F> {
    queue: VecDeque<usize>,
    groups: HashMap<usize, Group<F>>,
}

/// A group whose workspace that shows is back.
struct Group<F> {
    front: F,
    /// The name of `front`, which a group of one does not keep.
    name: Option<String>,
    /// The places among the windows of the workspaces of the group that are back.
    placed: Vec<usize>,
}

impl<F> Default for Returning<F> {
    fn default() -> Returning<F> {
        Returning {
            queue: VecDeque::new(),
            groups: HashMap::new(),
        }
    }
}

impl<F> Returning<F> {
    /// Workspace `index` comes back later.
    pub fn wait(&mut self, index: usize) {
        self.queue.push_back(index);
    }

    /// `front`, named `name` and at `index`, is the workspace of `group` that shows.
    pub fn front(&mut self, group: usize, index: usize, front: F, name: Option<String>) {
        let placed = vec![index];
        self.groups.insert(group, Group { front, name, placed });
    }

    pub fn fronts(&self) -> impl Iterator<Item = &F> {
        self.groups.values().map(|group| &group.front)
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// The workspaces still to come back in a group that is there, each with the group's front and its place among all
    /// workspaces of the group in `windows`.
    pub fn coming(&self, windows: &[WindowRecord]) -> Vec<(usize, &F, usize)> {
        (self.queue.iter())
            .filter_map(|&index| {
                let group = windows[index].group?;
                let before = windows[..index].iter().filter(|other| other.group == Some(group));
                Some((index, &self.groups.get(&group)?.front, before.count()))
            })
            .collect()
    }

    /// The workspace that comes back now, with whether it is the one `wanted`, which goes before the others.
    pub fn next(&mut self, wanted: impl Fn(usize) -> bool) -> Option<(usize, bool)> {
        match self.queue.iter().position(|&index| wanted(index)) {
            Some(at) => self.queue.remove(at).map(|index| (index, true)),
            None => self.queue.pop_front().map(|index| (index, false)),
        }
    }

    /// The front of `group` with its name, if it is back.
    pub fn group(&self, group: usize) -> Option<(&F, Option<&str>)> {
        let group = self.groups.get(&group)?;
        Some((&group.front, group.name.as_deref()))
    }

    /// Workspace `index` is back in `group`: its place among those of the group that are.
    pub fn place(&mut self, group: usize, index: usize) -> usize {
        let Some(group) = self.groups.get_mut(&group) else {
            return 0;
        };
        let at = group.placed.iter().filter(|placed| **placed < index).count();
        group.placed.push(index);
        at
    }
}

#[cfg(test)]
mod tests {
    use ide_layout::Pane;

    use super::*;

    fn tab(root: Node) -> WindowTab {
        WindowTab { root }
    }

    fn pane() -> Node {
        Node::Pane(Pane {
            documents: Vec::new(),
            selected: 0,
        })
    }

    fn layout(tabs: Vec<WindowTab>, selected: Option<usize>) -> Layout {
        Layout { tabs, selected }
    }

    #[test]
    fn the_tab_in_front_and_those_a_crash_left_copies_of_open_at_once() {
        let layout = layout(vec![tab(pane()), tab(pane()), tab(pane())], Some(1));
        assert_eq!(at_once(&layout, |_| false), [false, true, false]);
        assert_eq!(at_once(&layout, |_| true), [true, true, true]);
        let first = Layout {
            selected: None,
            ..layout
        };
        assert_eq!(at_once(&first, |_| false), [true, false, false]);
    }

    #[test]
    fn every_tab_opens_at_once_beside_a_split_one() {
        let split = Node::Split {
            side_by_side: true,
            children: vec![pane(), pane()],
            shares: vec![0.5, 0.5],
        };
        let layout = layout(vec![tab(pane()), tab(split)], Some(0));
        assert_eq!(at_once(&layout, |_| false), [true, true]);
    }

    #[test]
    fn an_editor_comes_back_from_its_copy_before_its_file_and_only_once() {
        assert_eq!(comes(true, || true, || true), Comes::Open);
        assert_eq!(comes(false, || true, || true), Comes::Copy);
        assert_eq!(comes(false, || false, || true), Comes::Later);
        assert_eq!(comes(false, || false, || false), Comes::File);
    }

    #[test]
    fn a_group_shows_what_it_showed_or_its_first_workspace() {
        assert_eq!(front_of_group(&[(false, true), (true, true)]), Some(1));
        assert_eq!(front_of_group(&[(false, true), (true, false)]), Some(0));
        assert_eq!(front_of_group(&[]), None);
    }

    fn windows(groups: &[Option<usize>]) -> Vec<WindowRecord> {
        (groups.iter())
            .map(|group| WindowRecord {
                group: *group,
                ..WindowRecord::default()
            })
            .collect()
    }

    /// Windows 0, 1 and 3 are one group whose front, 1, is back; window 2 is of a group that did not come back.
    fn returning() -> (Returning<&'static str>, Vec<WindowRecord>) {
        let mut returning = Returning::default();
        returning.wait(0);
        returning.front(7, 1, "front", Some("Work".into()));
        returning.wait(2);
        returning.wait(3);
        (returning, windows(&[Some(7), Some(7), Some(8), Some(7)]))
    }

    #[test]
    fn the_rows_of_what_is_to_come_have_their_places_among_the_whole_group() {
        let (returning, windows) = returning();
        assert_eq!(returning.coming(&windows), [(0, &"front", 0), (3, &"front", 2)]);
        assert_eq!(returning.group(7), Some((&"front", Some("Work"))));
        assert_eq!(returning.group(8), None);
    }

    #[test]
    fn workspaces_come_back_in_order_but_the_one_asked_for_first_each_at_its_place() {
        let (mut returning, _) = returning();
        assert_eq!(returning.next(|index| index == 3), Some((3, true)));
        assert_eq!(returning.place(7, 3), 1, "after the front, the only one back");
        assert_eq!(returning.next(|_| false), Some((0, false)));
        assert_eq!(returning.place(7, 0), 0, "before the front");
        assert_eq!(
            returning.next(|index| index == 3),
            Some((2, false)),
            "it is back already"
        );
        assert_eq!(returning.next(|_| false), None);
        assert!(returning.is_empty());
    }
}
