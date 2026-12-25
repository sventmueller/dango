//! What the status bar of an editor shows.

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField};
use splat_i18n::t;

/// What the bar's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    None,
    Install,
    Cancel,
    Retry,
    Restart,
    /// Opens the settings page that lists the tools.
    Settings,
}

impl Action {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Action::None => "",
            Action::Install => t("Installieren"),
            Action::Cancel => t("Abbrechen"),
            Action::Retry => t("Erneut versuchen"),
            Action::Restart => t("Neu starten"),
            Action::Settings => t("Einstellungen …"),
        }
    }
}

/// The controls of one editor's bar.
pub(crate) struct Bar {
    pub(crate) problems: Retained<NSButton>,
    pub(crate) crumbs: Retained<NSButton>,
    pub(crate) server: Retained<NSTextField>,
    pub(crate) button: Retained<NSButton>,
    /// What the bar shows now; a server sends many events that change none of it, and setting a symbol costs layout.
    pub(crate) shown: std::cell::RefCell<Option<Shown>>,
}

/// The problem counts, the server's state, the breadcrumbs and the button's action a bar shows.
pub(crate) type Shown = (Option<(usize, usize)>, String, String, Action);
