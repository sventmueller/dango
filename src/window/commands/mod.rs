//! The window's menu commands by area. Each area is a target of its own that holds its window weakly, performs its
//! commands on it and says when each works; the controller hands on to them what it does not answer itself.

mod agents;
mod browser;
mod finding;
mod panels;
mod panes;
pub(in crate::window) mod tabs;
mod terminals;
mod tools;
mod welcome;
mod workspaces;

use std::cell::OnceCell;

use objc2::rc::{Allocated, Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, NSObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, msg_send};
use objc2_app_kit::{NSControl, NSMenuItem};

use super::WindowController;
use crate::util::guarded;

/// The window an area's commands act on.
struct Of(Weak<WindowController>);

impl Of {
    /// Runs `act` on the window unless it is gone.
    fn act(&self, act: impl FnOnce(&WindowController)) {
        guarded((), || {
            if let Some(window) = self.0.load() {
                act(&window);
            }
        });
    }

    /// [`Of::act`] once the window's folder is loaded.
    fn act_when_ready(&self, act: impl FnOnce(&WindowController) + 'static) {
        self.act(|window| window.folder().when_ready(act));
    }
}

/// The target of the commands of one area.
trait Commands: ClassType + DefinedClass<Ivars = Of> + MainThreadOnly + AsRef<AnyObject> {
    /// Whether the area's command `action` of the menu item `item` works in `window` right now; one that switches
    /// something gets its tick.
    fn works(window: &WindowController, action: Sel, item: &NSMenuItem) -> bool {
        let _ = (window, action, item);
        true
    }
}

struct Area {
    class: fn() -> &'static AnyClass,
    make: fn(Of, MainThreadMarker) -> Retained<AnyObject>,
    works: fn(&WindowController, Sel, &NSMenuItem) -> bool,
}

const fn area<T: Commands>() -> Area
where
    T::Super: ClassType,
{
    Area {
        class: T::class,
        make: make::<T>,
        works: T::works,
    }
}

fn make<T: Commands>(of: Of, mtm: MainThreadMarker) -> Retained<AnyObject>
where
    T::Super: ClassType,
{
    let this: Allocated<T> = T::alloc(mtm);
    // SAFETY: Every area derives from NSObject, whose initializer is called once on the newly allocated object.
    let this: Retained<T> = unsafe { msg_send![super(this.set_ivars(of)), init] };
    AsRef::<AnyObject>::as_ref(&*this).retain()
}

const AREAS: [Area; 10] = [
    area::<agents::AgentCommands>(),
    area::<browser::BrowserCommands>(),
    area::<finding::FindingCommands>(),
    area::<panels::PanelCommands>(),
    area::<panes::PaneCommands>(),
    area::<tabs::TabCommands>(),
    area::<terminals::TerminalCommands>(),
    area::<tools::ToolCommands>(),
    area::<welcome::WelcomeCommands>(),
    area::<workspaces::WorkspaceCommands>(),
];

fn area_of(action: Sel) -> Option<usize> {
    if NSObject::class().responds_to(action) {
        return None;
    }
    AREAS.iter().position(|area| (area.class)().responds_to(action))
}

/// The targets of a window's areas, in the order of `AREAS`, made with its first command.
#[derive(Default)]
pub(super) struct Targets(OnceCell<Vec<Retained<AnyObject>>>);

/// Whether an area answers `action`.
pub(super) fn answers(action: Sel) -> bool {
    area_of(action).is_some()
}

/// What performs `action` for `window`; none when no area answers it.
pub(super) fn target(window: &WindowController, action: Sel) -> Option<Retained<AnyObject>> {
    let targets = window.ivars().commands.0.get_or_init(|| {
        let make = |area: &Area| (area.make)(Of(Weak::from(window)), window.mtm());
        AREAS.iter().map(make).collect()
    });
    targets.get(area_of(action)?).cloned()
}

/// Whether the command `action` of `item` works in `window` right now; none when no area answers it.
pub(super) fn works(window: &WindowController, action: Sel, item: &NSMenuItem) -> Option<bool> {
    let area = AREAS.get(area_of(action)?)?;
    Some((area.works)(window, action, item))
}

fn tag_of(sender: Option<&AnyObject>) -> isize {
    let Some(sender) = sender else { return -1 };
    if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
        return item.tag();
    }
    sender.downcast_ref::<NSControl>().map_or(-1, |control| control.tag())
}

#[cfg(test)]
mod tests {
    use objc2::sel;

    use super::*;

    #[test]
    fn each_command_has_one_area_and_what_every_object_answers_has_none() {
        for action in [
            sel!(ideShowPanel:),
            sel!(ideQuickOpen:),
            sel!(ideNewWorkspace:),
            sel!(ideCloseTab:),
            sel!(ideSplitRight:),
            sel!(termClear:),
            sel!(performTextFinderAction:),
            sel!(ideTestRunAll:),
            sel!(ideContainerCommand:),
            sel!(ideBrowserBack:),
            sel!(ideNewClaudeThread:),
            sel!(ideOpenWelcome:),
        ] {
            let areas = AREAS.iter().filter(|area| (area.class)().responds_to(action)).count();
            assert_eq!(areas, 1, "{action}");
            assert!(answers(action), "{action}");
        }
        for other in [sel!(copy), sel!(description), sel!(ideMarkdown:)] {
            assert!(!answers(other), "{other}");
        }
    }

    #[test]
    fn the_window_itself_answers_no_command_of_an_area() {
        for name in [
            sel!(ideCloseTab:),
            sel!(ideNewTerminal:),
            sel!(ideShowPanel:),
            sel!(ideNewBrowser:),
        ] {
            assert!(!WindowController::class().responds_to(name), "{name}");
        }
    }
}
