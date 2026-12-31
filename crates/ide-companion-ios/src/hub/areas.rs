//! The pages of the central workspace beside its conversation, by the menu of its start page and by what an entry leads
//! to.

use ide_central::wire::EntryPlace;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UINavigationController, UIViewController};
use splat_i18n::t;

use super::page::{At, tell};
use super::run::{self, Which};
use super::{Opens, draft, drafts, memory, plan, plans, runs, search, settings, tasks};
use crate::hub_link::with_hub;
use crate::hub_model::pages::Area;
use crate::list::ListController;

/// Opens nothing, for pages without an entry that leads into a project.
pub(super) struct Nowhere;

impl Opens for Nowhere {
    fn open(&self, _place: &EntryPlace, _prefix: &str, _onto: &UINavigationController) -> bool {
        false
    }

    fn settings(&self, _onto: &UINavigationController) {}
}

/// The page of `area`, or what of it has the id `id`; of an automation the run that began at the time
/// after a slash, or without a time how a project set it up.
pub(super) fn page(mtm: MainThreadMarker, at: &At, area: Area, id: Option<&str>) -> Retained<UIViewController> {
    let list = match (area, id) {
        (Area::Drafts, Some(id)) => draft::page(mtm, at, id),
        (Area::Drafts, None) => drafts::page(mtm, at),
        (Area::Plans, Some(id)) => match id.split_once('/') {
            Some((id, started)) => run::page(mtm, at, Which::named(id, started.parse().ok())),
            None => plan::page(mtm, at, id),
        },
        (Area::Plans, None) if knows_runs(mtm) => runs::page(mtm, at),
        (Area::Plans, None) => plans::page(mtm, area.title(), at),
        (Area::Tasks, _) => tasks::page(mtm, at),
        (Area::Memory, _) => memory::page(mtm, at),
        (Area::Search, _) => search::page(mtm, at),
        (Area::Settings, _) => settings::page(mtm, at),
    };
    Retained::into_super(Retained::into_super(list))
}

/// Whether the server that shows tells of the runs of all automations.
fn knows_runs(mtm: MainThreadMarker) -> bool {
    with_hub(mtm, |hub| hub.held().is_some_and(|held| held.takes_files)) == Some(true)
}

/// The page of the automation `place` is about, unless the server does not tell of it or what its run started says
/// more.
pub(super) fn automation(mtm: MainThreadMarker, at: &At, place: &EntryPlace) -> Option<Retained<UIViewController>> {
    let started = place.tab.is_some() || place.thread.is_some() || place.order.is_some();
    if started || !knows_runs(mtm) {
        return None;
    }
    let list = run::page(mtm, at, Which::of(place, false)?);
    Some(Retained::into_super(Retained::into_super(list)))
}

pub(super) fn push(list: &ListController, page: &UIViewController) {
    if let Some(navigation) = list.navigationController() {
        navigation.pushViewController_animated(page, true);
    }
}

/// Pushes what `place` names in a project onto the pages above `list`.
pub(super) fn go(list: &ListController, at: &At, place: &EntryPlace) {
    if let Some(page) = automation(list.mtm(), at, place) {
        return push(list, &page);
    }
    let there = (list.navigationController()).is_some_and(|onto| at.opens.open(place, &at.prefix, &onto));
    if !there {
        let why = t("Das iPhone kennt diesen Arbeitsbereich noch nicht, oder er ist am Mac nicht mehr offen.");
        tell(list, t("Nicht gefunden"), why);
    }
}
