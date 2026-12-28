//! The lower half of an automation's tab: how it stands, "Jetzt ausführen" and its last runs (E594, E595).

use std::cell::RefCell;

use ide_automations::wire::ListedAutomation;
use ide_automations::{Need, Outcome, Run};
use ide_ui_common::build;
use ide_ui_common::util::{ns, set_label};
use ide_ui_settings::form::{self as page, Row};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSAccessibility, NSButton, NSStackView, NSView};
use splat_i18n::t;

use super::AutomationTab;
use crate::model::{Words, detail, heading, wants};
use crate::when::{day_and_time, weekdays};

pub(super) struct History {
    column: Retained<NSStackView>,
    run: RefCell<Option<Retained<NSButton>>>,
    /// What it shows, so the same again leaves the buttons as they are.
    shown: RefCell<Option<(String, bool, Vec<Run>)>>,
}

impl History {
    pub(super) fn new(mtm: MainThreadMarker) -> History {
        let column = page::stack(mtm, &[]);
        History {
            column,
            run: RefCell::default(),
            shown: RefCell::default(),
        }
    }

    pub(super) fn allow_run(&self, clean: bool) {
        if let Some(button) = self.run.borrow().as_ref() {
            let running = self.shown.borrow().as_ref().is_some_and(|(_, running, _)| *running);
            button.setEnabled(clean && !running);
            let why = (!clean).then(|| ns(t("Sichere die Änderungen vor dem Probelauf.")));
            button.setToolTip(why.as_deref());
            button.setAccessibilityHelp(why.as_deref());
        }
    }

    pub(super) fn views(&self) -> Vec<Retained<NSView>> {
        vec![self.column.clone().into_super()]
    }

    /// Shows how `entry` stands and its `runs`, the latest first; nothing for an automation nobody saved.
    pub(super) fn show(&self, tab: &AutomationTab, entry: Option<&ListedAutomation>, paused: bool, runs: &[Run]) {
        let days = weekdays();
        let words = Words {
            time: &day_and_time,
            days: &days,
        };
        let stands = entry.map(|entry| detail(entry, paused, &words)).unwrap_or_default();
        let running = runs.first().is_some_and(Run::is_running);
        let now = Some((stands.clone(), running, runs.to_vec()));
        if *self.shown.borrow() == now {
            return;
        }
        *self.shown.borrow_mut() = now;
        for old in self.column.arrangedSubviews().iter() {
            old.removeFromSuperview();
        }
        self.run.take();
        if entry.is_none() {
            return;
        }
        let mtm = tab.mtm();
        let run = build::push_button(mtm, t("Jetzt ausführen"), tab, sel!(ideAutomationRunNow:));
        *self.run.borrow_mut() = Some(run.clone());
        let next = page::flexible_grid(mtm, &[Row::new(mtm, t("Probelauf"), &run).detail(mtm, &stands)]);
        let rows: Vec<Row> = (runs.iter().enumerate())
            .map(|(place, run)| row(tab, place, run, &words))
            .collect();
        let runs = if rows.is_empty() {
            page::note(mtm, t("Noch kein Lauf."))
        } else {
            page::flexible_grid(mtm, &rows)
        };
        let views = [page::heading(mtm, t("Verlauf")), next, runs];
        // A stack inside the page's stack, whose own rooms between the views the form's helper sets.
        let inner = super::section_stack(mtm, &views);
        ide_ui_common::scale::follow(&inner);
        build::add_full_width(&self.column, &inner);
    }
}

/// The row of `run`, whose buttons carry its `place`.
fn row(tab: &AutomationTab, place: usize, run: &Run, words: &Words) -> Row {
    let mtm = tab.mtm();
    let title = heading(run, words);
    let button = |name: &str, action: Sel| -> Retained<NSButton> {
        let button = build::small_button(mtm, name, tab, action);
        button.setTag(isize::try_from(place).unwrap_or(-1));
        set_label(&button, Some(&format!("{name}, {title}")));
        button
    };
    let mut buttons = Vec::new();
    if matches!(run.need, Some(Need::Finding | Need::Failure | Need::Unknown)) {
        buttons.push(button(t("Erledigt"), sel!(ideAutomationRunSeen:)));
    }
    if run.orders.len() > 1 {
        let count = splat_i18n::tf("{} Aufträge", &[&run.orders.len().to_string()]);
        let orders = objc2_app_kit::NSPopUpButton::new(mtm);
        orders.setPullsDown(true);
        orders.setControlSize(objc2_app_kit::NSControlSize::Small);
        orders.addItemWithTitle(&ns(&count));
        set_label(&orders, Some(&format!("{count}, {title}")));
        if let Some(menu) = orders.menu() {
            crate::add_orders(tab, &menu, run);
        }
        buttons.push(orders.into_super());
    } else if run.tab.is_some() || !run.orders.is_empty() {
        buttons.push(button(t("Öffnen"), sel!(ideAutomationShowRun:)));
    }
    if !run.output.trim().is_empty() {
        buttons.push(button(t("Ausgabe …"), sel!(ideAutomationOutput:)));
    }
    let views: Vec<&NSView> = buttons.iter().map(|button| &***button as &NSView).collect();
    let row = if views.is_empty() {
        Row::new(mtm, &title, &page::value(mtm, ""))
    } else {
        let controls = page::line(mtm, &views);
        Row::group(mtm, &title, &controls, &controls)
    };
    match said(run) {
        Some(said) => {
            let row = row.detail(mtm, &said);
            if let Some(field) = row.detail_field() {
                field.setToolTip(Some(&ns(&said)));
            }
            row
        }
        None => row,
    }
}

/// The line under a run: what it wants, the orders it made or why it did not start.
fn said(run: &Run) -> Option<String> {
    if run.need.is_some() {
        return Some(wants(run));
    }
    if !run.orders.is_empty() {
        let titles: Vec<&str> = run.orders.iter().map(|order| order.title.as_str()).collect();
        return Some(titles.join(", "));
    }
    (matches!(run.outcome, Outcome::Failed | Outcome::Skipped) && !run.output.trim().is_empty()).then(|| wants(run))
}
