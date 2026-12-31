//! One run of an automation as its log, and how an automation of a project is set up, which its project's panel on the
//! Mac changes.

use ide_automations::words::{heading, sent, why};
use ide_automations::{Report, Run, readable, report};
use ide_central::model::plans::below_in_project;
use ide_central::model::runs::Period;
use ide_central::wire::{AutomationRuns, Call, EntryPlace, Plans};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UIPasteboard, UIView};
use splat_i18n::t;

use super::page::{Ask, At, Body, Nothing, Page, entry, small_title};
use super::plans::with_words;
use super::{areas, plan, runs, written};
use crate::appearance::{agent_name, ns};
use crate::hub_link::{pages, with_hub};
use crate::hub_model::runs as model;
use crate::list::{ListController, Row, Section};
use crate::message_text::message;
use crate::screen;
use crate::view_kit::{Text, label};

/// How many runs stand on the page of an automation.
const SHOWN: usize = 20;

/// An automation, or one run of it.
#[derive(Clone)]
pub(super) struct Which {
    pub(super) id: String,
    pub(super) name: String,
    /// When the run began, which is its name; none for the automation itself.
    pub(super) started: Option<u64>,
    /// The user has not seen what it brought.
    pub(super) is_new: bool,
    /// The project it belongs to.
    pub(super) place: EntryPlace,
}

impl Which {
    /// By the ids alone, as `-open` names it.
    pub(super) fn named(id: &str, started: Option<u64>) -> Which {
        Which {
            id: id.to_owned(),
            name: t("Automation").to_owned(),
            started,
            is_new: false,
            place: EntryPlace {
                project: id.to_owned(),
                ..EntryPlace::default()
            },
        }
    }

    pub(super) fn of(place: &EntryPlace, is_new: bool) -> Option<Which> {
        let automation = place.automation.as_ref()?;
        Some(Which {
            id: automation.automation.clone(),
            name: automation.name.clone(),
            started: automation.run,
            is_new,
            place: place.clone(),
        })
    }
}

/// The log of the run `which` names, or else how its automation is set up.
pub(super) fn page(mtm: MainThreadMarker, at: &At, which: Which) -> Retained<ListController> {
    if which.started.is_some() {
        return log(mtm, at, which, true);
    }
    if central(mtm).as_ref() == Some(&which.place.workspace) {
        return plan::page(mtm, at, &which.id);
    }
    let (_, list) = Page::open(mtm, t("Automation"), at, SetUp(which));
    small_title(&list);
    list
}

/// The id of the central workspace itself.
fn central(mtm: MainThreadMarker) -> Option<String> {
    with_hub(mtm, |hub| hub.held().map(|held| held.overview.central.clone())).flatten()
}

/// The log of a run, which leads to how the automation is set up unless that page `leads` here.
pub(super) fn log(mtm: MainThreadMarker, at: &At, which: Which, leads: bool) -> Retained<ListController> {
    let started = which.started.unwrap_or_default();
    let (id, is_new) = (which.id.clone(), which.is_new);
    let name = which.name.clone();
    let knows = with_hub(mtm, |hub| hub.held().is_some_and(|held| held.takes_files)) == Some(true);
    // A server of before 6.10 has the runs of its own automations alone, by an older call.
    let call = if knows {
        Call::ReadRun {
            automation: id.clone(),
            started,
        }
    } else {
        Call::ReadPlan {
            plan: id.clone(),
            started: Some(started),
        }
    };
    let (_, list) = Page::open(mtm, &name, at, Log { which, call, leads });
    small_title(&list);
    if is_new {
        let call = Call::SeePlan { plan: id, started };
        pages::alter::<Plans>(mtm, &at.prefix, move |asker| asker.change(&call), |_, _| {});
    }
    list
}

struct Log {
    which: Which,
    call: Call,
    leads: bool,
}

impl Body for Log {
    type What = Run;

    fn asks(&self) -> Ask<Run> {
        let call = self.call.clone();
        Box::new(move |asker| asker.read(&call))
    }

    fn rests(&self, run: &Run) -> bool {
        !run.is_running()
    }

    fn sections(&self, page: &Page<Log>, run: &Run, list: &ListController) -> Vec<Section> {
        let mtm = list.mtm();
        let mut rows = Vec::new();
        if let Some(why) = why(run).filter(|_| run.fails()) {
            let red = UIColor::systemRedColor();
            let title = t("Fehlgeschlagen");
            rows.push(Row::plain(entry(mtm, ("exclamationmark.triangle", &red), title, &why)));
        }
        rows.push(said(mtm, run, self.prints(mtm, run)));
        let mut sections = vec![Section {
            header: Some(with_words(|words| heading(run, words))),
            rows,
            ..Section::default()
        }];
        if !run.steps.is_empty() {
            let step = |step: &ide_automations::SentStep| {
                let sign = ("paperplane", &*UIColor::secondaryLabelColor());
                let title = format!("{} · {}", step.connection, step.action);
                Row::plain(entry(mtm, sign, &title, &sent(step)))
            };
            sections.push(Section {
                header: Some(t("Aktionen").to_owned()),
                rows: run.steps.iter().map(step).collect(),
                ..Section::default()
            });
        }
        let mut leads: Vec<Row> = (model::started(run, &self.which.place).into_iter())
            .map(|(title, place)| {
                let sign = ("arrow.up.forward.app", &*UIColor::tintColor());
                let at = page.at.clone();
                Row {
                    opens: true,
                    ..Row::tapped(entry(mtm, sign, &title, ""), move |list| {
                        areas::go(list, &at, &place);
                    })
                }
            })
            .collect();
        if self.leads {
            leads.push(set_up(mtm, &page.at, &self.which));
        }
        if !leads.is_empty() {
            sections.push(Section {
                rows: leads,
                ..Section::default()
            });
        }
        sections
    }

    fn nothing(&self) -> Nothing {
        ("doc.text", t("Der Lauf hat nichts gemeldet."), None)
    }
}

impl Log {
    /// Whether the output is what a script printed rather than what an agent wrote, who has a thread or reports.
    fn prints(&self, mtm: MainThreadMarker, run: &Run) -> bool {
        let place = &self.which.place;
        let of_project = !place.project.is_empty() && central(mtm).as_ref() != Some(&place.workspace);
        of_project && run.tab.is_none() && report(&run.output) == Report::Missing
    }
}

/// What the run printed or its agent said last.
fn said(mtm: MainThreadMarker, run: &Run, prints: bool) -> Row {
    let said = readable(&run.output).trim().to_owned();
    if said.is_empty() {
        let words = if run.is_running() {
            t("Der Lauf ist noch nicht zu Ende.")
        } else {
            t("Der Lauf hat nichts gemeldet.")
        };
        return Row::plain(entry(mtm, ("", &UIColor::secondaryLabelColor()), words, ""));
    }
    let view: Retained<UIView> = if prints {
        let colour = UIColor::labelColor();
        label(mtm, &said, &Text::Footnote.mono(), &colour, 0).into_super()
    } else {
        message(mtm, &said, Text::Body, &UIColor::labelColor()).into_super()
    };
    let copy = screen::action(mtm, t("Kopieren"), Some("doc.on.doc"), move || {
        // SAFETY: the pasteboard is used on the main thread, where the menu runs its actions.
        unsafe { UIPasteboard::generalPasteboard().setString(Some(&ns(&said))) };
    });
    Row {
        menu: vec![copy],
        ..Row::holding(mtm, view)
    }
}

fn set_up(mtm: MainThreadMarker, at: &At, which: &Which) -> Row {
    let (at, which) = (at.clone(), which.clone());
    let content = entry(mtm, ("clock", &UIColor::tintColor()), t("Automation öffnen"), "");
    Row::opening(content, move |list| {
        let which = Which {
            started: None,
            ..which.clone()
        };
        Some(Retained::into_super(Retained::into_super(page(list.mtm(), &at, which))))
    })
}

struct SetUp(Which);

impl Body for SetUp {
    type What = AutomationRuns;

    fn asks(&self) -> Ask<AutomationRuns> {
        runs::of(Period::Month)
    }

    fn sections(&self, page: &Page<SetUp>, runs: &AutomationRuns, list: &ListController) -> Vec<Section> {
        let mtm = list.mtm();
        let Some(of) = model::find(runs, &self.0.id) else {
            return Vec::new();
        };
        let automation = &of.listed.automation;
        let stands = with_words(|words| below_in_project(&of.listed, runs.paused, words));
        let sign = ("clock", &*UIColor::tintColor());
        let project = of.project.as_ref().map(|project| project.name.as_str());
        let facts = with_words(|words| model::facts(automation, words, |agent| agent_name(agent).to_string()));
        let mut sections = vec![
            Section {
                footer: super::plans::zoned(runs.offset),
                rows: vec![Row::plain(entry(mtm, sign, &automation.name, &stands))],
                ..Section::default()
            },
            Section {
                header: Some(t("Einrichtung").to_owned()),
                footer: Some(t("Ändern kannst du sie am Mac im Automation-Panel des Projekts.").to_owned()),
                rows: (project.map(|project| (t("Projekt"), project.to_owned())).into_iter())
                    .chain(facts)
                    .map(|(name, value)| Row::plain(fact(mtm, name, &value)))
                    .collect(),
            },
        ];
        let text = automation.work.text().trim();
        if !text.is_empty() {
            sections.push(Section {
                header: Some(t("Was sie tut").to_owned()),
                rows: vec![Row::plain(entry(mtm, ("", &UIColor::labelColor()), text, ""))],
                ..Section::default()
            });
        }
        if !of.runs.is_empty() {
            sections.push(Section {
                header: Some(t("Läufe").to_owned()),
                rows: (of.runs.iter().take(SHOWN))
                    .map(|run| row(&page.at, &self.0, run, list))
                    .collect(),
                ..Section::default()
            });
        }
        let at = page.at.clone();
        let place = EntryPlace {
            automation: None,
            ..self.0.place.clone()
        };
        let sign = ("arrow.up.forward.app", &*UIColor::tintColor());
        sections.push(Section {
            rows: vec![Row {
                opens: true,
                ..Row::tapped(entry(mtm, sign, t("Projekt öffnen"), ""), move |list| {
                    areas::go(list, &at, &place);
                })
            }],
            ..Section::default()
        });
        sections
    }

    fn nothing(&self) -> Nothing {
        ("clock", t("Diese Automation gibt es nicht mehr."), None)
    }
}

/// The runs that began at `started`, which a line of the list stood for together.
pub(super) fn past(
    mtm: MainThreadMarker,
    at: &At,
    name: &str,
    which: Which,
    started: Vec<u64>,
) -> Retained<ListController> {
    let (_, list) = Page::open(mtm, name, at, Past { which, started });
    small_title(&list);
    list
}

struct Past {
    which: Which,
    started: Vec<u64>,
}

impl Body for Past {
    type What = AutomationRuns;
    const FOLLOWS: bool = false;

    fn asks(&self) -> Ask<AutomationRuns> {
        runs::of(Period::All)
    }

    fn sections(&self, page: &Page<Past>, runs: &AutomationRuns, list: &ListController) -> Vec<Section> {
        let kept = model::find(runs, &self.which.id).map_or(&[][..], |of| &of.runs);
        let meant = kept.iter().filter(|run| self.started.contains(&run.started));
        let rows: Vec<Row> = meant.map(|run| row(&page.at, &self.which, run, list)).collect();
        if rows.is_empty() {
            return Vec::new();
        }
        vec![Section {
            rows,
            ..Section::default()
        }]
    }

    fn nothing(&self) -> Nothing {
        ("clock", t("Diese Läufe sind nicht mehr aufgehoben."), None)
    }
}

fn fact(mtm: MainThreadMarker, name: &str, value: &str) -> Retained<UIListContentConfiguration> {
    let content = UIListContentConfiguration::valueCellConfiguration(mtm);
    content.setText(Some(&ns(name)));
    content.setSecondaryText(Some(&ns(value)));
    content.secondaryTextProperties().setNumberOfLines(0);
    content
}

fn row(at: &At, which: &Which, run: &Run, list: &ListController) -> Row {
    let (sign, tint) = if run.fails() {
        ("exclamationmark.triangle", UIColor::systemRedColor())
    } else if run.is_running() {
        ("clock.arrow.2.circlepath", UIColor::tintColor())
    } else {
        ("checkmark.circle", UIColor::secondaryLabelColor())
    };
    let title = written(run.started).date;
    let below = [
        Some(ide_automations::words::outcome(run.outcome).to_owned()),
        ide_automations::words::took(run),
        why(run).filter(|_| run.fails()),
    ];
    let below: Vec<String> = below.into_iter().flatten().collect();
    let content = entry(list.mtm(), (sign, &tint), &title, &below.join(" · "));
    let (at, which) = (at.clone(), which.clone());
    let started = run.started;
    Row::opening(content, move |list| {
        let which = Which {
            started: Some(started),
            ..which.clone()
        };
        let page = log(list.mtm(), &at, which, false);
        Some(Retained::into_super(Retained::into_super(page)))
    })
}
