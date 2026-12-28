//! The Agents tab's sections about the app's own tools: which of them agents get, and which agents outside the app.

use ide_core::settings::{Key, Settings};
use ide_mcp::harness::Harness;
use ide_mcp::settings::{BROWSER, CODE, OUTSIDE, RUNNING, TOOLS, switched};
use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, Message, sel};
use objc2_app_kit::{NSSwitch, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::AgentsSettings;
use crate::form::{self, Row};
use crate::model::app_tools::{anyone_served, standing_text};
use crate::state::State;

/// The switches' settings in the order of their tags; the agents outside the app follow.
const KEYS: [&Key<bool>; 4] = [&TOOLS, &CODE, &BROWSER, &RUNNING];

pub(super) struct Views {
    /// One for each of [`KEYS`].
    tools: Vec<Retained<NSSwitch>>,
    outside: Vec<(Harness, Retained<NSSwitch>, Retained<NSTextField>)>,
}

/// The sections, and what [`show`] fills; the switches' action goes to `target`.
pub(super) fn sections(target: &AgentsSettings) -> (Vec<Retained<NSView>>, Views) {
    let mtm = target.mtm();
    let name = ide_product::NAME;
    let switch = |tag: usize| {
        let switch = form::switch(mtm, target, sel!(ideAgentsToolsToggled:), false);
        switch.setTag(isize::try_from(tag).unwrap_or(-1));
        switch
    };
    let texts = [
        (
            tf("Agenten in {} dürfen die Werkzeuge verwenden", &[name]),
            t("Gilt für neu gestartete Threads."),
        ),
        (
            t("Sprachserver verwenden").to_owned(),
            t("Definitionen, Verwendungen, Probleme und Umbenennen im ganzen Projekt."),
        ),
        (
            t("Browser verwenden").to_owned(),
            t("Ein eigener Browser je Agent, ohne deine Anmeldungen."),
        ),
        (
            t("Tests und Debugger verwenden").to_owned(),
            t("Tests starten, Haltepunkte setzen, schrittweise ausführen und Werte ansehen."),
        ),
    ];
    let tools: Vec<_> = (0..KEYS.len()).map(switch).collect();
    let rows: Vec<Row> = texts
        .iter()
        .zip(&tools)
        .map(|((title, detail), switch)| Row::new(mtm, title, switch).detail(mtm, detail))
        .collect();
    let about = tf(
        "Damit lesen Agenten Threads und Terminals in {}, starten andere Agenten und nutzen Browser, Sprachserver und Debugger. Bevor sie etwas bewirken, fragt {} nach.",
        &[name, name],
    );
    let window = tf(
        "Browser, Sprachserver, Tests und Debugger brauchen das geöffnete {}, alles andere geht auch ohne.",
        &[name],
    );
    let mut views = form::section(mtm, &tf("Werkzeuge von {}", &[name]), &format!("{about} {window}"));
    let forget = build::push_button(mtm, t("Erlaubnisse zurücknehmen"), target, sel!(ideAgentsToolsForget:));
    let permits = Row::new(mtm, t("Was du Agenten erlaubt hast"), &forget).detail(
        mtm,
        t("Danach fragen sie wieder, bevor sie andere Agenten starten, andere Projekte lesen oder Webseiten öffnen."),
    );
    let rows: Vec<Row> = rows.into_iter().chain([permits]).collect();
    views.push(form::grid(mtm, &rows));

    let mut outside = Vec::new();
    let mut rows = Vec::new();
    for (n, harness) in Harness::ALL.into_iter().enumerate() {
        let switch = switch(KEYS.len() + n);
        // The line takes its room from the text it is built with.
        let row = Row::new(mtm, harness.name(), &switch).detail(mtm, t("Wird gesucht …"));
        if let Some(detail) = row.detail_field() {
            outside.push((harness, switch, detail.retain()));
        }
        rows.push(row);
    }
    views.extend(form::section(
        mtm,
        t("In anderen Terminals"),
        &tf(
            "Auch diese Agenten können {} bedienen, wenn du sie außerhalb startest. {} trägt sich mit ihrem eigenen Befehl bei ihnen ein.",
            &[name, name],
        ),
    ));
    views.push(form::grid(mtm, &rows));
    (views, Views { tools, outside })
}

/// Shows what the settings hold now and how the agents outside the app were found last.
pub(super) fn show(views: &Views, state: &State) {
    let settings = Settings::load_user();
    let on = settings.get(&OUTSIDE);
    let served = anyone_served(settings.get(&TOOLS), &on);
    for (n, (switch, key)) in views.tools.iter().zip(KEYS).enumerate() {
        form::set_on(switch, settings.get(key));
        switch.setEnabled(n == 0 || served);
    }
    let standings = state.outside_agents().standings.borrow();
    for (harness, switch, detail) in &views.outside {
        let wanted = on.iter().any(|id| id == harness.id());
        form::set_on(switch, wanted);
        let (text, failed) = standing_text(*harness, wanted, standings.get(harness.id()));
        detail.setStringValue(&ns(&text));
        let color = if failed { paint::red() } else { paint::text_muted() };
        detail.setTextColor(Some(&color));
    }
}

/// Stores the switch of `tag`, which `sender` shows, and has the app follow it.
pub(super) fn toggled(tag: usize, sender: Option<&AnyObject>) {
    let on = form::is_on(sender);
    let mut settings = Settings::load_user();
    let written = match KEYS.get(tag) {
        Some(key) => settings.set(key, &on),
        None => {
            let Some(harness) = Harness::ALL.get(tag - KEYS.len()) else {
                return;
            };
            let outside = switched(settings.get(&OUTSIDE), *harness, on);
            settings.set(&OUTSIDE, &outside)
        }
    };
    if ide_ui_common::unsaved::kept("saving who gets the app's tools", written) {
        crate::host::host().app_tools_changed();
    }
}
