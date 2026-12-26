//! The object behind the activity view: the target of its toolbar items and buttons, with the popover and the rows it
//! shows. What it does is in `popover`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ide_ui_common::back::Back;
use ide_ui_common::paint;
use ide_ui_common::ui_size;
use ide_ui_common::util::{guarded, ns, set_label};
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadOnly, define_class};
use objc2_app_kit::{NSButton, NSColor, NSPopover, NSToolbarItem};
use objc2_foundation::NSObjectProtocol;

use crate::model::{Action, Line, Section, Shape, Tint};

/// The activity view in the running app, which the agent tabs keep and the app reaches there.
#[derive(Default)]
pub struct State {
    pub(crate) activity: RefCell<Option<Retained<Activity>>>,
}

#[derive(Clone)]
pub(crate) enum Source {
    /// What runs in a workspace, or everywhere, as the app answers it.
    Toolbar(Option<WorkspaceId>),
    /// The list of its owner, such as an agent tab.
    List {
        owner: u64,
        sections: Rc<dyn Fn() -> Vec<Section>>,
    },
}

pub(crate) struct ActivityIvars {
    /// The way back to the state that keeps the view, for work that ends later.
    pub(crate) back: Back<State>,
    /// The items of [`crate::toolbar_item`], one per tab of a workspace's window.
    pub(crate) items: RefCell<Vec<(WorkspaceId, Weak<NSToolbarItem>)>>,
    pub(crate) popover: RefCell<Option<Retained<NSPopover>>>,
    pub(crate) actions: RefCell<Vec<Action>>,
    pub(crate) scheduled: Cell<bool>,
    pub(crate) ticking: Cell<bool>,
    pub(crate) source: RefCell<Option<Source>>,
    /// The rows the popover shows, to change their texts in place.
    pub(crate) shown: RefCell<Option<Shown>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Activity` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEActivity"]
    #[ivars = ActivityIvars]
    pub(crate) struct Activity;

    unsafe impl NSObjectProtocol for Activity {}

    impl Activity {
        #[unsafe(method(ideShowActivity:))]
        fn show_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(workspace) = self.workspace_of(sender) {
                    self.toggle(workspace);
                }
            });
        }

        #[unsafe(method(ideActivityAction:))]
        fn action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                // The rows are built anew each second; the tag of a button replaced while pressed means another action.
                let button = sender.and_then(|s| s.downcast_ref::<NSButton>()).filter(|b| b.window().is_some());
                let tag = button.map_or(-1, |b| b.tag());
                let action = usize::try_from(tag).ok().and_then(|i| self.ivars().actions.borrow().get(i).cloned());
                if let Some(action) = action {
                    action.run();
                    self.all_changed();
                }
            });
        }
    }
);

pub(crate) fn color(tint: Tint) -> Retained<NSColor> {
    match tint {
        Tint::Accent => paint::accent(),
        Tint::Orange => paint::orange(),
        Tint::Secondary => paint::text_muted(),
        Tint::Tertiary => paint::text_faint(),
    }
}

/// The views of a line whose texts change in place.
pub(crate) struct LineViews {
    pub(crate) icon: Retained<objc2_app_kit::NSImageView>,
    pub(crate) title: Retained<objc2_app_kit::NSTextField>,
    pub(crate) detail: Retained<objc2_app_kit::NSTextField>,
    pub(crate) buttons: Vec<(Retained<NSButton>, &'static str)>,
}

impl LineViews {
    pub(crate) fn update(&self, line: &Line) {
        if self.title.stringValue().to_string() != line.title() {
            self.title.setStringValue(&ns(line.title()));
            ui_size::follow_symbol_image(&self.icon, line.symbol(), line.title());
            for (button, title) in &self.buttons {
                set_label(button, Some(&format!("{title}: {}", line.title())));
            }
        }
        if self.detail.stringValue().to_string() != line.detail() {
            self.detail.setStringValue(&ns(line.detail()));
        }
        self.icon.setContentTintColor(Some(&color(line.tint())));
    }
}

/// The rows the popover shows, as they were built.
pub(crate) struct Shown {
    /// The interface size the popover was measured at.
    pub(crate) size: f64,
    pub(crate) shape: Vec<Shape>,
    pub(crate) lines: Vec<LineViews>,
}

impl Shown {
    /// The row and the button of it with the keyboard focus in `window`.
    pub(crate) fn focused(&self, window: &objc2_app_kit::NSWindow) -> Option<(usize, usize)> {
        let focus = window.firstResponder()?;
        let focus: &AnyObject = focus.as_ref();
        self.lines.iter().enumerate().find_map(|(row, line)| {
            line.buttons
                .iter()
                .position(|(button, _)| {
                    let button: &AnyObject = button.as_ref();
                    std::ptr::eq(button, focus)
                })
                .map(|at| (row, at))
        })
    }
}
