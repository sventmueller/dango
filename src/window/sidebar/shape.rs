//! How a window's sidebar looks, apart from its views: which panel it shows, whether the panel beside the activity bar
//! is open and how wide. The width of the activity bar, which follows the interface size, comes with each question.

use std::cell::Cell;

use super::PANEL_DEFAULT_WIDTH;
use crate::window::{Panel, activity_bar};

const PANEL_MIN_WIDTH: f64 = 200.0;
const PANEL_MAX_WIDTH: f64 = 560.0;

pub(super) struct Shape {
    panel: Cell<Option<Panel>>,
    open: Cell<bool>,
    /// The width of the panel while it is open.
    width: Cell<f64>,
}

impl Default for Shape {
    fn default() -> Shape {
        Shape {
            panel: Cell::default(),
            open: Cell::default(),
            width: Cell::new(PANEL_DEFAULT_WIDTH),
        }
    }
}

impl Shape {
    /// The panel picked last, whether or not the sidebar shows it.
    pub(super) fn picked(&self) -> Option<Panel> {
        self.panel.get()
    }

    pub(super) fn pick(&self, panel: Panel) {
        self.panel.set(Some(panel));
    }

    /// The panel that shows, if it is open.
    pub(super) fn shown(&self) -> Option<Panel> {
        self.panel.get().filter(|_| self.open.get())
    }

    pub(super) fn is_open(&self) -> bool {
        self.open.get()
    }

    pub(super) fn set_open(&self, open: bool) {
        self.open.set(open);
    }

    pub(super) fn width(&self) -> f64 {
        self.width.get()
    }

    /// Takes the width of the panel from a sidebar `sidebar` wide.
    pub(super) fn take_width(&self, sidebar: f64, activity: f64) {
        self.width
            .set((sidebar - activity).clamp(PANEL_MIN_WIDTH, PANEL_MAX_WIDTH));
    }

    /// Takes the width the user gave a sidebar that is `sidebar` wide now. One not on screen, or narrower than any the
    /// user can drag it to, is not laid out yet and says nothing.
    pub(super) fn follow(&self, sidebar: f64, activity: f64, on_screen: bool) {
        if self.open.get() && on_screen && sidebar > activity + PANEL_MIN_WIDTH - 1.0 {
            self.take_width(sidebar, activity);
        }
    }

    /// The width of the whole sidebar.
    pub(super) fn sidebar_width(&self, activity: f64) -> f64 {
        if self.open.get() {
            activity + self.width.get()
        } else {
            activity
        }
    }

    /// The narrowest and widest the user may drag the whole sidebar to, which stays as it is without an open panel.
    pub(super) fn range(&self, activity: f64) -> (f64, f64) {
        if self.open.get() {
            (activity + PANEL_MIN_WIDTH, activity + PANEL_MAX_WIDTH)
        } else {
            (activity, activity)
        }
    }

    /// The panel that takes the place of the picked one once the symbols of `hidden` are gone, if it has to go.
    pub(super) fn gives_way(&self, hidden: &[Panel]) -> Option<Panel> {
        let picked = self.panel.get().filter(|panel| hidden.contains(panel))?;
        Some(first_shown(picked, hidden))
    }
}

/// `panel` unless its symbol is among `hidden`, else the first panel whose symbol shows.
pub(in crate::window) fn first_shown(panel: Panel, hidden: &[Panel]) -> Panel {
    if !hidden.contains(&panel) {
        return panel;
    }
    // A folder's panels come before the workspaces', which a hidden panel does not give way to.
    let mut candidates = activity_bar::choosable()
        .filter(|p| *p != Panel::Workspaces)
        .chain([Panel::Workspaces]);
    candidates.find(|p| !hidden.contains(p)).unwrap_or(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTIVITY: f64 = 44.0;

    fn open() -> Shape {
        let shape = Shape::default();
        shape.set_open(true);
        shape
    }

    #[test]
    fn a_closed_panel_leaves_the_activity_bar_alone_and_comes_back_as_wide_as_it_was() {
        let shape = open();
        shape.take_width(344.0, ACTIVITY);
        shape.set_open(false);
        assert_eq!(shape.sidebar_width(ACTIVITY), ACTIVITY);
        assert_eq!(shape.range(ACTIVITY), (ACTIVITY, ACTIVITY));
        shape.set_open(true);
        assert_eq!(shape.sidebar_width(ACTIVITY), 344.0);
        assert_eq!(shape.sidebar_width(60.0), 360.0);
    }

    #[test]
    fn a_width_from_elsewhere_stays_in_the_range_the_user_can_drag_to() {
        let shape = open();
        let (narrowest, widest) = shape.range(ACTIVITY);
        shape.take_width(0.0, ACTIVITY);
        assert_eq!(shape.sidebar_width(ACTIVITY), narrowest);
        shape.take_width(5000.0, ACTIVITY);
        assert_eq!(shape.sidebar_width(ACTIVITY), widest);
    }

    #[test]
    fn only_a_sidebar_on_screen_and_laid_out_says_how_wide_the_user_wants_it() {
        let shape = open();
        shape.follow(400.0, ACTIVITY, false);
        shape.follow(ACTIVITY, ACTIVITY, true);
        assert_eq!(shape.width(), PANEL_DEFAULT_WIDTH);
        shape.follow(400.0, ACTIVITY, true);
        assert_eq!(shape.width(), 356.0);
        shape.set_open(false);
        shape.follow(300.0, ACTIVITY, true);
        assert_eq!(shape.width(), 356.0);
    }

    #[test]
    fn a_closed_sidebar_shows_no_panel_but_remembers_the_one_picked() {
        let shape = open();
        shape.pick(Panel::Git);
        assert_eq!(shape.shown(), Some(Panel::Git));
        shape.set_open(false);
        assert_eq!((shape.shown(), shape.picked()), (None, Some(Panel::Git)));
    }

    #[test]
    fn a_panel_whose_symbol_is_hidden_gives_way_to_one_of_the_folders() {
        let shape = open();
        assert_eq!(shape.gives_way(&[Panel::Git]), None);
        shape.pick(Panel::Git);
        assert_eq!(shape.gives_way(&[Panel::Files]), None);
        let next = shape.gives_way(&[Panel::Git]);
        assert!(next.is_some_and(|next| next != Panel::Git && next != Panel::Workspaces));
    }

    #[test]
    fn the_workspaces_show_only_once_no_panel_of_the_folder_is_left() {
        let folders: Vec<Panel> = activity_bar::choosable().filter(|p| *p != Panel::Workspaces).collect();
        assert_eq!(first_shown(Panel::Files, &folders), Panel::Workspaces);
    }
}
