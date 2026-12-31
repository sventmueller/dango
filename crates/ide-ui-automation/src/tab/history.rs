//! The lower half of an automation's tab: how it stands, "Jetzt ausführen" and its last runs (E594, E595).

use std::cell::RefCell;

use ide_automations::wire::{Call, ListedAutomation};
use ide_automations::{Need, Outcome, Run, RunOrder, Sent, SentStep, Work, readable};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::util::{ns, set_label};
use ide_ui_common::{build, paint, style};
use ide_ui_settings::form::{self as page, Row};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSAccessibility, NSButton, NSStackView, NSSwitch, NSView};
use objc2_foundation::NSSize;
use splat_i18n::{t, tf};

use super::AutomationTab;
use super::services::state_symbol;
use crate::host::{Answer, host, new_id};
use crate::model::{Words, detail, heading, sent, wants, why, would_send};
use crate::switch::{self, Chosen, session_trial_words};
use crate::when::{day_and_time, weekdays};

/// How the automation stands, whether it is on, whether it can have a trial, and its runs.
type Shown = (String, bool, Option<&'static str>, Vec<Run>);

/// How many of a run's steps a button's tag tells apart, more than an automation has.
const STEPS: usize = 16;

pub(super) struct History {
    column: Retained<NSStackView>,
    /// "Probelauf starten" and "Jetzt ausführen".
    starts: RefCell<Vec<Retained<NSButton>>>,
    turn: RefCell<Option<Retained<NSSwitch>>>,
    /// What it shows, so the same again leaves the buttons as they are.
    shown: RefCell<Option<Shown>>,
}

/// What a trial of `work` shows; none for work that has no trial.
fn trial_of(work: &Work) -> Option<&'static str> {
    match work {
        Work::Session(_) => Some(session_trial_words()),
        Work::Connected(_) => Some(t("Zeigt, was die Schritte senden würden. Gesendet wird nichts.")),
        _ => None,
    }
}

impl History {
    pub(super) fn new(mtm: MainThreadMarker) -> History {
        let column = page::sections(mtm);
        History {
            column,
            starts: RefCell::default(),
            turn: RefCell::default(),
            shown: RefCell::default(),
        }
    }

    /// Lets the user start a run unless `held` says why not.
    pub(super) fn allow_run(&self, held: Option<&str>) {
        let running =
            (self.shown.borrow().as_ref()).is_some_and(|(.., runs)| runs.first().is_some_and(Run::is_running));
        for button in self.starts.borrow().iter() {
            button.setEnabled(held.is_none() && !running);
            let why = held.filter(|why| !why.is_empty()).map(ns);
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
        let is_on = entry.is_some_and(|entry| entry.automation.on);
        let trial = entry.and_then(|entry| trial_of(&entry.automation.work));
        let now = Some((stands.clone(), is_on, trial, runs.to_vec()));
        if *self.shown.borrow() == now {
            return;
        }
        *self.shown.borrow_mut() = now;
        for old in self.column.arrangedSubviews().iter() {
            old.removeFromSuperview();
        }
        self.starts.take();
        self.turn.take();
        if entry.is_none() {
            return;
        }
        let mtm = tab.mtm();
        let next = page::flexible_grid(mtm, &self.starts_of(tab, &stands, is_on, trial));
        let rows: Vec<Row> = (runs.iter().enumerate())
            .flat_map(|(place, run)| {
                let steps =
                    (run.steps.iter().enumerate()).map(move |(at, step)| step_row(tab, place * STEPS + at, step));
                std::iter::once(row(tab, place, run, &words)).chain(steps)
            })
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

    /// The rows that start a run, and for work with connected services the trial first and what switches it on.
    fn starts_of(&self, tab: &AutomationTab, stands: &str, is_on: bool, trial: Option<&'static str>) -> Vec<Row> {
        let mtm = tab.mtm();
        let run = build::push_button(mtm, t("Jetzt ausführen"), tab, sel!(ideAutomationRunNow:));
        self.starts.borrow_mut().push(run.clone());
        let Some(shows) = trial else {
            return vec![Row::new(mtm, t("Probelauf"), &run).detail(mtm, stands)];
        };
        let trial = build::push_button(mtm, t("Probelauf starten"), tab, sel!(ideAutomationTrial:));
        self.starts.borrow_mut().push(trial.clone());
        let turn = page::switch(mtm, tab, sel!(ideAutomationTurn:), is_on);
        *self.turn.borrow_mut() = Some(turn.clone());
        vec![
            Row::new(mtm, t("Probelauf"), &trial).detail(mtm, shows),
            Row::new(mtm, t("Eingeschaltet"), &turn).detail(mtm, stands),
            Row::new(mtm, t("Ausführen"), &run).detail(mtm, t("Führt auch die Schritte nach dem Lauf aus.")),
        ]
    }

    fn turn_to(&self, on: bool) {
        if let Some(turn) = self.turn.borrow().as_ref() {
            turn.setState(isize::from(on));
        }
    }
}

/// The row of what a run sent, under the run's own.
fn step_row(tab: &AutomationTab, tag: usize, step: &SentStep) -> Row {
    let mtm = tab.mtm();
    let (name, colour) = match step.sent {
        Sent::Done => ("checkmark.circle.fill", paint::green()),
        Sent::Shown => ("eye", paint::gray()),
        Sent::Failed => ("xmark.octagon.fill", paint::red()),
        Sent::Unclear => ("questionmark.circle.fill", paint::orange()),
    };
    let title = format!("{} · {}", step.connection, step.action);
    let control: Retained<NSView> = if would_send(step).is_some_and(|(_, more)| more) {
        let words = t("Ganzer Text …");
        let whole = build::small_button(mtm, words, tab, sel!(ideAutomationSentText:));
        whole.setTag(isize::try_from(tag).unwrap_or(-1));
        set_label(&whole, Some(&format!("{words}, {title}")));
        whole.into_super().into_super()
    } else {
        let nothing = NSView::new(mtm);
        build::fixed_width(&nothing, 0.0);
        nothing
    };
    Row::new(mtm, &title, &control)
        .detail(mtm, &sent(step))
        .before(&state_symbol(mtm, name, &colour))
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
    if run.need == Some(Need::SignIn) {
        buttons.push(button(t("Konnektoren öffnen …"), sel!(ideAutomationServices:)));
    }
    if matches!(
        run.need,
        Some(Need::Finding | Need::Failure | Need::SignIn | Need::Unclear | Need::Unknown)
    ) {
        buttons.push(button(t("Erledigt"), sel!(ideAutomationRunSeen:)));
    }
    if run.orders.len() > 1 {
        let count = tf("{} Aufträge", &[&run.orders.len().to_string()]);
        let orders = objc2_app_kit::NSPopUpButton::new(mtm);
        orders.setPullsDown(true);
        orders.setControlSize(objc2_app_kit::NSControlSize::Small);
        orders.addItemWithTitle(&ns(&count));
        set_label(&orders, Some(&format!("{count}, {title}")));
        if let Some(menu) = orders.menu() {
            crate::orders::add_orders(tab, &menu, run);
        }
        buttons.push(orders.into_super());
    } else if run.tab.is_some() || crate::orders::first_here(run).is_some() {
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
        let line = |order: &RunOrder| match &order.server {
            // How it ended there is all that this server knows of it.
            Some(server) if run.output.is_empty() => format!("{} · {server}", order.title),
            Some(_) => run.output.trim().to_owned(),
            None => order.title.clone(),
        };
        return Some(run.orders.iter().map(line).collect::<Vec<_>>().join(", "));
    }
    let is_cut = matches!(run.outcome, Outcome::Failed | Outcome::Skipped | Outcome::Stopped);
    why(run).filter(|_| is_cut)
}

/// The runs of the tab's automation, and what starts one.
impl AutomationTab {
    pub(super) fn run(&self, dry: bool) {
        let id = self.ivars().id.clone();
        self.change(Call::Run {
            id,
            once: new_id(),
            dry,
        });
    }

    /// Switches the automation on or off, on without a trial only after a question.
    pub(super) fn turn(&self, on: bool) {
        let (Some(entry), Some(place)) = (self.entry(), self.place()) else {
            return self.settle_switch();
        };
        let me = Weak::from(self);
        let then = move |chosen| {
            let Some(me) = me.load() else { return };
            if chosen != Chosen::Switch {
                me.settle_switch();
            }
            match chosen {
                Chosen::Switch => {
                    let id = me.ivars().id.clone();
                    me.change(Call::Switch { id, on });
                }
                Chosen::Trial => me.run(true),
                Chosen::Nothing => {}
            }
        };
        switch::ask(self.ivars().window, &place, &entry.automation, on, then);
    }

    /// Shows the switch as the server has it.
    pub(super) fn settle_switch(&self) {
        let on = self.entry().is_some_and(|entry| entry.automation.on);
        if let Some(history) = self.ivars().history.get() {
            history.turn_to(on);
        }
    }

    /// Takes a switch that turned elsewhere into the edits nobody saved yet, so saving them does not turn it back.
    pub(super) fn follow_switch(&self, on: bool) {
        let ivars = self.ivars();
        let edited = {
            let mut draft = ivars.draft.borrow_mut();
            if let Some(draft) = draft.as_mut() {
                draft.on = on;
            }
            draft.clone()
        };
        if edited.is_some() {
            self.keep(edited);
        }
    }

    /// Scrolls to the trial, which comes next for an automation made of a template.
    pub(super) fn show_history(&self) {
        self.layoutSubtreeIfNeeded();
        if let Some(history) = self.ivars().history.get() {
            history.column.scrollRectToVisible(history.column.bounds());
        }
    }

    /// Shows the whole text that a trial's step would have sent.
    pub(super) fn show_sent(&self, sender: Option<&AnyObject>) {
        let Some(tag) = build::place_of(sender) else { return };
        let run = self.runs().into_iter().nth(tag / STEPS);
        let step = run.and_then(|run| run.steps.into_iter().nth(tag % STEPS));
        if let Some(text) = step.and_then(|step| step.text) {
            self.show_text(&text);
        }
    }

    /// The runs the tab lists, the latest first.
    pub(super) fn runs(&self) -> Vec<Run> {
        match &*self.ivars().runs.borrow() {
            Some(runs) => runs.clone(),
            None => self.entry().and_then(|entry| entry.last).into_iter().collect(),
        }
    }

    pub(super) fn draw_history(&self) {
        if let Some(history) = self.ivars().history.get() {
            let entry = self.entry();
            let paused = self
                .ivars()
                .listed
                .borrow()
                .as_ref()
                .is_some_and(|listed| listed.paused);
            let runs = match self.ivars().services.borrow().as_ref() {
                Some(services) => services.titled(self.runs()),
                None => self.runs(),
            };
            history.show(self, entry.as_ref(), paused, &runs);
            history.allow_run(self.held());
        }
    }

    /// The run whose row the button `sender` is in.
    pub(super) fn run_of(&self, sender: Option<&AnyObject>) -> Option<Run> {
        let place = build::place_of(sender)?;
        self.runs().into_iter().nth(place)
    }

    pub(super) fn show_run(&self, run: &Run) {
        let window = self.ivars().window.id();
        let shown = (crate::orders::first_here(run)).is_some_and(|order| host().show_order(window, &order.id))
            || (run.tab.as_ref()).is_some_and(|tab| host().show_tab(window, tab));
        if !shown {
            self.tell(
                t("Der Tab dieses Laufs ist nicht mehr offen"),
                t("Der nächste Lauf ersetzt den Tab des vorigen. Die Ausgabe bleibt im Verlauf."),
            );
        }
    }

    pub(super) fn show_output(&self, started: u64) {
        let id = self.ivars().id.clone();
        let started = Some(started);
        self.ask(Call::Output { id, started }, |me, answer| match answer {
            Ok(Answer::Run(run)) => {
                let is_script = (me.entry()).is_some_and(|entry| matches!(entry.automation.work, Work::Script { .. }));
                if is_script {
                    me.show_text(&run.output);
                } else {
                    me.show_text(&readable(&run.output));
                }
            }
            Ok(_) => {}
            Err(why) => me.tell(t("Das hat der Server nicht ausgeführt"), &why.0),
        });
    }

    pub(super) fn show_text(&self, output: &str) {
        let Some(window) = self.ivars().window.window() else {
            return;
        };
        let mtm = self.mtm();
        let text = if output.trim().is_empty() {
            t("Keine Ausgabe.")
        } else {
            output
        };
        let font = style::mono(style::SMALL);
        let field = ide_ui_common::alert::text::field(mtm, NSSize::new(480.0, 260.0), &font, text, Some(t("Ausgabe")));
        let name = self.entry().map(|entry| entry.automation.name).unwrap_or_default();
        Alert::new(mtm, &tf("Ausgabe von „{}“", &[&name]))
            .accessory(&field)
            .button(t("OK"), Role::Plain)
            .sheet(&window, |_| {});
    }
}
