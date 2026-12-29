//! What every view says in place of the central workspace while no server can be asked for it.

use ide_ui_common::build;
use ide_ui_common::panel::EmptyButton;
use ide_ui_settings::form;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::NSView;
use splat_i18n::t;

use crate::host::Away;

/// What `away` says, or `own` where this Mac's server is away.
pub(crate) fn text<'a>(away: &'a Away, own: &'a str) -> &'a str {
    away.text.as_deref().unwrap_or(own)
}

pub(crate) fn title() -> &'static str {
    t("Server-Einstellungen …")
}

/// The button to the settings of the servers, where they help; `target` shows them on `action`.
pub(crate) fn button<'a>(away: &Away, target: &'a AnyObject, action: Sel) -> Option<EmptyButton<'a>> {
    away.leads.then(|| EmptyButton::Push {
        title: title(),
        target,
        action,
    })
}

/// The same for a page made of sections.
pub(crate) fn notes(
    mtm: MainThreadMarker,
    away: &Away,
    own: &str,
    (target, action): (&AnyObject, Sel),
) -> Vec<Retained<NSView>> {
    let mut views = vec![form::heading(mtm, &away.title), form::note(mtm, text(away, own))];
    if away.leads {
        let button = build::push_button(mtm, title(), target, action);
        views.push(Retained::into_super(Retained::into_super(button)));
    }
    views
}
