//! What the page shows, section by section.

use ide_central::wire::{CentralSettings, CentralSources, ProjectChoice};
use ide_ui_common::build::push_button;
use ide_ui_common::paint;
use ide_ui_common::panel::display_path;
use ide_ui_common::util::{ns, set_label};
use ide_ui_settings::form::{self, Row};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSButton, NSPopUpButton, NSView};
use splat_i18n::{t, tf};

use super::choice::{Reach, reach_of, term_title, terms};
use super::{CentralPage, Purpose, Shown};
use crate::host::host;

type Views = Vec<Retained<NSView>>;

pub(super) fn of(mtm: MainThreadMarker, page: &CentralPage, shown: &Shown, purpose: Purpose) -> Views {
    let mut views = Vec::new();
    if purpose == Purpose::SetUp {
        views.push(form::heading(mtm, t("Zentrale einrichten")));
        views.push(form::note(
            mtm,
            t("Die Zentrale liest, was du hier freigibst, und gibt Agenten Arbeit. Alles lässt sich später unter Einstellungen ▸ Zentrale ändern."),
        ));
    }
    if let Some(away) = host().away() {
        let own = t("Sobald der Server wieder da ist, stehen hier die Einstellungen der Zentrale.");
        views.extend(crate::away::notes(mtm, &away, own, (page, sel!(ideCentralServers:))));
        return views;
    }
    let server = host().server_name();
    if let Some(server) = &server {
        views.push(form::note(
            mtm,
            &tf(
                "Die Zentrale arbeitet auf {}. Was du hier einstellst, gilt dort.",
                &[server],
            ),
        ));
    }
    if let Some(why) = &shown.problem {
        let problem = form::problem(mtm);
        problem.setStringValue(&ns(why));
        problem.setHidden(false);
        views.push(problem.into_super().into_super());
    }
    let Some(settings) = &shown.settings else {
        if shown.problem.is_none() {
            views.push(form::note(mtm, t("Die Einstellungen werden gelesen …")));
        }
        return views;
    };
    if purpose == Purpose::Page {
        let switch = form::switch(mtm, page, sel!(ideCentralSwitch:), settings.on);
        let row = Row::new(mtm, t("Zentrale anzeigen"), &switch).detail(
            mtm,
            t("Über den Arbeitsbereichen steht dann eine Zeile, die zeigt, was in deinen Projekten auf dich wartet, was läuft und was als Nächstes kommt."),
        );
        views.push(form::grid(mtm, &[row]));
        if !settings.on {
            return views;
        }
    }
    views.extend(operator(mtm, page, shown, purpose));
    views.extend(subscriptions(mtm, page, shown));
    views.extend(projects(mtm, page, settings));
    if let Some(sources) = &shown.sources {
        views.extend(services(mtm, page, sources));
        views.extend(folders(mtm, page, sources));
    }
    views.extend(page.quiet_views(mtm, settings));
    if let Some(sources) = shown.sources.as_ref().filter(|_| purpose == Purpose::Page) {
        views.extend(memory(mtm, page));
        views.extend(history(mtm, page, sources));
    }
    views
}

fn button(mtm: MainThreadMarker, page: &CentralPage, title: &str, action: objc2::runtime::Sel) -> Retained<NSButton> {
    push_button(mtm, title, page, action)
}

/// Who answers, and with which model.
fn operator(mtm: MainThreadMarker, page: &CentralPage, shown: &Shown, purpose: Purpose) -> Views {
    let (Some(operators), Some(offered)) = (&shown.operators, shown.offered()) else {
        return Vec::new();
    };
    let mut views = form::section(
        mtm,
        t("Agent und Modell"),
        t("Wer in der Zentrale antwortet. Agenten in Projekten arbeiten weiter mit ihren eigenen Einstellungen."),
    );
    if operators.models.is_empty() {
        let set_up = button(mtm, page, t("Modell einrichten …"), sel!(ideCentralModels:));
        let row = Row::new(mtm, t("Kein Modell eingerichtet"), &set_up).detail(
            mtm,
            if host().server_name().is_some() {
                t("Die Zentrale braucht ein Abo oder ein Modell, das auf ihrem Server eingerichtet ist.")
            } else {
                t("Die Zentrale braucht ein Abo oder ein Modell des Servers. Auch eines, das nur auf diesem Mac läuft, genügt.")
            },
        );
        views.push(form::grid(mtm, &[row]));
        return views;
    }
    if purpose == Purpose::Page && operators.chosen.is_none() {
        let set_up = button(mtm, page, t("Einrichten …"), sel!(ideCentralSetUp:));
        let row = Row::new(mtm, t("Noch niemand ausgewählt"), &set_up);
        views.push(form::grid(mtm, &[row]));
        return views;
    }
    let (agent, model) = offered.places();
    let agents = form::popup(
        mtm,
        (page, sel!(ideCentralAgent:)),
        offered.agents.iter().map(|agent| agent.name.as_str()),
        agent.unwrap_or(usize::MAX),
    );
    disable(&agents, offered.agents.iter().map(|agent| agent.can));
    let models = form::popup(
        mtm,
        (page, sel!(ideCentralModel:)),
        offered.models.iter().map(|(_, title)| title.as_str()),
        model.unwrap_or(usize::MAX),
    );
    models.setEnabled(!offered.models.is_empty());
    let rows = [Row::new(mtm, t("Agent"), &agents), Row::new(mtm, t("Modell"), &models)];
    views.push(form::grid(mtm, &rows));
    let refused: Vec<String> = (offered.agents.iter())
        .filter(|agent| !agent.can)
        .map(|agent| {
            let why = agent.refused.as_deref();
            let why = why.unwrap_or_else(|| t("Kein eingerichtetes Modell passt zu diesem Agenten."));
            tf("{}: {}", &[&agent.name, why])
        })
        .collect();
    if !refused.is_empty() {
        views.push(form::note(mtm, &refused.join("\n")));
    }
    views
}

/// The subscriptions its agents are signed in to, apart from those of the threads.
fn subscriptions(mtm: MainThreadMarker, page: &CentralPage, shown: &Shown) -> Views {
    let agents = shown
        .operators
        .iter()
        .flat_map(|operators| operators.agents.iter().enumerate());
    let rows: Vec<Row> = agents
        .filter_map(|(place, agent)| {
            let signed_in = agent.subscription?;
            let (title, state, action) = if signed_in {
                (t("Abmelden …"), t("Angemeldet"), sel!(ideCentralSignOut:))
            } else {
                (t("Anmelden …"), t("Nicht angemeldet"), sel!(ideCentralSignIn:))
            };
            let button = button(mtm, page, title, action);
            button.setTag(place.cast_signed());
            button.setEnabled(signed_in || agent.refused.is_none());
            set_label(&button, Some(&tf("{}: {}", &[&agent.name, title])));
            Some(Row::new(mtm, &agent.name, &button).detail(mtm, state))
        })
        .collect();
    if rows.is_empty() {
        return Vec::new();
    }
    let mut views = form::section(
        mtm,
        t("Abos"),
        t(
            "Damit antwortet die Zentrale ohne API-Schlüssel und verbraucht die Limits deines Abos. Du meldest dich dafür einmal eigens im Terminal an; deine Threads behalten ihre Anmeldung.",
        ),
    );
    views.push(form::grid(mtm, &rows));
    views
}

/// Lets the user pick only the items of `menu` that `can` be picked.
fn disable(menu: &NSPopUpButton, can: impl Iterator<Item = bool>) {
    menu.setAutoenablesItems(false);
    for (place, can) in can.enumerate() {
        if let Some(item) = menu.itemAtIndex(place.cast_signed()) {
            item.setEnabled(can);
        }
    }
}

fn reach_titles() -> [&'static str; 2] {
    Reach::BOTH.map(|reach| match reach {
        Reach::All => t("Alle, auch künftige"),
        Reach::Only => t("Nur ausgewählte"),
    })
}

fn projects(mtm: MainThreadMarker, page: &CentralPage, settings: &CentralSettings) -> Views {
    let reach = Reach::of(settings).place();
    let popup = form::popup(mtm, (page, sel!(ideCentralReach:)), reach_titles(), reach);
    let mut rows = vec![Row::new(mtm, t("Sichtbare Projekte"), &popup)];
    let choices = settings.choices.iter().enumerate();
    rows.extend(choices.map(|(place, choice)| project(mtm, page, place, choice)));
    let mut views = form::section(
        mtm,
        t("Projekte"),
        t("Aus einem Projekt, das hier aus ist, erscheint in der Zentrale nichts."),
    );
    views.push(form::grid(mtm, &rows));
    views
}

/// The row of `choice` with its switch; one that is barred is grey and says why.
fn project(mtm: MainThreadMarker, page: &CentralPage, place: usize, choice: &ProjectChoice) -> Row {
    let on = choice.visible && !choice.barred;
    let switch = form::switch(mtm, page, sel!(ideCentralProject:), on);
    switch.setTag(place.cast_signed());
    switch.setEnabled(!choice.barred);
    let row = Row::new(mtm, &choice.name, &switch);
    if !choice.barred {
        return row.detail(mtm, &choice.path);
    }
    let why = t("Enthält Zugangsdaten und bleibt deshalb immer unsichtbar.");
    let row = row.detail(mtm, &format!("{}\n{why}", choice.path));
    if let Some(caption) = row.caption() {
        caption.setTextColor(Some(&paint::text_disabled()));
    }
    row
}

/// The connected services it reads from.
fn services(mtm: MainThreadMarker, page: &CentralPage, sources: &CentralSources) -> Views {
    let mut views = form::section(
        mtm,
        t("Verbundene Dienste"),
        t("Die Zentrale liest daraus, was du für sie erlaubt hast. Sie sendet und ändert dort nichts."),
    );
    if sources.choices.is_empty() {
        let connect = button(mtm, page, t("Verbinden …"), sel!(ideCentralConnect:));
        views.push(form::grid(
            mtm,
            &[Row::new(mtm, t("Noch kein Dienst verbunden"), &connect)],
        ));
        return views;
    }
    let place = reach_of(sources).place();
    let popup = form::popup(mtm, (page, sel!(ideCentralServices:)), reach_titles(), place);
    let mut rows = vec![Row::new(mtm, t("Lesbare Dienste"), &popup)];
    rows.extend(sources.choices.iter().enumerate().map(|(place, choice)| {
        let switch = form::switch(mtm, page, sel!(ideCentralService:), choice.visible);
        switch.setTag(place.cast_signed());
        Row::new(mtm, &choice.name, &switch)
    }));
    views.push(form::grid(mtm, &rows));
    views
}

/// The user's own folders it may read.
fn folders(mtm: MainThreadMarker, page: &CentralPage, sources: &CentralSources) -> Views {
    let mut rows: Vec<Row> = (sources.folders.iter().enumerate())
        .map(|(place, one)| {
            let drop = button(mtm, page, t("Entfernen"), sel!(ideCentralDropFolder:));
            drop.setTag(place.cast_signed());
            let path = display_path(&one.folder);
            let name = one.folder.file_name().map(|name| name.to_string_lossy().into_owned());
            let name = name.unwrap_or_else(|| path.clone());
            let row = Row::new(mtm, &name, &drop);
            set_label(&drop, Some(&tf("{}: {}", &[t("Entfernen"), &path])));
            row.detail(
                mtm,
                &match &one.refused {
                    Some(why) => format!("{path}\n{why}"),
                    None => path,
                },
            )
        })
        .collect();
    let add = button(mtm, page, t("Hinzufügen …"), sel!(ideCentralAddFolder:));
    rows.push(Row::new(mtm, t("Weiterer Ordner"), &add));
    let mut views = form::section(
        mtm,
        t("Ordner"),
        t("Ordner außerhalb der Projekte, in denen die Zentrale lesen darf. Geschrieben wird dort nie."),
    );
    views.push(form::grid(mtm, &rows));
    views
}

fn memory(mtm: MainThreadMarker, page: &CentralPage) -> Views {
    let open = button(mtm, page, t("Öffnen …"), sel!(ideCentralMemory:));
    let row = Row::new(mtm, t("Anweisungen und Notizen"), &open)
        .detail(mtm, t("Lesen, ändern, löschen, exportieren, und im Verlauf suchen."));
    let mut views = form::section(
        mtm,
        t("Gedächtnis"),
        t("Was die Zentrale über den Tag hinaus weiß. Anweisungen schreibst nur du."),
    );
    views.push(form::grid(mtm, &[row]));
    views
}

fn history(mtm: MainThreadMarker, page: &CentralPage, sources: &CentralSources) -> Views {
    let days = terms(sources.days);
    let place = days.iter().position(|days| *days == sources.days).unwrap_or(0);
    let titles = days.iter().map(|days| term_title(*days));
    let keep = form::popup(mtm, (page, sel!(ideCentralKeep:)), titles, place);
    let clear = button(mtm, page, t("Löschen …"), sel!(ideCentralClear:));
    let rows = [
        Row::new(mtm, t("Aufbewahren"), &keep),
        Row::new(mtm, t("Ganzen Verlauf löschen"), &clear),
    ];
    vec![form::heading(mtm, t("Verlauf")), form::grid(mtm, &rows)]
}
