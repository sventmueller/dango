//! The box that says where the central workspace is, with what the user can decide about it (E639, R263).

use ide_core::explain::Explained;
use ide_peering::wire::{CentralPlace, CentralStep};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::build;
use ide_ui_common::style::space;
use ide_ui_common::util::ns;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSAlertSecondButtonReturn, NSView};
use splat_i18n::{t, tf};

use super::moving::MovingSheet;
use super::{Act, LinksSection};
use crate::form::{self, Row};
use crate::model::links::Place;
use crate::model::moving::{self, Deed, Key};
use crate::server_network::day_and_time;

/// How many buttons stand beside each other.
const BESIDE: usize = 2;

impl LinksSection {
    /// The box under its heading with its buttons; none where no server knows of a central workspace.
    pub(super) fn central_views(&self, places: &[Place]) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let Some(standing) = moving::standing(places, &day_and_time) else {
            return Vec::new();
        };
        if standing.lines.is_empty() && standing.old.is_empty() && standing.offers.is_empty() {
            return Vec::new();
        }
        let mut views = vec![form::heading(mtm, t("Zentrale"))];
        if let Some(why) = &standing.problem {
            let problem = form::problem(mtm);
            problem.setStringValue(&ns(why));
            problem.setHidden(false);
            views.push(problem.into_super().into_super());
        }
        let state = standing.lines.iter().map(|line| {
            let line = build::wrapping(mtm, line);
            line.setPreferredMaxLayoutWidth(form::TEXT);
            line
        });
        let old = (standing.old.iter()).map(|line| form::note_field(mtm, line, form::TEXT));
        let lines: Vec<_> = state.chain(old).collect();
        if !lines.is_empty() {
            let lines: Vec<&NSView> = lines.iter().map(|line| &***line as &NSView).collect();
            let column = build::column(mtm, space::S, &lines);
            // As wide as the row, or the row would put it at its trailing edge.
            build::fixed_width(&column, form::TEXT);
            views.push(form::grid(mtm, &[Row::under(&column)]));
        }
        for offers in standing.offers.chunks(BESIDE) {
            let buttons: Vec<_> = (offers.iter())
                .map(|offer| {
                    let button = build::button(mtm, &offer.title, self, sel!(ideLinksCentral:));
                    self.hold(Act::Central(offer.deed.clone()), &button);
                    button
                })
                .collect();
            let buttons: Vec<&NSView> = buttons.iter().map(|button| &***button as &NSView).collect();
            views.push(form::trailing(mtm, &build::row(mtm, space::M, &buttons)));
        }
        views
    }

    /// Does what the user wants, once they said so again where something is given up.
    pub(super) fn decide(&self, deed: Deed) {
        match deed {
            Deed::Move => self.open_moving(),
            Deed::Back(at) => self.steps(vec![(at, CentralStep::Stop {})]),
            Deed::Begin { at, arrived: false } => self.steps(vec![(at, CentralStep::Begin { arrived: false })]),
            Deed::Begin { at, arrived: true } => self.ask(
                t("Angekommene Zentrale beginnen?"),
                t("Tu das nur, wenn sie auf dem bisherigen Server nicht mehr arbeitet. Sonst hast du zwei, die nichts voneinander wissen."),
                t("Beginnen"),
                vec![(at, CentralStep::Begin { arrived: true })],
            ),
            Deed::Keep { keep, others } => self.ask(
                &keep.say(t("Zentrale auf diesem Mac behalten?"), |name| {
                    tf("Zentrale auf {} behalten?", &[name])
                }),
                t("Die andere gibt ihr Recht endgültig ab. Ihr Verlauf, ihre Notizen und Entwürfe werden nicht übernommen und nach 30 Tagen gelöscht."),
                t("Andere aufgeben"),
                others.into_iter().map(|at| (at, CentralStep::GiveUp {})).collect(),
            ),
            Deed::DropOld(at) => self.ask(
                t("Alte Kopie löschen?"),
                t("Verlauf, Notizen und Entwürfe dieser Kopie sind danach nicht mehr wiederherzustellen. Die Zentrale, die jetzt arbeitet, bleibt."),
                t("Löschen"),
                vec![(at, CentralStep::DropOld {})],
            ),
        }
    }

    fn ask(&self, question: &str, more: &str, go: &str, steps: Vec<(Key, CentralStep)>) {
        let Some(window) = self.window() else { return };
        let alert = Alert::new(self.mtm(), question)
            .warning()
            .informative(more)
            .button(t("Abbrechen"), Role::CancelOnReturn)
            .button(go, Role::Destructive);
        let me = Weak::from(self);
        alert.sheet(&window, move |response| {
            if response == NSAlertSecondButtonReturn
                && let Some(me) = me.load()
            {
                me.steps(steps);
            }
        });
    }

    /// Has the servers carry out `steps`, one after the other as far as they agree, and reads them anew.
    fn steps(&self, mut steps: Vec<(Key, CentralStep)>) {
        self.ivars().acted.set(self.ivars().acted.get() + 1);
        if steps.is_empty() {
            self.fail(None);
            return self.read();
        }
        let (at, step) = steps.remove(0);
        let me = Weak::from(self);
        let then = move |done: Result<CentralPlace, Explained>| {
            let Some(me) = me.load() else { return };
            match done {
                Ok(_) => me.steps(steps),
                Err(Explained(why)) => {
                    me.fail(Some(why));
                    me.read();
                }
            }
        };
        self.with_host(|host| host.central_step(at.as_deref(), step, Box::new(then)));
    }

    fn open_moving(&self) {
        let Some(window) = self.window().filter(|window| window.attachedSheet().is_none()) else {
            return;
        };
        let plan = {
            let shown = self.ivars().shown.borrow();
            shown.places.as_deref().and_then(moving::plan)
        };
        if let Some(plan) = plan {
            let sheet = MovingSheet::new(self, plan);
            sheet.begin(&window);
            *self.ivars().moving.borrow_mut() = Some(sheet);
        }
    }

    /// The sheet of a move closed, which may have changed something.
    pub(super) fn moving_ended(&self) {
        self.ivars().moving.borrow_mut().take();
        self.ivars().acted.set(self.ivars().acted.get() + 1);
        self.fail(None);
        self.read();
    }
}
