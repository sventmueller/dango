//! The page's sections, from what it knows.

use ide_mac_sources::settings::MacSources;
use ide_mac_sources::wire::{Refused, Source, SourceState, Standing, State};
use ide_mac_sources::words::{app_name, name};
use ide_ui_common::style::symbol;
use ide_ui_common::util::{hide_from_voiceover, ns, set_label, symbol_at};
use ide_ui_common::{build, paint};
use ide_ui_settings::form::{self, Row};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSImageView, NSView};
use splat_i18n::{t, tf};

use super::{Shown, SourcesPage};
use crate::host::Setup;
use crate::words::{Mood, Status, Step, beginning, released, status};

/// The sources that macOS asks the user about by itself.
const ASKED: [Source; 3] = [Source::Calendar, Source::Reminders, Source::Contacts];
const CHATS: [Source; 2] = [Source::IMessage, Source::WhatsApp];

impl SourcesPage {
    pub(super) fn views(&self, mtm: MainThreadMarker) -> Vec<Retained<NSView>> {
        let shown = self.ivars().shown.borrow();
        let mut views = Vec::new();
        if let Some(why) = &shown.problem {
            views.push(problem(mtm, why));
        }
        views.push(form::grid(mtm, &self.use_rows(mtm, &shown)));
        if shown.setup != Some(Setup::On) {
            return views;
        }
        let Some(sources) = &shown.sources else {
            if shown.problem.is_none() {
                views.push(form::note(mtm, t("Die Einstellungen werden gelesen …")));
            }
            return views;
        };
        if let Some(state) = &sources.state {
            views.extend(self.dates(mtm, state));
            views.extend(self.chats(mtm, state));
        }
        views.extend(self.automations(mtm, sources));
        if !sources.drafts.is_empty() {
            views.extend(self.drafts(mtm, sources));
        }
        views
    }

    fn use_rows(&self, mtm: MainThreadMarker, shown: &Shown) -> Vec<Row> {
        let on = matches!(shown.setup, Some(Setup::On | Setup::NeedsApproval));
        let switch = form::switch(mtm, self, sel!(ideSourcesUse:), on);
        switch.setEnabled(!matches!(shown.setup, None | Some(Setup::Missing)));
        let mut words = tf(
            "Die Zentrale liest dann Termine, Erinnerungen und die Chats, die du freigibst. Das übernimmt das Hilfsprogramm „{}“; gewöhnliche Threads, andere Automationen und andere Server kommen nicht heran.",
            &[ide_product::SOURCES_NAME],
        );
        if shown.setup == Some(Setup::Missing) {
            words = tf(
                "Das Hilfsprogramm „{}“ fehlt in diesem Programmpaket.",
                &[ide_product::SOURCES_NAME],
            );
        }
        let mut rows = vec![Row::new(mtm, t("Mac-Quellen verwenden"), &switch).detail(mtm, &words)];
        if shown.setup == Some(Setup::NeedsApproval) {
            let status = Status {
                symbol: "exclamationmark.triangle.fill",
                mood: Mood::Warning,
                text: tf(
                    "macOS lässt „{}“ nicht im Hintergrund laufen.",
                    &[ide_product::SOURCES_NAME],
                ),
                step: None,
            };
            let open = self.settings_button(mtm, sel!(ideSourcesBackground:));
            rows.push(Row::new(mtm, &status.text, &open).before(&sign(mtm, &status)));
        }
        rows
    }

    fn dates(&self, mtm: MainThreadMarker, state: &State) -> Vec<Retained<NSView>> {
        let rows: Vec<Row> = known(state, &ASKED).map(|state| self.source(mtm, state)).collect();
        let mut views = form::section(
            mtm,
            t("Kalender und Kontakte"),
            t(
                "Termine und Erinnerungen legt die Zentrale erst an oder ändert sie, wenn du zustimmst; löschen kann sie nichts. Kontakte dienen nur dazu, Nummern Namen zuzuordnen.",
            ),
        );
        views.push(form::grid(mtm, &rows));
        views
    }

    /// The row of a source with how it stands and what the user can do about it.
    fn source(&self, mtm: MainThreadMarker, state: &SourceState) -> Row {
        let status = status(state.source, state.standing);
        let control = match status.step {
            Some(step) => {
                let words = match step {
                    Step::Ask => t("Erlauben …"),
                    Step::Open(_) => t("Systemeinstellungen öffnen"),
                };
                let button = build::button(mtm, words, self, sel!(ideSourcesStep:));
                let place = Source::ALL.iter().position(|source| *source == state.source);
                button.setTag(place.unwrap_or_default().cast_signed());
                set_label(&button, Some(&format!("{}: {words}", name(state.source))));
                button.into_super().into_super()
            }
            None => nothing(mtm),
        };
        let detail = match state.released.filter(|_| state.standing == Standing::Open) {
            Some(chats) => released(chats),
            None => status.text.clone(),
        };
        Row::new(mtm, name(state.source), &control)
            .detail(mtm, &detail)
            .before(&sign(mtm, &status))
    }

    fn chats(&self, mtm: MainThreadMarker, state: &State) -> Vec<Retained<NSView>> {
        use ide_core::explain::Explain;
        let mut views = form::section(
            mtm,
            t("Nachrichten"),
            t(
                "Was die Zentrale in den freigegebenen Chats liest, geht an den Anbieter ihres KI-Modells, auch die Nachrichten der anderen, die nicht zugestimmt haben. Mit einem lokalen Modell bleibt alles auf diesem Mac.",
            ),
        );
        if !state.keeps {
            views.push(problem(mtm, &Refused::NotKept.explain()));
        }
        let mut rows = Vec::new();
        let lacks = |state: &SourceState| matches!(state.standing, Standing::Denied | Standing::Unasked);
        if known(state, &CHATS).any(lacks) {
            let open = self.settings_button(mtm, sel!(ideSourcesDisk:));
            let words = tf(
                "Damit „{}“ die Chats öffnen kann, schalte es in den Systemeinstellungen ein. Den Zugriff bekommt nur dieses Hilfsprogramm.",
                &[ide_product::SOURCES_NAME],
            );
            rows.push(Row::new(mtm, t("Festplattenvollzugriff"), &open).detail(mtm, &words));
        }
        rows.extend(known(state, &CHATS).map(|state| self.source(mtm, state)));
        let choose = build::button(mtm, t("Chats auswählen …"), self, sel!(ideSourcesChoose:));
        choose.setEnabled(state.keeps);
        rows.push(Row::new(mtm, t("Freigegebene Chats"), &choose));
        views.push(form::grid(mtm, &rows));
        views
    }

    fn automations(&self, mtm: MainThreadMarker, sources: &MacSources) -> Vec<Retained<NSView>> {
        let mut views = form::section(
            mtm,
            t("Automationen der Zentrale"),
            t(
                "Was sie ohne dein Zutun lesen dürfen, zum Beispiel für den Morgenüberblick. Das Ergebnis geht nur an dich.",
            ),
        );
        let reach = sources.automations;
        let dates = form::switch(mtm, self, sel!(ideSourcesDates:), reach.calendar);
        let messages = form::switch(mtm, self, sel!(ideSourcesMessages:), reach.messages);
        let rows = [
            Row::new(mtm, t("Termine und Erinnerungen"), &dates),
            Row::new(mtm, t("Freigegebene Chats"), &messages),
        ];
        views.push(form::grid(mtm, &rows));
        views
    }

    fn drafts(&self, mtm: MainThreadMarker, sources: &MacSources) -> Vec<Retained<NSView>> {
        let mut views = form::section(
            mtm,
            t("Entwürfe"),
            t("Antworten, die die Zentrale geschrieben hat. Senden kannst nur du."),
        );
        let rows = sources.drafts.iter().enumerate().rev().map(|(place, draft)| {
            let look = build::button(mtm, t("Ansehen …"), self, sel!(ideSourcesDraft:));
            look.setTag(place.cast_signed());
            let title = format!("{} · {}", draft.to, app_name(draft.app));
            set_label(&look, Some(&format!("{title}: {}", t("Ansehen …"))));
            Row::new(mtm, &title, &look).detail(mtm, &beginning(&draft.text))
        });
        let rows: Vec<Row> = rows.collect();
        views.push(form::grid(mtm, &rows));
        views
    }

    fn settings_button(&self, mtm: MainThreadMarker, action: Sel) -> Retained<NSButton> {
        build::button(mtm, t("Systemeinstellungen öffnen"), self, action)
    }
}

/// Those of `which` that `state` tells of, in that order.
fn known<'a>(state: &'a State, which: &'a [Source]) -> impl Iterator<Item = &'a SourceState> {
    which.iter().filter_map(|source| state.of(*source))
}

fn sign(mtm: MainThreadMarker, status: &Status) -> Retained<NSImageView> {
    let image = NSImageView::new(mtm);
    image.setImage(symbol_at(status.symbol, &status.text, symbol::LARGE).as_deref());
    let colour = match status.mood {
        Mood::Good => paint::green(),
        Mood::Warning => paint::orange(),
        Mood::Quiet => paint::icon_muted(),
    };
    image.setContentTintColor(Some(&colour));
    hide_from_voiceover(&image);
    image
}

fn nothing(mtm: MainThreadMarker) -> Retained<NSView> {
    let nothing = NSView::new(mtm);
    build::fixed_width(&nothing, 0.0);
    nothing
}

fn problem(mtm: MainThreadMarker, why: &str) -> Retained<NSView> {
    let problem = form::problem(mtm);
    problem.setStringValue(&ns(why));
    problem.setHidden(false);
    problem.into_super().into_super()
}
