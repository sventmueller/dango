//! Where a folder's window is and how its sidebar looks, kept in the defaults for the next time the folder opens; a
//! folder that opens for the first time takes what the window saved last had.

use std::path::Path;

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSScreen, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSUserDefaults};

use super::{Panel, WindowController, tabs};
use crate::util::ns;

/// The name the window saved last is also kept under, for a folder without a name of its own.
const LAST: &str = "ProjectWindow Last";
/// The name the inspector of the central workspace is kept under, which begins shown, unlike that of a folder.
const CENTRAL: &str = "ProjectWindow Central";
/// How far a window that takes the last frame moves off a window already there.
const CASCADE: f64 = 22.0;

/// How the sidebar of a window looked when it was saved.
pub(crate) struct Sidebar {
    pub(crate) panel: Panel,
    /// Whether the panel beside the activity bar showed.
    pub(crate) open: bool,
    /// Whether the whole sidebar was folded away.
    pub(crate) collapsed: bool,
}

fn key(kind: &str, name: &str) -> Retained<NSString> {
    ns(&format!("{kind} {name}"))
}

/// The name of the folder's own values if it has them, else of the window saved last, else none.
fn saved_name(name: &str) -> Option<String> {
    let defaults = NSUserDefaults::standardUserDefaults();
    [name, LAST]
        .into_iter()
        .find(|name| defaults.objectForKey(&key("Sidebar", name)).is_some())
        .map(str::to_string)
}

impl Default for Sidebar {
    fn default() -> Sidebar {
        Sidebar {
            panel: Panel::Files,
            open: true,
            collapsed: false,
        }
    }
}

struct Saved<'a> {
    window: &'a NSWindow,
    panel: Option<Panel>,
    open: bool,
    collapsed: bool,
    /// Of the whole sidebar.
    sidebar_width: f64,
    inspector: (bool, f64),
    central: bool,
}

/// Keeps whether an inspector shows and how wide it is, under `name`.
fn save_inspector(name: &str, (shown, width): (bool, f64)) {
    let defaults = NSUserDefaults::standardUserDefaults();
    defaults.setBool_forKey(shown, &key("Inspector open", name));
    defaults.setDouble_forKey(width, &key("Inspector", name));
}

/// Keeps the inspector of the central workspace, which every window shows alike.
pub(super) fn save_central_inspector(inspector: (bool, f64)) {
    save_inspector(CENTRAL, inspector);
}

/// Whether the inspector of the central workspace showed and how wide it was, zero where nothing was kept.
pub(super) fn central_inspector() -> (bool, f64) {
    let defaults = NSUserDefaults::standardUserDefaults();
    let open = key("Inspector open", CENTRAL);
    let shown = defaults.objectForKey(&open).is_none() || defaults.boolForKey(&open);
    (shown, defaults.doubleForKey(&key("Inspector", CENTRAL)))
}

/// The values kept for the window of one folder.
pub(super) struct Kept {
    name: String,
}

impl Kept {
    pub(super) fn of(project: Option<&Path>) -> Kept {
        Kept {
            name: match project {
                Some(path) => format!("ProjectWindow {}", path.display()),
                None => "ProjectWindow".into(),
            },
        }
    }

    /// How wide the whole sidebar was, and whether the inspector showed and how wide it was.
    pub(super) fn widths(&self) -> Option<(f64, (bool, f64))> {
        let name = saved_name(&self.name)?;
        let defaults = NSUserDefaults::standardUserDefaults();
        let inspector = (
            defaults.boolForKey(&key("Inspector open", &name)),
            defaults.doubleForKey(&key("Inspector", &name)),
        );
        Some((defaults.doubleForKey(&key("Sidebar", &name)), inspector))
    }

    /// How the sidebar looked when the window of this folder, or else the window saved last, was saved.
    pub(super) fn sidebar(&self) -> Sidebar {
        let Some(name) = saved_name(&self.name) else {
            return Sidebar::default();
        };
        let defaults = NSUserDefaults::standardUserDefaults();
        let panel = defaults.integerForKey(&key("Panel", &name));
        let open = key("Panel open", &name);
        Sidebar {
            panel: Panel::from_tag(panel).unwrap_or(Panel::Files),
            open: defaults.objectForKey(&open).is_none() || defaults.boolForKey(&open),
            collapsed: defaults.boolForKey(&key("Sidebar collapsed", &name)),
        }
    }

    /// Puts `window` where it was for the folder, else where the window saved last was, a step aside if one of the
    /// windows with their top left corners at `others` is there, else at its default size in the middle; a frame no
    /// screen shows any more moves onto the main one.
    pub(super) fn place(&self, window: &NSWindow, others: impl FnOnce() -> Vec<NSPoint>) {
        if !window.setFrameUsingName(&ns(&self.name)) {
            if window.setFrameUsingName(&ns(LAST)) {
                window.setFrame_display(aside(window.frame(), &others()), false);
            } else {
                window.setContentSize(tabs::default_size());
                window.center();
            }
        }
        keep_on_screen(window);
    }

    /// Keeps `saved` for the folder and as the last window's.
    fn save(&self, saved: &Saved) {
        let defaults = NSUserDefaults::standardUserDefaults();
        if saved.central {
            save_central_inspector(saved.inspector);
        }
        for name in [self.name.as_str(), LAST] {
            if !saved.central {
                save_inspector(name, saved.inspector);
            }
            saved.window.saveFrameUsingName(&ns(name));
            defaults.setDouble_forKey(saved.sidebar_width, &key("Sidebar", name));
            if let Some(panel) = saved.panel {
                defaults.setInteger_forKey(panel.tag(), &key("Panel", name));
            }
            defaults.setBool_forKey(saved.open, &key("Panel open", name));
            defaults.setBool_forKey(saved.collapsed, &key("Sidebar collapsed", name));
        }
    }
}

/// Keeps where `controller`'s window is and how its sidebar looks, for the next time the folder opens, and as the last
/// window's for a folder that opens for the first time.
pub(super) fn save(controller: &WindowController) {
    // Off screen a workspace has the place of its group, not one of its own.
    if controller.workspace().is_away() {
        return;
    }
    let Some(tab) = controller.tabs().current() else { return };
    let sidebar = controller.sidebar();
    sidebar.remember_width(&tab);
    Kept::of(controller.folder().project().as_deref()).save(&Saved {
        window: &tab.window(),
        inspector: controller.inspector().saved(),
        sidebar_width: super::sidebar::activity_width() + sidebar.panel_width(),
        panel: sidebar.picked_panel(),
        open: sidebar.panel_open(),
        collapsed: tab.sidebar_collapsed(),
        central: controller.workspace().is_central(),
    });
}

/// The top left corners of the app's windows in front but `window`.
pub(super) fn corners_beside(cx: &crate::window::AppContext, window: &NSWindow) -> Vec<NSPoint> {
    cx.windows()
        .all()
        .iter()
        .filter_map(|controller| controller.window())
        .filter(|other| !std::ptr::eq(&**other, window))
        .map(|other| top_left(other.frame()))
        .collect()
}

/// `frame` moved down and right while a window has its top left corner at the same of `others`.
fn aside(mut frame: NSRect, others: &[NSPoint]) -> NSRect {
    while others.iter().any(|other| near(*other, top_left(frame))) {
        frame.origin.x += CASCADE;
        frame.origin.y -= CASCADE;
    }
    frame
}

fn top_left(frame: NSRect) -> NSPoint {
    NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height)
}

fn near(a: NSPoint, b: NSPoint) -> bool {
    (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0
}

/// The part of `frame` the user can grab to move the window.
fn title_bar(frame: NSRect) -> NSRect {
    NSRect::new(
        NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height - 30.0),
        NSSize::new(frame.size.width, 30.0),
    )
}

/// Moves `window` onto the main screen, at most as large as it, when no screen shows its title bar.
fn keep_on_screen(window: &NSWindow) {
    let frame = window.frame();
    let title_bar = title_bar(frame);
    let shown = NSScreen::screens(window.mtm())
        .iter()
        .any(|screen| objc2_foundation::NSIntersectsRect(screen.visibleFrame(), title_bar));
    if shown {
        return;
    }
    let Some(main) = NSScreen::mainScreen(window.mtm()) else {
        return;
    };
    window.setFrame_display(within(frame.size, main.visibleFrame()), false);
    window.center();
}

/// A frame of `size`, at most as large as `visible`, in its corner.
fn within(size: NSSize, visible: NSRect) -> NSRect {
    let size = NSSize::new(size.width.min(visible.size.width), size.height.min(visible.size.height));
    NSRect::new(visible.origin, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    #[test]
    fn a_window_steps_aside_until_no_other_starts_where_it_does() {
        let at = frame(100.0, 100.0, 800.0, 600.0);
        assert_eq!(aside(at, &[]), at);
        let others = [NSPoint::new(100.0, 700.0), NSPoint::new(122.4, 677.6)];
        assert_eq!(aside(at, &others), frame(144.0, 56.0, 800.0, 600.0));
    }

    #[test]
    fn windows_of_other_heights_are_told_apart_by_their_top_left_corner() {
        let at = frame(0.0, 0.0, 800.0, 600.0);
        assert_eq!(aside(at, &[top_left(frame(0.0, 0.0, 800.0, 500.0))]), at);
        assert_ne!(aside(at, &[top_left(frame(0.0, 100.0, 800.0, 500.0))]), at);
    }

    #[test]
    fn the_title_bar_is_the_top_of_the_frame() {
        assert_eq!(
            title_bar(frame(10.0, 20.0, 300.0, 200.0)),
            frame(10.0, 190.0, 300.0, 30.0)
        );
    }

    #[test]
    fn a_window_that_moves_to_the_main_screen_fits_into_it() {
        let visible = frame(0.0, 50.0, 1000.0, 700.0);
        assert_eq!(
            within(NSSize::new(1200.0, 400.0), visible),
            frame(0.0, 50.0, 1000.0, 400.0)
        );
    }

    #[test]
    fn each_folder_keeps_its_values_under_a_name_of_its_own() {
        assert_eq!(Kept::of(None).name, "ProjectWindow");
        assert_eq!(Kept::of(Some(Path::new("/p/a"))).name, "ProjectWindow /p/a");
    }
}
