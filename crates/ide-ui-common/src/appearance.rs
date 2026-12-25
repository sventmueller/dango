//! Dresses the whole app as the settings say: light, dark or as macOS is, in a theme or the system's colours, and with
//! the desktop showing through (E536, E542).

use ide_theme::{Choice, Theme, Transparency};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{NSArray, NSDistributedNotificationCenter, NSNotificationCenter, NSUserDefaults, ns_string};

use crate::observe::{Observation, observe_in};
use crate::theme::{self, Look};
use crate::{constant, ground};

/// What the user chose for the look of the windows.
#[derive(Debug, Clone, PartialEq)]
pub struct Wish {
    /// Dark, light, or as macOS is; a theme that is the same in both decides for itself.
    pub dark: Option<bool>,
    pub choice: Choice,
    pub transparency: Transparency,
}

/// Dresses every window as `wish` says, taking the theme from `find` by its name; one that is not installed leaves the
/// system's colours.
pub fn apply(mtm: MainThreadMarker, wish: &Wish, find: impl FnOnce(&str) -> Option<Theme>) {
    let theme = wish
        .choice
        .wanted(wish.dark.unwrap_or_else(system_is_dark))
        .and_then(find);
    let forced = match &theme {
        Some(theme) if !wish.choice.follow_system => Some(theme.dark),
        _ => wish.dark,
    };
    ground::set(wish.transparency);
    let shares = theme.as_ref().map(ground::shares_under).unwrap_or_default();
    theme::set(theme.map(|theme| Look::through(theme, wish.choice.raise, shares)));
    force(mtm, forced);
    ground::prepare_all(mtm);
    theme::redraw_all(mtm);
}

/// Calls `again` whenever macOS changes between light and dark, or how much transparency and contrast it asks for.
pub fn follow(mtm: MainThreadMarker, again: impl Fn() + Clone + 'static) -> [Observation; 2] {
    let system: Retained<NSNotificationCenter> = Retained::into_super(NSDistributedNotificationCenter::defaultCenter());
    let options = NSWorkspace::sharedWorkspace().notificationCenter();
    let first = again.clone();
    [
        observe_in(
            mtm,
            system,
            ns_string!("AppleInterfaceThemeChangedNotification"),
            None,
            move |_| first(),
        ),
        observe_in(
            mtm,
            options,
            constant!(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
            None,
            move |_| again(),
        ),
    ]
}

/// Whether macOS itself is dark, whatever the app forces on its own windows.
fn system_is_dark() -> bool {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(ns_string!("AppleInterfaceStyle"))
        .is_some_and(|style| style.to_string() == "Dark")
}

fn force(mtm: MainThreadMarker, dark: Option<bool>) {
    let name = dark.map(|dark| {
        if dark {
            constant!(NSAppearanceNameDarkAqua)
        } else {
            constant!(NSAppearanceNameAqua)
        }
    });
    let app = NSApplication::sharedApplication(mtm);
    let wanted = name.and_then(NSAppearance::appearanceNamed);
    if app.appearance().map(|own| own.name()) != wanted.as_ref().map(|own| own.name()) {
        app.setAppearance(wanted.as_deref());
    }
}

/// Whether the app's windows are dark now.
pub fn is_dark(mtm: MainThreadMarker) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    let known = NSArray::from_slice(&[constant!(NSAppearanceNameAqua), constant!(NSAppearanceNameDarkAqua)]);
    app.effectiveAppearance()
        .bestMatchFromAppearancesWithNames(&known)
        .is_some_and(|name| &*name == constant!(NSAppearanceNameDarkAqua))
}
