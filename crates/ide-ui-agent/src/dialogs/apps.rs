//! `/apps`: the apps and connectors of the agent's account, whether each is reachable and switched on; read only.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView};
use splat_i18n::t;

use super::manage::Manage;
use super::model::App;
use super::{Open, answer, rows};
use crate::dialog::listing::Item;
use crate::tab::AgentTab;
use ide_core::explain::Explained;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    // The agent fetches the list from its maker's servers, which can take half a minute and more.
    open.frame.set_notice(Some(t("Das kann eine Weile dauern.")));
    backend.apps(Box::new(answer(
        tab.mtm,
        open,
        |tab, open, result: Result<Vec<App>, Explained>| match result {
            Ok(apps) => show(tab, open, apps),
            Err(why) => {
                open.frame.set_notice(None);
                rows::failed(tab, open, &why.0);
            }
        },
    )));
}

/// Lists `apps`, the connected ones first: the account's directory holds thousands the user never connected.
fn show(tab: &AgentTab, open: &Open, apps: Vec<App>) {
    let mtm = tab.mtm;
    open.frame.set_notice(None);
    if apps.is_empty() {
        return open.frame.set_rows(&[rows::text(mtm, t("Keine Apps."))]);
    }
    let mut apps = apps;
    apps.sort_by_key(|app| !(app.reachable && app.enabled));
    let items = apps
        .into_iter()
        .map(|app| {
            let state = look(&app).1;
            let texts = [app.name.clone(), app.description.clone(), state.to_string()];
            Item::new(&texts.each_ref().map(String::as_str), move || row(mtm, &app))
        })
        .collect();
    open.frame.set_items(items);
}

fn row(mtm: MainThreadMarker, app: &App) -> Retained<NSView> {
    let (colour, state) = look(app);
    let dot = rows::dot(mtm, &colour, state);
    let text = rows::entry(mtm, rows::BESIDE_ONE, &app.name, true, &[state, &app.description]);
    rows::beside(mtm, &[&dot, &text])
}

/// The colour of `app`'s dot and its state in words.
fn look(app: &App) -> (Retained<NSColor>, &'static str) {
    match (app.reachable, app.enabled) {
        (false, _) => (NSColor::tertiaryLabelColor(), t("Nicht verbunden")),
        (true, true) => (NSColor::systemGreenColor(), t("Verbunden")),
        (true, false) => (NSColor::secondaryLabelColor(), t("Ausgeschaltet")),
    }
}
