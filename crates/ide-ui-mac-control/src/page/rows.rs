//! The page's sections, from what it knows.

use ide_mac_control::settings::MacControl;
use ide_mac_control::wire::Rights;
use ide_ui_common::build;
use ide_ui_common::util::set_label;
use ide_ui_settings::form::{self, Mood, Row};
use ide_ui_settings::{Setup, day_and_time};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, sel};
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::{ControlPage, Shown};
use crate::words::{RIGHTS, has, latest, name, purpose, what};

impl ControlPage {
    pub(super) fn views(&self, mtm: MainThreadMarker) -> Vec<Retained<NSView>> {
        let shown = self.ivars().shown.borrow();
        let mut views = Vec::new();
        if let Some(why) = &shown.problem {
            views.push(form::problem_saying(mtm, why));
        }
        views.push(form::grid(mtm, &self.use_rows(mtm, &shown)));
        let Some(control) = shown.control.as_ref().filter(|_| shown.is_on()) else {
            return views;
        };
        if let Some(state) = control.rights {
            views.extend(self.rights(mtm, state));
        }
        views.extend(self.allowed(mtm, control));
        if !control.steps.is_empty() {
            views.extend(steps(mtm, control));
        }
        views
    }

    fn use_rows(&self, mtm: MainThreadMarker, shown: &Shown) -> Vec<Row> {
        let waits = shown.setup == Some(Setup::NeedsApproval);
        let switch = form::switch(mtm, self, sel!(ideControlUse:), shown.is_on() || waits);
        switch.setEnabled(!matches!(shown.setup, None | Some(Setup::Missing)));
        let words = if shown.setup == Some(Setup::Missing) {
            tf(
                "Das Hilfsprogramm „{}“ fehlt in diesem Programmpaket.",
                &[ide_product::CONTROL_NAME],
            )
        } else {
            t(
                "Threads auf diesem Mac können dann Fenster anderer Apps ansehen und bedienen. Du erlaubst jede App einzeln und stimmst jeder Änderung zu. Was ein Agent sieht, geht an den Anbieter seines KI-Modells.",
            )
            .to_owned()
        };
        let mut rows = vec![Row::new(mtm, t("Agenten dürfen Apps bedienen"), &switch).detail(mtm, &words)];
        if waits {
            let title = tf(
                "macOS lässt „{}“ nicht im Hintergrund laufen.",
                &[ide_product::CONTROL_NAME],
            );
            let open = build::button(mtm, t("Systemeinstellungen öffnen"), self, sel!(ideControlBackground:));
            let sign = form::sign(mtm, "exclamationmark.triangle.fill", Mood::Warning);
            rows.push(Row::new(mtm, &title, &open).before(&sign));
        }
        rows
    }

    fn rights(&self, mtm: MainThreadMarker, state: Rights) -> Vec<Retained<NSView>> {
        let mut views = form::section(
            mtm,
            t("Erlaubnisse von macOS"),
            &tf(
                "Schalte dafür in den Systemeinstellungen „{}“ ein. Die Erlaubnis bekommt nur dieses Hilfsprogramm.",
                &[ide_product::CONTROL_NAME],
            ),
        );
        let rows = RIGHTS.iter().enumerate().map(|(place, right)| {
            let is_given = has(state, *right);
            let control: Retained<NSView> = if is_given {
                form::value(mtm, t("Erlaubt")).into_super().into_super()
            } else {
                let words = t("Systemeinstellungen öffnen");
                let button = build::button(mtm, words, self, sel!(ideControlRight:));
                button.setTag(place.cast_signed());
                set_label(&button, Some(&format!("{}: {words}", name(*right))));
                button.into_super().into_super()
            };
            let sign = if is_given {
                form::sign(mtm, "checkmark.circle.fill", Mood::Good)
            } else {
                form::sign(mtm, "exclamationmark.triangle.fill", Mood::Warning)
            };
            Row::new(mtm, name(*right), &control)
                .detail(mtm, purpose(*right))
                .before(&sign)
        });
        let rows: Vec<Row> = rows.collect();
        views.push(form::grid(mtm, &rows));
        views
    }

    fn allowed(&self, mtm: MainThreadMarker, control: &MacControl) -> Vec<Retained<NSView>> {
        let mut views = form::section(
            mtm,
            t("Dauerhaft zum Ansehen erlaubt"),
            t(
                "Agenten sehen sich diese Apps im jeweiligen Projekt ohne Rückfrage an. Klicken und Tippen fragt weiterhin nach.",
            ),
        );
        if control.allowed.is_empty() {
            views.push(form::note(mtm, t("Noch keine App dauerhaft erlaubt.")));
            return views;
        }
        let rows = control.allowed.iter().enumerate().rev().map(|(place, allowed)| {
            let remove = build::button(mtm, t("Entfernen"), self, sel!(ideControlForget:));
            remove.setTag(place.cast_signed());
            set_label(&remove, Some(&format!("{}: {}", allowed.name, t("Entfernen"))));
            let project = allowed.project.file_name().unwrap_or(allowed.project.as_os_str());
            Row::new(mtm, &allowed.name, &remove).detail(mtm, &project.to_string_lossy())
        });
        let rows: Vec<Row> = rows.collect();
        views.push(form::grid(mtm, &rows));
        views
    }
}

fn steps(mtm: MainThreadMarker, control: &MacControl) -> Vec<Retained<NSView>> {
    let mut views = form::section(
        mtm,
        t("Letzte Schritte"),
        t("Was Agenten zuletzt getan haben, ohne die gelesenen oder geschriebenen Inhalte."),
    );
    let rows = latest(&control.steps).into_iter().map(|(step, count)| {
        let when = form::value(mtm, &day_and_time(u64::try_from(step.at).unwrap_or_default()));
        let did = match count {
            1 => what(step.what).to_owned(),
            count => format!("{} · {count} ×", what(step.what)),
        };
        Row::new(mtm, &step.app, &when).detail(mtm, &format!("{} · {did}", step.agent))
    });
    let rows: Vec<Row> = rows.collect();
    views.push(form::grid(mtm, &rows));
    views
}
