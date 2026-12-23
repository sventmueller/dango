//! The saved tabs of a window that wait for a frame of their own, and where each belongs among those already open.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::VecDeque;
use std::path::PathBuf;

use ide_layout::{Layout, Node, Tab, WindowTab};

use crate::flag::Raised;
use crate::order::Order;

/// What a restore left to open later: its tabs, whose documents are `I`, and where the window stands as a `P`.
pub struct Waiting<I, P> {
    /// Which restore the scheduled steps belong to; a later restore or a cancel leaves theirs behind.
    round: Cell<u64>,
    /// A tab is being opened, which a save or a finish on demand reaches in the middle of.
    busy: Cell<bool>,
    later: RefCell<Option<Later<I>>>,
    /// Where the window stands until every tab is open and its tab group settled.
    place: Cell<Option<P>>,
    /// The conversation of the saved tab in front when it did not open, which the server may still open.
    lost_front: RefCell<Option<String>>,
}

/// The documents each opened tab of a layout started with, by the tab's index in the layout.
pub type Started<I> = Vec<(usize, Vec<I>)>;

/// What a waiting tab opens with.
#[derive(Clone)]
pub struct Opening {
    pub root: PathBuf,
    pub trusted: bool,
    pub font_size: f64,
}

/// The tabs that wait.
pub struct Later<I> {
    pub opening: Opening,
    /// The tabs still to open, by their index in the layout, in its order.
    pub tabs: VecDeque<(usize, WindowTab)>,
    pub opened: Started<I>,
}

impl<I, P> Default for Waiting<I, P> {
    fn default() -> Waiting<I, P> {
        Waiting {
            round: Cell::default(),
            busy: Cell::default(),
            later: RefCell::default(),
            place: Cell::default(),
            lost_front: RefCell::default(),
        }
    }
}

impl<I: Copy + PartialEq, P: Copy> Waiting<I, P> {
    /// Keeps `later` in place of what waited before; the round its steps belong to.
    pub fn begin(&self, later: Later<I>) -> u64 {
        self.round.set(self.round.get() + 1);
        let before = self.later.replace(Some(later));
        drop(before);
        self.round.get()
    }

    pub fn round(&self) -> u64 {
        self.round.get()
    }

    /// Forgets the waiting tabs and leaves the scheduled steps behind.
    pub fn cancel(&self) {
        self.round.set(self.round.get() + 1);
        let before = self.later.take();
        drop(before);
        self.place.set(None);
    }

    pub fn is_busy(&self) -> bool {
        self.busy.get()
    }

    /// Counts as busy until the guard drops.
    pub fn open(&self) -> Raised<'_> {
        Raised::raise(&self.busy)
    }

    /// Takes the next tab to open with its index in the layout; asked again after the last one, the restore is over.
    pub fn next(&self) -> Option<(usize, WindowTab, Opening)> {
        let mut later = self.later.borrow_mut();
        let state = later.as_mut()?;
        match state.tabs.pop_front() {
            Some((index, saved)) => Some((index, saved, state.opening.clone())),
            None => {
                *later = None;
                None
            }
        }
    }

    /// The tab at `index` of the layout opened with the documents `ids`.
    pub fn opened(&self, index: usize, ids: Vec<I>) {
        if let Some(state) = self.later.borrow_mut().as_mut() {
            state.opened.push((index, ids));
        }
    }

    /// Whether tabs still wait.
    pub fn is_waiting(&self) -> bool {
        self.later.borrow().as_ref().is_some_and(|state| !state.tabs.is_empty())
    }

    /// Whether a waiting tab has a document `shows` accepts.
    pub fn waits_with(&self, shows: impl Fn(&Tab) -> bool) -> bool {
        self.later
            .borrow()
            .as_ref()
            .is_some_and(|state| state.tabs.iter().flat_map(|(_, saved)| saved.documents()).any(shows))
    }

    /// The waiting tabs by their index in the layout, and the documents each opened one started with.
    pub fn tabs(&self) -> (Vec<(usize, WindowTab)>, Started<I>) {
        match self.later.borrow().as_ref() {
            Some(state) => (state.tabs.iter().cloned().collect(), state.opened.clone()),
            None => (Vec::new(), Vec::new()),
        }
    }

    pub fn place(&self) -> Option<P> {
        self.place.get()
    }

    pub fn set_place(&self, place: Option<P>) {
        self.place.set(place);
    }

    /// The window moved to `place`, which tabs still opening leave it at.
    pub fn moved_to(&self, place: P) {
        if self.place.get().is_some() {
            self.place.set(Some(place));
        }
    }

    pub fn set_lost_front(&self, conversation: Option<String>) {
        *self.lost_front.borrow_mut() = conversation;
    }

    pub fn take_lost_front(&self) -> Option<String> {
        self.lost_front.take()
    }
}

/// Beside which of `tabs`, the documents of each open tab in the order of the tab bar, the tab at `index` of the
/// layout goes: after the tabs of the layout's nearest earlier one still open, else before those of the nearest later
/// one; none when no tab the layout `opened` is open.
pub fn place_among<I: PartialEq>(index: usize, opened: &Started<I>, tabs: &[Vec<I>]) -> Option<(usize, Order)> {
    let holds = |tab: &[I], ids: &[I]| tab.iter().any(|id| ids.contains(id));
    let mut before: Vec<_> = opened.iter().filter(|(at, _)| *at < index).collect();
    before.sort_by_key(|(at, _)| Reverse(*at));
    let mut after: Vec<_> = opened.iter().filter(|(at, _)| *at > index).collect();
    after.sort_by_key(|(at, _)| *at);
    let earlier = before
        .iter()
        .find_map(|(_, ids)| tabs.iter().rposition(|tab| holds(tab, ids)));
    earlier.map(|at| (at, Order::After)).or_else(|| {
        let later = after
            .iter()
            .find_map(|(_, ids)| tabs.iter().position(|tab| holds(tab, ids)));
        later.map(|at| (at, Order::Before))
    })
}

/// An open tab as a save finds it: its documents and its panes, none when nothing in it can open again.
pub struct Shown<I> {
    pub documents: Vec<I>,
    pub root: Option<Node>,
}

/// The layout of the open tabs `shown`, in the order of the tab bar, with the tabs still `waiting` where the layout
/// they come from had them among the tabs it `opened`; `selected` is the document in front.
pub fn merged<I: Copy + PartialEq>(
    shown: Vec<Shown<I>>,
    waiting: Vec<(usize, WindowTab)>,
    opened: &Started<I>,
    selected: Option<I>,
) -> Layout {
    let mut layout = Layout::default();
    let mut waiting = waiting.into_iter().peekable();
    for tab in shown {
        let origin = opened
            .iter()
            .find(|(_, started)| started.iter().any(|id| tab.documents.contains(id)))
            .map(|(index, _)| *index);
        if let Some(origin) = origin {
            while let Some((_, saved)) = waiting.next_if(|(index, _)| *index < origin) {
                layout.tabs.push(saved);
            }
        }
        let Some(root) = tab.root else { continue };
        if selected.is_some_and(|selected| tab.documents.contains(&selected)) {
            layout.selected = Some(layout.tabs.len());
        }
        layout.tabs.push(WindowTab { root });
    }
    layout.tabs.extend(waiting.map(|(_, saved)| saved));
    layout
}

#[cfg(test)]
mod tests {
    use ide_layout::Editor;

    use super::*;

    fn ids(numbers: &[u64]) -> Vec<u64> {
        numbers.to_vec()
    }

    fn window_tab(path: &str) -> WindowTab {
        let editor = Tab::new(&Editor { path: path.into() }).unwrap();
        WindowTab {
            root: Node::single(editor),
        }
    }

    fn shown(document: u64, path: &str) -> Shown<u64> {
        Shown {
            documents: ids(&[document]),
            root: Some(window_tab(path).root),
        }
    }

    fn later(paths: &[(usize, &str)], opened: Started<u64>) -> Later<u64> {
        Later {
            opening: Opening {
                root: "/p".into(),
                trusted: true,
                font_size: 13.0,
            },
            tabs: paths.iter().map(|(at, path)| (*at, window_tab(path))).collect(),
            opened,
        }
    }

    fn paths(layout: &Layout) -> Vec<String> {
        let documents = layout.tabs.iter().flat_map(WindowTab::documents);
        documents
            .filter_map(Tab::read::<Editor>)
            .map(|editor| editor.path.display().to_string())
            .collect()
    }

    #[test]
    fn waiting_tabs_open_in_their_order_and_the_restore_ends_after_the_last() {
        let waiting = Waiting::<u64, u8>::default();
        waiting.begin(later(&[(0, "/a"), (2, "/c")], vec![(1, ids(&[5]))]));
        assert!(waiting.is_waiting());
        assert_eq!(waiting.next().map(|(at, ..)| at), Some(0));
        waiting.opened(0, ids(&[6]));
        assert_eq!(waiting.next().map(|(at, ..)| at), Some(2));
        assert!(!waiting.is_waiting());
        assert_eq!(waiting.tabs().1, [(1, ids(&[5])), (0, ids(&[6]))]);
        assert!(waiting.next().is_none());
        assert!(waiting.tabs().1.is_empty());
    }

    #[test]
    fn a_cancel_and_a_new_restore_leave_the_steps_of_the_round_before_behind() {
        let waiting = Waiting::<u64, u8>::default();
        let first = waiting.begin(later(&[(0, "/a")], Vec::new()));
        waiting.set_place(Some(1));
        waiting.cancel();
        assert_ne!(waiting.round(), first);
        assert!(!waiting.is_waiting() && waiting.place().is_none());
        assert_ne!(waiting.begin(later(&[], Vec::new())), first);
    }

    #[test]
    fn only_a_window_whose_place_is_held_takes_a_new_one() {
        let waiting = Waiting::<u64, u8>::default();
        waiting.moved_to(1);
        assert_eq!(waiting.place(), None);
        waiting.set_place(Some(1));
        waiting.moved_to(2);
        assert_eq!(waiting.place(), Some(2));
    }

    #[test]
    fn a_waiting_tab_is_found_by_what_it_shows() {
        let waiting = Waiting::<u64, u8>::default();
        waiting.begin(later(&[(0, "/a")], Vec::new()));
        let shows = |path: &'static str| {
            move |tab: &Tab| {
                tab.read::<Editor>()
                    .is_some_and(|editor| editor.path.as_os_str() == path)
            }
        };
        assert!(waiting.waits_with(shows("/a")));
        assert!(!waiting.waits_with(shows("/b")));
    }

    #[test]
    fn a_tab_goes_after_the_nearest_earlier_one_that_is_still_open() {
        let opened = vec![(0, ids(&[1])), (1, ids(&[2])), (4, ids(&[3]))];
        let bar = [ids(&[9]), ids(&[1]), ids(&[3])];
        assert_eq!(place_among(3, &opened, &bar), Some((1, Order::After)));
    }

    #[test]
    fn a_tab_that_was_spread_over_several_is_followed_as_a_whole() {
        let opened = vec![(0, ids(&[1, 2]))];
        let bar = [ids(&[1]), ids(&[2]), ids(&[9])];
        assert_eq!(place_among(1, &opened, &bar), Some((1, Order::After)));
    }

    #[test]
    fn without_an_earlier_tab_it_goes_before_the_nearest_later_one() {
        let opened = vec![(5, ids(&[3])), (2, ids(&[2]))];
        let bar = [ids(&[9]), ids(&[2]), ids(&[3])];
        assert_eq!(place_among(0, &opened, &bar), Some((1, Order::Before)));
        assert_eq!(place_among(0, &opened, &[ids(&[9])]), None);
    }

    #[test]
    fn a_save_puts_the_waiting_tabs_where_the_layout_had_them() {
        let opened = vec![(1, ids(&[1])), (3, ids(&[2]))];
        let waiting = vec![(0, window_tab("/0")), (2, window_tab("/2")), (4, window_tab("/4"))];
        let layout = merged(vec![shown(1, "/1"), shown(2, "/3")], waiting, &opened, Some(2));
        assert_eq!(paths(&layout), ["/0", "/1", "/2", "/3", "/4"]);
        assert_eq!(layout.selected, Some(3));
    }

    #[test]
    fn a_tab_with_nothing_to_open_again_is_left_out_and_not_selected() {
        let empty = Shown {
            documents: ids(&[1]),
            root: None,
        };
        let layout = merged(vec![empty, shown(2, "/b")], Vec::new(), &Vec::new(), Some(1));
        assert_eq!(paths(&layout), ["/b"]);
        assert_eq!(layout.selected, None);
    }
}
