//! The settings of the central workspace (docs/phase-43.md, E649): who answers, what it may see and how long the
//! conversation is kept. What needs the Mac itself is named where the user looks for it.

use std::cell::RefCell;

use ide_automations::Moment;
use ide_central::model::operator::{Offered, turned};
use ide_central::model::settings::{Reach, reach_of, term_title, terms};
use ide_central::wire::{Call, Operator, QuietHours};
use ide_companion::deliver::Failure;
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::UIColor;
use splat_i18n::t;

use super::inputs::{self, Choice};
use super::page::{Ask, At, Body, Nothing, Page, deed, entry, explained, small_title, tell};
use crate::hub_link;
use crate::hub_link::pages::Asker;
use crate::hub_model::pages::Area;
use crate::hub_model::settings::{Edit, Settings, agent_notes};
use crate::list::{ListController, Row, Section};
use crate::screen;

/// The hours the switch begins with.
const NIGHT: QuietHours = QuietHours {
    from: Moment(22 * 60),
    to: Moment(7 * 60),
};

struct All {
    drawn: RefCell<Option<Settings>>,
}

pub(super) fn page(mtm: MainThreadMarker, at: &At) -> Retained<ListController> {
    let body = All {
        drawn: RefCell::default(),
    };
    let (_, list) = Page::open(mtm, Area::Settings.title(), at, body);
    // The bar holds the whole title, which is too long for a large one.
    small_title(&list);
    list
}

fn read(asker: &mut Asker<'_>) -> Result<Settings, Failure> {
    Ok(Settings {
        central: asker.read(&Call::CentralSettings {})?,
        sources: asker.read(&Call::CentralSources {})?,
        operators: asker.read(&Call::Operators {})?,
    })
}

impl Body for All {
    type What = Settings;
    const QUEUES: bool = true;

    fn asks(&self) -> Ask<Settings> {
        Box::new(read)
    }

    fn stands(&self, settings: &Settings) -> bool {
        self.drawn.borrow().as_ref().is_some_and(|drawn| drawn.shows(settings))
    }

    fn sections(&self, page: &Page<All>, settings: &Settings, list: &ListController) -> Vec<Section> {
        self.drawn.replace(Some(settings.clone()));
        let mut sections = vec![
            operator(page, settings, list),
            projects(page, settings, list),
            services(page, settings, list),
        ];
        sections.extend(folders(settings, list));
        sections.push(quiet(page, settings, list));
        sections.push(kept(page, settings, list));
        sections
    }

    fn nothing(&self) -> Nothing {
        ("gearshape", t("Einstellungen der Zentrale"), None)
    }
}

/// Brings `edit` to the server, by what it has once the changes before are through.
fn change(page: &Page<All>, list: &ListController, edit: Edit) {
    let ask = move |asker: &mut Asker<'_>| {
        let call = edit.call(&read(asker)?);
        asker.change::<serde_json::Value>(&call)?;
        read(asker)
    };
    page.alter(list, ask, |_, _, _| {});
}

/// A control's callback that makes an edit of its value; none while the server is away.
fn edits<T: 'static>(
    page: &Page<All>,
    list: &ListController,
    edit: impl Fn(T) -> Option<Edit> + 'static,
) -> Option<Box<dyn Fn(T)>> {
    if !page.is_current() {
        return None;
    }
    let (page, weak) = (page.clone(), Weak::from(list));
    Some(Box::new(move |value| {
        if let (Some(edit), Some(list)) = (edit(value), weak.load()) {
            change(&page, &list, edit);
        }
    }))
}

fn operator(page: &Page<All>, settings: &Settings, list: &ListController) -> Section {
    let mtm = list.mtm();
    let operators = &settings.operators;
    let offered = Offered::of(operators, None);
    let (agent, model) = offered.places();
    let agents: Vec<Choice> = offered
        .agents
        .iter()
        .map(|agent| (agent.name.clone(), agent.can))
        .collect();
    let models: Vec<Choice> = offered.models.iter().map(|(_, name)| (name.clone(), true)).collect();
    let (known, picked) = (operators.clone(), offered.picked.clone());
    let to_agent = edits(page, list, move |place| {
        turned(&known, place, picked.as_ref()).map(Edit::Operator)
    });
    let (ids, picked) = (offered.models.clone(), offered.picked.clone());
    let to_model = edits(page, list, move |place: usize| {
        let (model, _) = ids.get(place)?.clone();
        let agent = picked.clone()?.agent;
        Some(Edit::Operator(Operator { agent, model }))
    });
    let mut notes = vec![
        t("Wer in der Zentrale antwortet. Agenten in Projekten arbeiten weiter mit ihren eigenen Einstellungen.")
            .to_owned(),
    ];
    notes.extend(agent_notes(operators));
    Section {
        header: Some(t("Agent und Modell").to_owned()),
        footer: Some(notes.join("\n")),
        rows: vec![
            Row::holding(mtm, inputs::menu(mtm, t("Agent"), &agents, agent, to_agent)),
            Row::holding(mtm, inputs::menu(mtm, t("Modell"), &models, model, to_model)),
        ],
    }
}

/// The choice between all and some of the projects or services.
fn reach(page: &Page<All>, list: &ListController, title: &str, now: Reach, edit: fn(Reach) -> Edit) -> Row {
    let mtm = list.mtm();
    let choices = [t("Alle, auch künftige"), t("Nur ausgewählte")].map(|name| (name.to_owned(), true));
    let changed = edits(page, list, move |place: usize| {
        Reach::BOTH.get(place).map(|reach| edit(*reach))
    });
    Row::holding(mtm, inputs::menu(mtm, title, &choices, Some(now.place()), changed))
}

fn switched(mtm: MainThreadMarker, title: &str, below: &str, on: bool, changed: Option<Box<dyn Fn(bool)>>) -> Row {
    Row {
        accessory: Some(inputs::switch(mtm, title, on, changed)),
        ..Row::plain(entry(mtm, ("", &UIColor::labelColor()), title, below))
    }
}

fn projects(page: &Page<All>, settings: &Settings, list: &ListController) -> Section {
    let mtm = list.mtm();
    let mut rows = vec![reach(
        page,
        list,
        t("Sichtbare Projekte"),
        Reach::of(&settings.central),
        Edit::Projects,
    )];
    rows.extend(settings.central.choices.iter().map(|choice| {
        let id = choice.workspace.clone();
        let changed = edits(page, list, move |on| Some(Edit::Project(id.clone(), on)));
        let below = if choice.barred {
            t("Enthält Zugangsdaten und bleibt deshalb immer unsichtbar.")
        } else {
            &choice.path
        };
        switched(
            mtm,
            &choice.name,
            below,
            choice.visible,
            changed.filter(|_| !choice.barred),
        )
    }));
    Section {
        header: Some(t("Projekte").to_owned()),
        footer: Some(t("Aus einem Projekt, das hier aus ist, erscheint in der Zentrale nichts.").to_owned()),
        rows,
    }
}

fn services(page: &Page<All>, settings: &Settings, list: &ListController) -> Section {
    let mtm = list.mtm();
    let sources = &settings.sources;
    let mut rows = Vec::new();
    if sources.choices.is_empty() {
        let words = t("Noch kein Dienst verbunden");
        rows.push(Row::plain(entry(mtm, ("", &UIColor::secondaryLabelColor()), words, "")));
    } else {
        rows.push(reach(
            page,
            list,
            t("Lesbare Dienste"),
            reach_of(sources),
            Edit::Services,
        ));
    }
    rows.extend(sources.choices.iter().map(|choice| {
        let id = choice.connection.clone();
        let changed = edits(page, list, move |on| Some(Edit::Service(id.clone(), on)));
        switched(mtm, &choice.name, "", choice.visible, changed)
    }));
    let words = [
        t("Die Zentrale liest daraus, was du für sie erlaubt hast. Sie sendet und ändert dort nichts."),
        t("Dienste verbindest du am Mac in den Einstellungen unter „Konnektoren“."),
    ];
    Section {
        header: Some(t("Verbundene Dienste").to_owned()),
        footer: Some(words.join("\n")),
        rows,
    }
}

/// The folders it may read, which only the Mac can offer for choosing.
fn folders(settings: &Settings, list: &ListController) -> Option<Section> {
    let folders = &settings.sources.folders;
    let rows = folders.iter().map(|choice| {
        let path = choice.folder.to_string_lossy();
        let name = choice
            .folder
            .file_name()
            .map_or_else(|| path.clone(), |name| name.to_string_lossy());
        let below = choice.refused.as_deref().unwrap_or(&path);
        Row::plain(entry(
            list.mtm(),
            ("folder", &UIColor::secondaryLabelColor()),
            &name,
            below,
        ))
    });
    let words = [
        t("Ordner außerhalb der Projekte, in denen die Zentrale lesen darf. Geschrieben wird dort nie."),
        t("Ordner wählst du am Mac."),
    ];
    (!folders.is_empty()).then(|| Section {
        header: Some(t("Ordner").to_owned()),
        footer: Some(words.join("\n")),
        rows: rows.collect(),
    })
}

fn quiet(page: &Page<All>, settings: &Settings, list: &ListController) -> Section {
    let mtm = list.mtm();
    let hours = settings.central.quiet;
    let on = edits(page, list, |on: bool| Some(Edit::Quiet(on.then_some(NIGHT))));
    let mut rows = vec![switched(mtm, t("Ruhezeiten einhalten"), "", hours.is_some(), on)];
    if let Some(hours) = hours.filter(|_| page.is_current()) {
        let mut time = |title: &str, at: Moment, edit: fn(Moment) -> Edit| {
            if let Some(changed) = edits(page, list, move |at| Some(edit(at))) {
                rows.push(Row::holding(mtm, inputs::time(mtm, title, at, changed)));
            }
        };
        time(t("Von"), hours.from, Edit::QuietFrom);
        time(t("Bis"), hours.to, Edit::QuietTo);
    }
    Section {
        header: Some(t("Ruhezeiten").to_owned()),
        footer: Some(t("In dieser Zeit meldet sich die Zentrale nur mit Erinnerungen.").to_owned()),
        rows,
    }
}

fn kept(page: &Page<All>, settings: &Settings, list: &ListController) -> Section {
    let mtm = list.mtm();
    let now = settings.sources.days;
    let days = terms(now);
    let choices: Vec<Choice> = days.iter().map(|days| (term_title(*days), true)).collect();
    let chosen = days.iter().position(|days| *days == now);
    let (to, weak) = (page.clone(), Weak::from(list));
    let changed = move |place: usize| {
        if let (Some(days), Some(list)) = (days.get(place), weak.load()) {
            keep(&to, &list, *days, now);
        }
    };
    let changed = page.is_current().then(|| Box::new(changed) as Box<dyn Fn(usize)>);
    let mut rows = vec![Row::holding(
        mtm,
        inputs::menu(mtm, t("Aufbewahren"), &choices, chosen, changed),
    )];
    if page.is_current() {
        let prefix = page.at.prefix.clone();
        rows.push(Row::tapped(deed(mtm, t("Ganzen Verlauf löschen"), true), move |list| {
            clear(list, &prefix)
        }));
    }
    let words = t("Exportieren, die Zentrale ausschalten und Agenten anmelden kannst du am Mac.");
    Section {
        header: Some(t("Verlauf").to_owned()),
        footer: Some(words.to_owned()),
        rows,
    }
}

/// Keeps the conversation for `days` from now on, which `now` it is kept for others; asks where that deletes some.
fn keep(page: &Page<All>, list: &ListController, days: u32, now: u32) {
    if days == now {
        return;
    }
    if days > now {
        return change(page, list, Edit::Keep(days));
    }
    // The menu names the choice at once, though the user may not agree.
    page.draw(list);
    let page = page.clone();
    let go = list.hold(move |list| change(&page, list, Edit::Keep(days)));
    let words = t("Was älter ist als die neue Frist, wird sofort gelöscht. Das lässt sich nicht widerrufen.");
    screen::confirm(list, t("Älteren Verlauf löschen?"), words, t("Löschen"), true, go);
}

fn clear(list: &ListController, prefix: &str) {
    let prefix = prefix.to_owned();
    let go = list.hold(move |list| {
        let weak = Weak::from(list);
        hub_link::change(list.mtm(), &prefix, Call::ClearTalk {}, move |_, done| {
            let Some(list) = weak.load() else { return };
            match done {
                Ok(()) => tell(
                    &list,
                    t("Verlauf gelöscht"),
                    t("Die Notizen und Anweisungen sind geblieben."),
                ),
                Err(why) => {
                    let (title, words) = explained(&why);
                    tell(&list, title, &words);
                }
            }
        });
    });
    let words = t("Notizen und Anweisungen bleiben. Das Gespräch lässt sich nicht wiederherstellen.");
    screen::confirm(
        list,
        t("Den ganzen Verlauf der Zentrale löschen?"),
        words,
        t("Verlauf löschen"),
        true,
        go,
    );
}
