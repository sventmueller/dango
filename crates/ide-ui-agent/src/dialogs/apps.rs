//! `/apps`: the apps and connectors of the agent's account, whether each is reachable and switched on; read only.

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView};
use splat_i18n::t;

use super::backend::Backend;
use super::model::App;
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Backend) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_rows(&[rows::waiting(tab.mtm)]);
    // The agent fetches the list from its maker's servers, which can take half a minute and more.
    open.frame.set_notice(Some(t("Das kann eine Weile dauern.")));
    backend.apps(Box::new(answer(
        tab.mtm,
        open,
        |tab, open, result: Result<Vec<App>, Explained>| match result {
            Ok(apps) => show(tab, open, &apps),
            Err(why) => {
                open.frame.set_notice(None);
                rows::failed(tab, open, &why.0);
            }
        },
    )));
}

fn show(tab: &AgentTab, open: &Open, apps: &[App]) {
    let mtm = tab.mtm;
    open.frame.set_notice(None);
    let mut views: Vec<Retained<NSView>> = Vec::new();
    if apps.is_empty() {
        views.push(rows::text(mtm, t("Keine Apps.")));
    }
    for app in apps {
        let (colour, state) = look(app);
        let dot = rows::dot(mtm, &colour, state);
        let text = rows::lines(mtm, rows::BESIDE_ONE, &app.name, true, &[state, &app.description]);
        views.push(ui::view(&ui::row(mtm, 8.0, &[&dot, &text])));
    }
    open.frame.set_rows(&views);
}

/// The colour of `app`'s dot and its state in words.
fn look(app: &App) -> (Retained<NSColor>, &'static str) {
    match (app.reachable, app.enabled) {
        (false, _) => (NSColor::systemOrangeColor(), t("Nicht verbunden")),
        (true, true) => (NSColor::systemGreenColor(), t("Verbunden")),
        (true, false) => (NSColor::secondaryLabelColor(), t("Ausgeschaltet")),
    }
}
