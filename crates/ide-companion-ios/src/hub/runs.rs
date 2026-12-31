//! All automations the central workspace sees: what comes, what runs, what failed and what is done, by a filter and a
//! period. A row opens the log of its run, or how the automation is set up.

use std::cell::Cell;

use ide_central::model::runs::{Filter, Period, nothing, opened, page as grouped};
use ide_central::model::{Group, GroupKind, Line, Page as Groups, Tone};
use ide_central::wire::{AutomationRuns, Call};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::UIColor;
use splat_i18n::t;

use super::page::{Ask, At, Body, Nothing, Page, entry};
use super::run::{self, Which};
use super::{areas, cells, inputs, now, plans, written};
use crate::hub_model::pages::Area;
use crate::hub_model::rows::look;
use crate::hub_model::runs as model;
use crate::list::{ListController, Row, Screen, Section};
use crate::screen;

#[derive(Default)]
struct All {
    filter: Cell<Filter>,
    period: Cell<Period>,
}

pub(super) fn page(mtm: MainThreadMarker, at: &At) -> Retained<ListController> {
    let (_, list) = Page::open(mtm, Area::Plans.title(), at, All::default());
    let at = at.clone();
    let open = list.hold(move |list| areas::push(list, &plans::page(list.mtm(), t("Einrichtung"), &at)));
    let set_up = screen::bar_item(mtm, t("Einrichten"), None, false, open);
    list.navigationItem().setRightBarButtonItem(Some(&set_up));
    list
}

/// Reads what runs by itself with the runs of `period`.
pub(super) fn of(period: Period) -> Ask<AutomationRuns> {
    let call = Call::AutomationRuns {
        since: period.since(now()),
    };
    Box::new(move |asker| asker.read(&call))
}

impl Body for All {
    type What = AutomationRuns;

    fn asks(&self) -> Ask<AutomationRuns> {
        of(self.period.get())
    }

    fn sections(&self, page: &Page<All>, runs: &AutomationRuns, list: &ListController) -> Vec<Section> {
        let mtm = list.mtm();
        let mut sections = vec![choices(page, list)];
        match grouped(Some(runs), (self.filter.get(), self.period.get()), now()) {
            Groups::Groups(groups) => sections.extend(groups.into_iter().map(|group| section(page, runs, group, list))),
            _ => sections.push(Section {
                rows: vec![Row::plain(entry(
                    mtm,
                    ("clock.badge.checkmark", &UIColor::secondaryLabelColor()),
                    nothing(Some(runs), self.filter.get()),
                    "",
                ))],
                ..Section::default()
            }),
        }
        sections
    }

    fn nothing(&self) -> Nothing {
        ("clock", t("Automationen"), None)
    }
}

/// What the list shows, and of which time where that matters.
fn choices(page: &Page<All>, list: &ListController) -> Section {
    let mtm = list.mtm();
    let filter = page.body.filter.get();
    let named = |title: &str| (title.to_owned(), true);
    let mut rows = vec![{
        let (page, weak) = (page.clone(), objc2::rc::Weak::from(list));
        let chosen = Filter::ALL.iter().position(|known| *known == filter);
        let pick = move |at: usize| {
            if let (Some(filter), Some(list)) = (Filter::ALL.get(at), weak.load()) {
                page.body.filter.set(*filter);
                page.draw(&list);
            }
        };
        let choices = Filter::ALL.map(|filter| named(filter.title()));
        Row::holding(
            mtm,
            inputs::menu(mtm, t("Zeigen"), &choices, chosen, Some(Box::new(pick))),
        )
    }];
    if filter.is_timed() {
        let (page, weak) = (page.clone(), objc2::rc::Weak::from(list));
        let chosen = Period::ALL.iter().position(|known| *known == page.body.period.get());
        let pick = move |at: usize| {
            if let (Some(period), Some(list)) = (Period::ALL.get(at), weak.load()) {
                page.body.period.set(*period);
                page.draw(&list);
                page.load(&list);
            }
        };
        let choices = Period::ALL.map(|period| named(period.title()));
        rows.push(Row::holding(
            mtm,
            inputs::menu(mtm, t("Zeitraum"), &choices, chosen, Some(Box::new(pick))),
        ));
    }
    Section {
        rows,
        ..Section::default()
    }
}

fn section(page: &Page<All>, runs: &AutomationRuns, group: Group, list: &ListController) -> Section {
    let held = runs.paused && group.kind == GroupKind::Planned;
    let rows = group.lines.into_iter().map(|line| row(page, runs, line, list));
    Section {
        header: Some(group.kind.title().to_owned()),
        footer: held.then(|| plans::paused().to_owned()),
        rows: rows.collect(),
    }
}

fn row(page: &Page<All>, runs: &AutomationRuns, line: Line, list: &ListController) -> Row {
    let mtm = list.mtm();
    let tint = cells::colour(look(line.tone));
    let mut below = line.below(now(), written);
    if line.tone == Tone::Tells && !line.detail.is_empty() {
        below = format!("{below}\n{}", line.detail);
    }
    let content = entry(mtm, (line.symbol, &tint), &line.title, &below);
    let is_new = line.place.automation.as_ref().is_some_and(|automation| {
        let of = model::find(runs, &automation.automation);
        of.zip(automation.run)
            .is_some_and(|(of, started)| model::is_new(of, started))
    });
    if let Some((of, alike, from)) = opened(runs, &line).filter(|_| line.id.starts_with("more:")) {
        let which = Which::of(&line.place, false);
        let started = alike[from..].iter().map(|run| run.started).collect();
        let (at, name) = (page.at.clone(), of.listed.automation.name.clone());
        return Row::opening(content, move |list| {
            let page = run::past(list.mtm(), &at, &name, which.clone()?, Vec::clone(&started));
            Some(Retained::into_super(Retained::into_super(page)))
        });
    }
    let (at, place) = (page.at.clone(), line.place);
    Row::opening(content, move |list| {
        let which = Which::of(&place, is_new)?;
        Some(Retained::into_super(Retained::into_super(run::page(
            list.mtm(),
            &at,
            which,
        ))))
    })
}
