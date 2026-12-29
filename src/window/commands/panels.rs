//! Showing and hiding the window's panels, its inspector and the symbols of the activity bar.

use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, sel};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenuItem};

use super::{Commands, Of, tag_of};
use crate::window::{Panel, WindowController, activity_bar, toggle_activity_symbol};

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `PanelCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPanelCommands"]
    #[ivars = Of]
    pub(super) struct PanelCommands;

    impl PanelCommands {
        #[unsafe(method(ideShowPanel:))]
        fn show_panel(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(panel) = Panel::from_tag(tag_of(sender)) {
                    window.sidebar().reveal_panel(panel);
                    // From the keyboard the focus follows, since Tab cannot leave an editor or a terminal; into the
                    // search it follows a click too, as typing is what the search is opened for.
                    let from_menu = sender.is_some_and(|sender| sender.downcast_ref::<NSMenuItem>().is_some());
                    if from_menu || panel == Panel::Search {
                        window.sidebar().focus_panel();
                    }
                }
            });
        }

        #[unsafe(method(ideToggleActivitySymbol:))]
        fn toggle_activity_symbol(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(panel) = Panel::from_tag(tag_of(sender)) {
                    toggle_activity_symbol(window.context(), panel);
                }
            });
        }

        #[unsafe(method(ideToggleInspector:))]
        fn toggle_inspector(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.inspector().toggle());
        }
    }
);

impl Commands for PanelCommands {
    fn works(window: &WindowController, action: Sel, item: &NSMenuItem) -> bool {
        if action == sel!(ideShowPanel:) {
            let (panel, current) = (Panel::from_tag(item.tag()), window.sidebar().shown_panel());
            tick(item, panel == current && current.is_some());
            return !panel.is_some_and(|panel| window.workspace().lacks(panel));
        }
        if action == sel!(ideToggleActivitySymbol:) {
            let hidden = activity_bar::hidden();
            if Panel::from_tag(item.tag()).is_some_and(|panel| window.workspace().lacks(panel)) {
                tick(item, false);
                return false;
            }
            let shown = Panel::from_tag(item.tag()).filter(|panel| !hidden.contains(panel));
            tick(item, shown.is_some());
            return shown.is_none_or(|panel| activity_bar::may_hide(panel, &hidden));
        }
        true
    }
}

fn tick(item: &NSMenuItem, on: bool) {
    item.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}
