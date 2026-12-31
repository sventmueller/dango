//! The inspector at the window's trailing edge: an `NSSplitViewItem` of the inspector kind in every window
//! tab, folded away until ⌥⌘I (`ideToggleInspector:`) shows it. Like the sidebar there is one per folder, which moves into
//! the tab in front with its width and whether it shows; the width is read from the item's view controller, as
//! the split view has more subviews than items on macOS 27.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSSplitViewItem, NSView, NSViewController};
use splat_i18n::t;

use super::WindowController;
use super::tabs::TabWindow;
use crate::util::{center_in, pin_edges};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

pub(crate) const MIN_WIDTH: f64 = 220.0;
pub(crate) const MAX_WIDTH: f64 = 520.0;
pub(crate) const DEFAULT_WIDTH: f64 = 280.0;
/// The least the conversation of the central workspace keeps beside the automations, which fold away before that.
const CONVERSATION: f64 = 460.0;

/// Whether an inspector `width` wide leaves too little of the `room` it shares with the documents.
fn is_narrow(room: f64, width: f64) -> bool {
    room < width + CONVERSATION
}

/// The folder's inspector: what it shows, whether it shows and how wide.
pub(crate) struct State {
    content: RefCell<Option<Retained<NSView>>>,
    shown: Cell<bool>,
    width: Cell<f64>,
    /// The window is too narrow for it, as far as anyone looked.
    narrow: Cell<bool>,
    /// It folded away for that, and comes back with the room.
    waits: Cell<bool>,
}

impl Default for State {
    fn default() -> State {
        State {
            content: RefCell::new(None),
            shown: Cell::new(false),
            width: Cell::new(DEFAULT_WIDTH),
            narrow: Cell::new(false),
            waits: Cell::new(false),
        }
    }
}

impl State {
    /// Takes what an inspector `width` wide says: one folded away, not on screen or narrower than any the user can drag
    /// it to has no width of its own to keep.
    fn follow(&self, shown: bool, width: f64, on_screen: bool) {
        self.shown.set(shown);
        if shown && on_screen && width >= MIN_WIDTH - 1.0 {
            self.set_width(width);
        }
    }

    /// Takes what the last save kept, whose width is zero if it kept none.
    fn take_saved(&self, shown: bool, width: f64) {
        self.shown.set(shown);
        if width > 0.0 {
            self.set_width(width);
        }
    }

    /// Takes how much room there is for it and the documents; whether it shows from now on, none where nothing changes.
    /// It changes only as the window gets too narrow or wide enough, so what the user does in between counts.
    fn follow_room(&self, room: f64) -> Option<bool> {
        let narrow = is_narrow(room, self.width.get());
        if self.narrow.replace(narrow) == narrow {
            return None;
        }
        if narrow {
            self.waits.set(self.shown.get());
            return self.shown.get().then_some(false);
        }
        self.waits.take().then_some(true)
    }

    fn set_width(&self, width: f64) {
        self.width.set(width.clamp(MIN_WIDTH, MAX_WIDTH));
    }
}

/// A window tab's inspector item, folded away, and the view the folder's inspector goes into.
pub(super) fn split_item(mtm: MainThreadMarker) -> (Retained<NSSplitViewItem>, Retained<NSView>) {
    let slot = NSView::new(mtm);
    ide_ui_common::ground::lay(&slot, ide_ui_common::ground::Part::Window);
    let controller = NSViewController::new(mtm);
    controller.setView(&slot);
    // A plain item: AppKit paints an inspector item's part of the title bar grey, under the window tabs' bar and its "+".
    let item = NSSplitViewItem::splitViewItemWithViewController(&controller);
    item.setCanCollapse(true);
    // The documents give the inspector its room; the window keeps its size.
    item.setCollapseBehavior(objc2_app_kit::NSSplitViewItemCollapseBehavior::PreferResizingSiblingsWithFixedSplitView);
    item.setCollapsed(true);
    item.setMinimumThickness(MIN_WIDTH);
    item.setMaximumThickness(MAX_WIDTH);
    // Above the documents', so resizing the window resizes them and the inspector keeps its width.
    item.setHoldingPriority(260.0);
    (item, slot)
}

impl TabWindow {
    pub(crate) fn inspector_shown(&self) -> bool {
        !self.inspector.isCollapsed()
    }

    /// The inspector's width now, from its view controller.
    pub(crate) fn inspector_width(&self) -> f64 {
        self.inspector
            .viewController(self.window().mtm())
            .view()
            .frame()
            .size
            .width
    }

    fn adopt_inspector(&self, view: &NSView) {
        // SAFETY: Asking a view for its superview on the main thread, where views live.
        let parent = unsafe { view.superview() };
        if parent.is_some_and(|parent| std::ptr::eq(&*parent, &*self.inspector_slot)) {
            return;
        }
        view.removeFromSuperview();
        for other in self.inspector_slot.subviews().iter() {
            other.removeFromSuperview();
        }
        self.inspector_slot.addSubview(view);
        pin_edges(view, &self.inspector_slot);
    }

    /// Shows or folds the inspector, holding it at `width` until the tab is laid out.
    fn set_inspector(&self, shown: bool, width: f64) {
        if shown {
            self.inspector.setMinimumThickness(width);
            self.inspector.setMaximumThickness(width);
        }
        if self.inspector.isCollapsed() == shown {
            self.inspector.setCollapsed(!shown);
        }
    }

    fn release_inspector(&self) {
        self.inspector.setMinimumThickness(MIN_WIDTH);
        self.inspector.setMaximumThickness(MAX_WIDTH);
    }
}

/// A window's inspector with the state it owns, which every tab of the window shows alike.
pub(crate) struct Inspector<'a> {
    controller: &'a WindowController,
    state: &'a State,
}

impl WindowController {
    pub(crate) fn inspector(&self) -> Inspector<'_> {
        Inspector {
            controller: self,
            state: &self.ivars().inspector,
        }
    }
}

impl Inspector<'_> {
    /// Shows `view` in the folder's inspector, in whichever tab is in front.
    pub(crate) fn set_content(&self, view: &NSView) {
        *self.state.content.borrow_mut() = Some(objc2::Message::retain(view));
        if let Some(tab) = self.controller.tabs().current() {
            tab.adopt_inspector(view);
        }
    }

    /// Shows or folds the inspector, as ⌥⌘I does, in whichever tab is in front.
    pub(crate) fn show(&self, shown: bool) {
        let state = self.state;
        state.shown.set(shown);
        for tab in &self.controller.tabs().all() {
            tab.set_inspector(shown, state.width.get());
        }
        self.controller.later(|controller| {
            for tab in &controller.tabs().all() {
                tab.release_inspector();
            }
        });
    }

    pub(crate) fn toggle(&self) {
        let shown = self
            .controller
            .tabs()
            .current()
            .is_some_and(|tab| tab.inspector_shown());
        self.state.waits.set(false);
        self.show(!shown);
        if self.controller.workspace().is_central() {
            super::frame::save_central_inspector((!shown, self.state.width.get()));
        }
    }

    /// Fills the inspector of the central workspace with the automations, as shown as it was last, in the new `tab`.
    pub(super) fn begin_central(&self, tab: &TabWindow) {
        let state = self.state;
        let (shown, width) = super::frame::central_inspector();
        state.take_saved(shown, width);
        // Not laid out yet, the tab says nothing about its columns.
        let sidebar = super::sidebar::activity_width() + self.controller.sidebar().panel_width();
        if let Some(shown) = state.follow_room(tab.window().frame().size.width - sidebar) {
            state.shown.set(shown);
        }
        self.set_content(&self.controller.context().beyond().central.automations(self.controller));
    }

    /// Folds the automations beside the conversation of the central workspace away in a narrow window, and shows them
    /// again in a wide one.
    pub(super) fn make_room(&self) {
        if !self.controller.workspace().is_central() || self.controller.workspace().is_away() {
            return;
        }
        let Some(tab) = self.controller.tabs().current() else {
            return;
        };
        if !tab.window().isVisible() {
            return;
        }
        let beside = if tab.inspector_shown() {
            tab.inspector_width()
        } else {
            0.0
        };
        if let Some(shown) = self.state.follow_room(tab.content_width() + beside) {
            self.show(shown);
        }
    }

    /// The width and whether it shows, as the tab `tab` had them, for the next tab and the next launch.
    pub(super) fn remember(&self, tab: &TabWindow) {
        self.state
            .follow(tab.inspector_shown(), tab.inspector_width(), tab.window().isVisible());
    }

    /// Moves the folder's inspector into `tab`, which comes to the front, as wide and as shown as it was.
    pub(super) fn follows(&self, tab: &Rc<TabWindow>) {
        let state = self.state;
        let kept = state.content.borrow().clone();
        let content = kept.unwrap_or_else(|| self.empty_inspector());
        tab.adopt_inspector(&content);
        tab.set_inspector(state.shown.get(), state.width.get());
        let window = Retained::as_ptr(&tab.window()) as usize;
        self.controller.later(move |controller| {
            if let Some(tab) = controller.tabs().at(window) {
                tab.release_inspector();
            }
        });
    }

    /// What the inspector says while nothing fills it.
    fn empty_inspector(&self) -> Retained<NSView> {
        let view = NSView::new(self.controller.mtm());
        let state = ide_ui_common::panel::empty_state(
            self.controller.mtm(),
            ide_ui_common::panel::EmptyState {
                symbol: "sidebar.trailing",
                title: t("Inspektor"),
                detail: t("Hier stehen die Variablen des angehaltenen Programms."),
                width: ide_ui_common::style::EXPLANATION_WIDTH,
                semibold: false,
                button: None,
            },
        );
        view.addSubview(&state);
        center_in(&state, &view);
        *self.state.content.borrow_mut() = Some(view.clone());
        view
    }

    /// Takes what the folder's inspector looked like at the last save.
    pub(super) fn set_saved(&self, shown: bool, width: f64) {
        self.state.take_saved(shown, width);
    }

    /// Whether it shows and how wide, for the next launch.
    pub(super) fn saved(&self) -> (bool, f64) {
        if let Some(tab) = self.controller.tabs().current() {
            self.remember(&tab);
        }
        let state = self.state;
        (state.shown.get() || state.waits.get(), state.width.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_inspector_keeps_the_width_it_had() {
        let state = State::default();
        state.follow(true, 300.0, true);
        state.follow(false, 0.0, true);
        assert_eq!((state.shown.get(), state.width.get()), (false, 300.0));
    }

    #[test]
    fn one_not_laid_out_on_screen_says_nothing_about_its_width() {
        let state = State::default();
        state.follow(true, 300.0, false);
        state.follow(true, 10.0, true);
        assert_eq!((state.shown.get(), state.width.get()), (true, DEFAULT_WIDTH));
    }

    #[test]
    fn the_automations_fold_in_a_narrow_window_and_come_back_in_a_wide_one() {
        let state = State::default();
        state.take_saved(true, 280.0);
        assert_eq!(state.follow_room(900.0), None);
        assert_eq!(state.follow_room(700.0), Some(false));
        state.shown.set(false);
        assert_eq!(state.follow_room(690.0), None);
        assert_eq!(state.follow_room(900.0), Some(true));
    }

    #[test]
    fn what_the_user_folded_stays_so_and_what_they_opened_in_a_narrow_window_too() {
        let state = State::default();
        state.take_saved(false, 280.0);
        assert_eq!(state.follow_room(700.0), None);
        assert_eq!(state.follow_room(900.0), None);
        assert_eq!(state.follow_room(700.0), None);
        state.shown.set(true);
        assert_eq!(state.follow_room(680.0), None);
    }

    #[test]
    fn a_save_without_a_width_leaves_the_usual_one_and_a_strange_one_is_brought_into_range() {
        let state = State::default();
        state.take_saved(true, 0.0);
        assert_eq!((state.shown.get(), state.width.get()), (true, DEFAULT_WIDTH));
        state.take_saved(false, 9000.0);
        assert_eq!((state.shown.get(), state.width.get()), (false, MAX_WIDTH));
    }
}
