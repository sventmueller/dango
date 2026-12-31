//! One reminder or report of the central workspace.

use ide_automations::Run;
use ide_automations::wire::ListedAutomation;
use ide_central::model::plans::{below, is_reminder, unseen};
use ide_central::wire::{Call, EntryPlace, Plans};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::UIColor;
use splat_i18n::{t, tf};

use super::page::{Ask, At, Body, Nothing, Page, deed, entry, small_title};
use super::plan_form::Purpose;
use super::plans::{all, change, remove, seen, with_words, zoned};
use super::run::{self, Which};
use crate::hub_model::plans::{self as model, Way};
use crate::list::{ListController, Row, Section};
use crate::screen;

pub(super) struct One {
    id: String,
}

pub(super) fn page(mtm: MainThreadMarker, at: &At, id: &str) -> Retained<ListController> {
    let (_, list) = Page::open(mtm, t("Automation"), at, One { id: id.to_owned() });
    small_title(&list);
    list
}

impl Purpose for One {}

impl Body for One {
    type What = Plans;

    fn asks(&self) -> Ask<Plans> {
        all()
    }

    fn sections(&self, page: &Page<One>, plans: &Plans, list: &ListController) -> Vec<Section> {
        let mtm = list.mtm();
        let Some(listed) = model::find(plans, &self.id) else {
            list.navigationItem().setRightBarButtonItem(None);
            return Vec::new();
        };
        let current = page.is_current();
        self.show_edit(page, listed, list, current);
        let sign = if is_reminder(listed) { "bell" } else { "doc.text" };
        let words = with_words(|words| below(listed, words));
        let mut rows = vec![Row::plain(entry(
            mtm,
            (sign, &UIColor::tintColor()),
            &listed.automation.name,
            &words,
        ))];
        if !listed.waits {
            rows.push(on(page, listed, current, mtm, list));
        }
        let mut sections = vec![Section {
            footer: zoned(plans.offset),
            rows,
            ..Section::default()
        }];
        if let Some(text) = asked(listed) {
            sections.push(Section {
                header: Some(
                    if is_reminder(listed) {
                        t("Woran sie erinnert")
                    } else {
                        t("Was der Bericht zusammenfasst")
                    }
                    .to_owned(),
                ),
                rows: vec![Row::plain(entry(mtm, ("", &UIColor::labelColor()), &text, ""))],
                ..Section::default()
            });
        }
        sections.extend(results(page, listed, list));
        sections.push(deeds(page, listed, current, list));
        sections
    }

    fn nothing(&self) -> Nothing {
        ("clock", t("Diese Automation gibt es nicht mehr."), None)
    }
}

/// What the user wrote for it to do.
fn asked(listed: &ListedAutomation) -> Option<String> {
    let draft = model::draft(&listed.automation, Way::Change, 0)?;
    (draft.text != listed.automation.name).then_some(draft.text)
}

impl One {
    fn show_edit(&self, page: &Page<One>, listed: &ListedAutomation, list: &ListController, current: bool) {
        let (page, automation) = (page.clone(), listed.automation.clone());
        let way = if listed.waits { Way::Agree } else { Way::Change };
        let title = if listed.waits {
            t("Prüfen …")
        } else {
            t("Bearbeiten")
        };
        let edit = list.hold(move |list| change(list, &page, &automation, way));
        let item = screen::bar_item(list.mtm(), title, None, listed.waits, edit);
        item.setEnabled(current);
        list.navigationItem().setRightBarButtonItem(Some(&item));
    }
}

fn on(page: &Page<One>, listed: &ListedAutomation, current: bool, mtm: MainThreadMarker, list: &ListController) -> Row {
    let title = t("Eingeschaltet");
    let content = entry(mtm, ("", &UIColor::labelColor()), title, "");
    let (page, plan) = (page.clone(), listed.automation.id.clone());
    let weak = objc2::rc::Weak::from(list);
    let turned = move |on| {
        let call = Call::SwitchPlan { plan: plan.clone(), on };
        if let Some(list) = weak.load() {
            page.alter(&list, move |asker| asker.change(&call), |_, _, _| {});
        }
    };
    Row {
        accessory: Some(super::inputs::switch(
            mtm,
            title,
            listed.automation.on,
            current.then(|| Box::new(turned) as Box<dyn Fn(bool)>),
        )),
        ..Row::plain(content)
    }
}

fn results(page: &Page<One>, listed: &ListedAutomation, list: &ListController) -> Option<Section> {
    let rows = with_words(|words| {
        let results = model::results(listed, words);
        let rows = results.into_iter().map(|(run, heading, new)| {
            let tint = if new {
                UIColor::systemOrangeColor()
            } else {
                UIColor::secondaryLabelColor()
            };
            let sign = if new { "circle.fill" } else { "doc.text" };
            let below = if new { t("Neues Ergebnis") } else { "" };
            let content = entry(list.mtm(), (sign, &tint), &heading, below);
            let (at, plan, started) = (page.at.clone(), listed.automation.clone(), run.started);
            Row::opening(content, move |list| {
                let which = Which {
                    id: plan.id.clone(),
                    name: plan.name.clone(),
                    started: Some(started),
                    is_new: new,
                    place: EntryPlace::default(),
                };
                let page = run::log(list.mtm(), &at, which, false);
                Some(Retained::into_super(Retained::into_super(page)))
            })
        });
        rows.collect::<Vec<Row>>()
    });
    (!rows.is_empty()).then(|| Section {
        header: Some(t("Ergebnisse").to_owned()),
        rows,
        ..Section::default()
    })
}

fn deeds(page: &Page<One>, listed: &ListedAutomation, current: bool, list: &ListController) -> Section {
    let mtm = list.mtm();
    let mut rows = Vec::new();
    if current {
        let runs = listed.last.as_ref().is_some_and(Run::is_running);
        if is_reminder(listed) && unseen(listed).is_some() {
            let done = seen(page, listed, list);
            rows.push(Row::tapped(deed(mtm, t("Erledigt"), false), move |_| done()));
        }
        if !is_reminder(listed) && !listed.waits && !runs && !page.is_busy() {
            let (page, plan) = (page.clone(), listed.automation.id.clone());
            rows.push(Row::tapped(deed(mtm, t("Jetzt ausführen"), false), move |list| {
                let call = Call::RunPlan { plan: plan.clone() };
                page.alter(list, move |asker| asker.change(&call), |_, _, _| {});
            }));
        }
        let (page, listed) = (page.clone(), listed.clone());
        rows.push(Row::tapped(deed(mtm, t("Entfernen"), true), move |list| {
            ask_remove(&page, list, &listed, |list| {
                if let Some(navigation) = list.navigationController() {
                    navigation.popViewControllerAnimated(true);
                }
            });
        }));
    }
    Section {
        rows,
        ..Section::default()
    }
}

/// Asks before the plan `listed` goes; `then` runs once it is gone.
pub(super) fn ask_remove<B: Purpose>(
    page: &Page<B>,
    list: &ListController,
    listed: &ListedAutomation,
    then: impl Fn(&ListController) + Clone + 'static,
) {
    let title = tf("„{}“ entfernen?", &[&listed.automation.name]);
    let (page, id) = (page.clone(), listed.automation.id.clone());
    let go = list.hold(move |list| remove(&page, list, &id, then.clone()));
    screen::confirm(list, &title, model::loss(listed), t("Entfernen"), true, go);
}
