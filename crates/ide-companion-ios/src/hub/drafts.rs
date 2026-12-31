//! The drafts of the central agent, those that wait for the user first (docs/phase-43.md, E628).

use ide_central::model::GroupKind;
use ide_central::model::draft::asks_before_discard;
use ide_central::wire::{Call, Draft, DraftDeed, Drafts};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::UIColor;
use splat_i18n::t;

use super::page::{Ask, At, Body, Nothing, Page, entry};
use super::{draft, written};
use crate::hub_model::drafts::{Line, lines};
use crate::hub_model::pages::Area;
use crate::list::{ListController, Row, Section};
use crate::screen;

struct All;

pub(super) fn page(mtm: MainThreadMarker, at: &At) -> Retained<ListController> {
    Page::open(mtm, Area::Drafts.title(), at, All).1
}

impl Body for All {
    type What = Drafts;

    fn asks(&self) -> Ask<Drafts> {
        Box::new(|asker| asker.read(&Call::Drafts {}))
    }

    fn sections(&self, page: &Page<All>, drafts: &Drafts, list: &ListController) -> Vec<Section> {
        let (open, through) = lines(drafts, &|at| written(at).date);
        let rows = |lines: Vec<Line>| lines.into_iter().map(|line| row(page, drafts, &line, list)).collect();
        let open = Section {
            header: Some(GroupKind::Waiting.title().to_owned()),
            footer: Some(t("Nichts davon geht hinaus, bevor du es gelesen und gesendet hast.").to_owned()),
            rows: rows(open),
        };
        let through = Section {
            header: Some(t("Gesendet").to_owned()),
            rows: rows(through),
            ..Section::default()
        };
        let sections = [open, through].into_iter();
        sections.filter(|section| !section.rows.is_empty()).collect()
    }

    fn nothing(&self) -> Nothing {
        let words = t("Bitte die Zentrale, eine Nachricht oder ein Ticket zu schreiben. Senden kannst nur du.");
        ("square.and.pencil", t("Keine Entwürfe"), Some(words))
    }
}

fn row(page: &Page<All>, drafts: &Drafts, line: &Line, list: &ListController) -> Row {
    let mtm = list.mtm();
    let tint = if line.fails {
        UIColor::systemOrangeColor()
    } else {
        UIColor::tintColor()
    };
    let (at, id) = (page.at.clone(), line.id.clone());
    let content = entry(mtm, (line.symbol, &tint), &line.title, &line.below);
    let mut row = Row::opening(content, move |list| {
        let page = draft::page(list.mtm(), &at, &id);
        Some(Retained::into_super(Retained::into_super(page)))
    });
    let known = drafts.drafts.iter().find(|draft| draft.id == line.id);
    let Some(draft) = known.filter(|_| page.is_current()).cloned() else {
        return row;
    };
    let drop = |page: Page<All>| {
        let draft = draft.clone();
        list.hold(move |list| discard(&page, &draft, list))
    };
    let red = UIColor::systemRedColor();
    row.swipes = vec![screen::swipe(mtm, t("Verwerfen"), "trash", &red, drop(page.clone()))];
    row.menu = vec![screen::destructive(mtm, t("Verwerfen"), "trash", drop(page.clone()))];
    row
}

fn discard(page: &Page<All>, draft: &Draft, list: &ListController) {
    let call = Call::UseDraft {
        draft: draft.id.clone(),
        revision: draft.revision,
        deed: DraftDeed::Discard {},
    };
    let page = page.clone();
    let go = list.hold(move |list| {
        let call = call.clone();
        page.alter(list, move |asker| asker.change(&call), |_, _, _| {});
    });
    if asks_before_discard(draft) {
        ask_discard(list, go);
    } else {
        go();
    }
}

/// Asks before the text and the files of a draft go for good.
pub(super) fn ask_discard(list: &ListController, go: impl Fn() + 'static) {
    let words = t("Text und Anhänge werden gelöscht. Das lässt sich nicht widerrufen.");
    screen::confirm(list, t("Diesen Entwurf verwerfen?"), words, t("Verwerfen"), true, go);
}
