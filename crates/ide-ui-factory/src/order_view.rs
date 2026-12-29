//! The body of an order's tab: what waits for the user as cards, how far its merge request got (E177), goal and
//! criteria with the reviewer's judgement, the timeline, the test report in two levels with the deviations first (R70,
//! E225), and the sections of the diff with a checkbox each for acceptance (G2, C55). Logs and the diff's places stay left to right
//! (E3).

use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::scale;
use ide_ui_common::style::space;
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation, NSStackView, NSTextField,
};
use splat_i18n::t;

use crate::model::detail::{Detail, Mark, Passage};
use crate::order::{OrderTab, timeline_texts};
use crate::ui;

/// How wide text wraps until the tab wraps it at its own width.
const WIDTH: f64 = 640.0;

impl OrderTab {
    /// Fills `body` with what `detail` shows. Gives the timeline's labels, in the order of [`timeline_texts`].
    pub(crate) fn fill_body(&self, body: &NSStackView, detail: &Detail) -> Vec<Retained<NSTextField>> {
        let mtm = self.mtm();
        self.fill_plan(body, detail);
        if let Some(objection) = detail.objection() {
            let reasons = if objection.is_empty() {
                t("Der Builder hat keinen Grund genannt.")
            } else {
                objection
            };
            let explained = ui::note(
                mtm,
                t(
                    "„Kriterien ändern …“ passt die Kriterien an, „Weiter“ lässt sie gelten, wie sie sind, und „Auftrag abbrechen …“ beendet den Auftrag.",
                ),
                WIDTH,
            );
            ui::card(
                mtm,
                body,
                t("Einwand des Builders"),
                &[&ui::text(mtm, reasons, WIDTH), &explained],
            );
        }
        if let Some(change) = detail.issue_change() {
            issue_change(self, body, detail, change);
        }
        if !detail.publication().is_empty() {
            section(mtm, body, t("Merge Request"));
            lines(
                mtm,
                body,
                detail.publication(),
                Shown {
                    code: false,
                    none: true,
                },
            );
            divide(mtm, body);
        }
        now(mtm, body, detail);
        section(mtm, body, t("Ziel"));
        body.addArrangedSubview(&ui::text(mtm, detail.goal(), WIDTH));
        if let Some(released) = detail.released() {
            body.addArrangedSubview(&ui::note(mtm, released, WIDTH));
        }
        if !detail.criteria().is_empty() {
            criteria(mtm, body, detail);
        }
        divide(mtm, body);
        let ages = timeline(mtm, body, detail);
        divide(mtm, body);
        if let Some(services) = detail.services() {
            let title = if services.elsewhere.is_some() {
                t("Herkunft")
            } else {
                t("Aus verbundenen Diensten gelesen")
            };
            section(mtm, body, title);
            for line in services.lines() {
                body.addArrangedSubview(&ui::text(mtm, &line, WIDTH));
            }
            divide(mtm, body);
        }
        report(self, body, detail);
        if let Some(why) = detail.unread_diff() {
            divide(mtm, body);
            section(mtm, body, t("Abschnitte des Diffs"));
            let note = ui::note(mtm, why, WIDTH);
            note.setTextColor(Some(&paint::red()));
            body.addArrangedSubview(&note);
        } else if !detail.sections().is_empty() {
            divide(mtm, body);
            sections(self, body, detail);
        }
        ages
    }
}

/// The stations as a strip, each with the symbol of where it stands and its time as a tooltip, then the current
/// station's line; gives the label of that line.
fn timeline(mtm: MainThreadMarker, body: &NSStackView, detail: &Detail) -> Vec<Retained<NSTextField>> {
    section(mtm, body, t("Stationen"));
    let strip = ui::row(mtm, space::M);
    // A stack view hugs only at the low priority the column pulls it wide with, so a station came out spread across the
    // tab now and then.
    strip.setHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    strip.setAccessibilityLabel(Some(&ns(t("Stationen"))));
    for stage in detail.timeline() {
        let passage = passage_words(stage.passage());
        let tint = match stage.passage() {
            Passage::Current => paint::accent(),
            Passage::Passed => paint::text_muted(),
            Passage::Skipped | Passage::Ahead => paint::text_faint(),
        };
        let name = ui::label(mtm, crate::model::words::station(stage.station()));
        if stage.passage() != Passage::Current {
            name.setTextColor(Some(&paint::text_muted()));
        }
        let item = marked(mtm, stage.symbol(), passage, &tint, &name);
        item.setHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
        item.setToolTip(Some(&ns(&stage.words())));
        strip.addArrangedSubview(&item);
    }
    body.addArrangedSubview(&strip);
    timeline_texts(detail)
        .into_iter()
        .map(|text| {
            let label = ui::note(mtm, &text, WIDTH);
            body.addArrangedSubview(&label);
            label
        })
        .collect()
}

/// What the running session did last, a short line each; nothing while no session works.
fn now(mtm: MainThreadMarker, body: &NSStackView, detail: &Detail) {
    if detail.now().is_empty() {
        return;
    }
    section(mtm, body, t("Jetzt"));
    for step in detail.now() {
        body.addArrangedSubview(&ui::note(mtm, &step.words(), WIDTH));
    }
    divide(mtm, body);
}

/// A row of the symbol `name`, named `meaning` for VoiceOver and tinted `tint`, before `words`.
fn marked(
    mtm: MainThreadMarker,
    name: &str,
    meaning: &str,
    tint: &NSColor,
    words: &NSTextField,
) -> Retained<NSStackView> {
    let row = ui::row(mtm, space::S);
    row.setAlignment(NSLayoutAttribute::Top);
    let image = NSImageView::new(mtm);
    ide_ui_common::ui_size::follow_symbol_image(&image, name, meaning);
    image.setContentTintColor(Some(tint));
    image.setAccessibilityLabel(Some(&ns(meaning)));
    image.setContentHuggingPriority_forOrientation(751.0, NSLayoutConstraintOrientation::Horizontal);
    row.addArrangedSubview(&image);
    row.addArrangedSubview(words);
    row
}

/// A line across `body` between two sections.
fn divide(mtm: MainThreadMarker, body: &NSStackView) {
    if let Some(last) = body.arrangedSubviews().lastObject() {
        scale::set_room_after(body, space::SECTION, &last);
    }
    let line = build::line(mtm);
    build::add_full_width(body, &line);
    scale::set_room_after(body, space::SECTION, &line);
}

/// The issue's change since the order came in, with "Änderung übernehmen".
fn issue_change(tab: &OrderTab, body: &NSStackView, detail: &Detail, change: &[String]) {
    let mtm = tab.mtm();
    let explained = ui::note(
        mtm,
        t(
            "Das Issue liest sich anders als beim Eingang des Auftrags. Erst „Änderung übernehmen“ ändert Ziel und Kriterien; ein gültiger Prüfbericht wird dabei ungültig.",
        ),
        WIDTH,
    );
    let take = ui::button(mtm, t("Änderung übernehmen"), tab.me(), sel!(ideFactoryTakeIssue:), 0);
    take.setEnabled(detail.take_issue_change().is_some());
    ui::card(
        mtm,
        body,
        t("Issue geändert"),
        &[&explained, &ui::code(mtm, &change.join("\n"), WIDTH), &take],
    );
}

fn passage_words(passage: Passage) -> &'static str {
    match passage {
        Passage::Passed => t("durchlaufen"),
        Passage::Current => t("aktuell"),
        Passage::Skipped => t("übersprungen"),
        Passage::Ahead => t("noch nicht erreicht"),
    }
}

fn section(mtm: MainThreadMarker, body: &NSStackView, words: &str) {
    let heading = ui::heading(mtm, words);
    body.addArrangedSubview(&heading);
    scale::set_room_after(body, space::XS, &heading);
}

/// How [`lines`] shows its items.
#[derive(Debug, Clone, Copy)]
struct Shown {
    /// Monospaced and left to right.
    code: bool,
    /// "keine" when there are none.
    none: bool,
}

/// Each of `items` on a line of its own, as `shown` says.
fn lines(mtm: MainThreadMarker, body: &NSStackView, items: &[String], shown: Shown) {
    if items.is_empty() && shown.none {
        body.addArrangedSubview(&ui::note(mtm, t("keine"), WIDTH));
    }
    for item in items {
        let field = if shown.code {
            ui::code(mtm, item, WIDTH)
        } else {
            ui::text(mtm, item, WIDTH)
        };
        body.addArrangedSubview(&field);
    }
}

/// Each criterion with the shape of the reviewer's last judgement and its reason below; the words alone where no
/// reviewer judges them.
fn criteria(mtm: MainThreadMarker, body: &NSStackView, detail: &Detail) {
    section(mtm, body, t("Kriterien"));
    if !detail.is_reviewed() {
        for criterion in detail.report().criteria() {
            body.addArrangedSubview(&ui::text(mtm, criterion.text(), WIDTH));
        }
        return;
    }
    for criterion in detail.report().criteria() {
        let tint = match criterion.mark() {
            Mark::Met => paint::green(),
            Mark::NotMet => paint::red(),
            Mark::Unclear => paint::orange(),
            Mark::Open => paint::text_faint(),
        };
        let label = ui::text(mtm, criterion.text(), WIDTH);
        body.addArrangedSubview(&marked(
            mtm,
            criterion.mark().symbol(),
            criterion.mark().words(),
            &tint,
            &label,
        ));
        if let Some(reason) = criterion.reason() {
            body.addArrangedSubview(&ui::note(mtm, reason, WIDTH));
        }
    }
}

/// The test report: validity, checks and costs on top, then what deviates, then the folded details.
fn report(tab: &OrderTab, body: &NSStackView, detail: &Detail) {
    let mtm = tab.mtm();
    let report = detail.report();
    section(mtm, body, t("Prüfbericht"));
    match report.validity() {
        Some(validity) => body.addArrangedSubview(&ui::text(mtm, validity, WIDTH)),
        None => body.addArrangedSubview(&ui::note(
            mtm,
            t("Noch kein Prüfbericht: Er entsteht, wenn alle Prüfschritte bestanden haben."),
            WIDTH,
        )),
    }
    if let Some(checks) = report.checks() {
        body.addArrangedSubview(&ui::text(mtm, &checks, WIDTH));
    }
    lines(
        mtm,
        body,
        report.costs(),
        Shown {
            code: false,
            none: false,
        },
    );
    if !report.deviations().is_empty() {
        body.addArrangedSubview(&ui::subheading(mtm, t("Abweichungen")));
        let warning = paint::orange();
        for deviation in report.deviations() {
            let row = marked(
                mtm,
                "exclamationmark.triangle.fill",
                t("Abweichung"),
                &warning,
                &ui::text(mtm, deviation, WIDTH),
            );
            body.addArrangedSubview(&row);
        }
    }
    for note in report.notes() {
        body.addArrangedSubview(&ui::note(mtm, note, WIDTH));
    }
    let open = tab.details_open();
    let toggle = ui::disclosure(mtm, t("Details"), open, tab.me(), sel!(ideFactoryDetails:));
    body.addArrangedSubview(&toggle);
    if !open {
        return;
    }
    lines(
        mtm,
        body,
        report.details(),
        Shown {
            code: true,
            none: false,
        },
    );
    for (title, items, code) in [
        (t("Prüfschritte"), report.gates(), true),
        (t("Prüfrunden"), report.rounds(), false),
        (t("Herkunft"), report.provenance(), true),
    ] {
        if items.is_empty() {
            continue;
        }
        body.addArrangedSubview(&ui::subheading(mtm, title));
        lines(mtm, body, items, Shown { code, none: false });
    }
}

fn sections(tab: &OrderTab, body: &NSStackView, detail: &Detail) {
    let mtm = tab.mtm();
    section(mtm, body, t("Abschnitte des Diffs"));
    let explained = if detail.is_reviewed() {
        t(
            "Ein abgewählter Abschnitt wird bei der Abnahme verworfen; aus dem Rest entsteht ein neuer Stand, den Prüfschritte und Prüfer erneut prüfen.",
        )
    } else {
        t(
            "Ein abgewählter Abschnitt wird bei der Abnahme verworfen; aus dem Rest entsteht ein neuer Stand, den die Prüfschritte erneut prüfen.",
        )
    };
    body.addArrangedSubview(&ui::note(mtm, explained, WIDTH));
    let review = tab.review();
    body.addArrangedSubview(review);
    ide_ui_common::util::activate([review.widthAnchor().constraintEqualToAnchor(&body.widthAnchor())]);
    tab.show_review(detail);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voiceover_tells_every_passage_of_a_station_apart() {
        let words = [Passage::Passed, Passage::Current, Passage::Skipped, Passage::Ahead].map(passage_words);
        for (i, a) in words.iter().enumerate() {
            assert!(!a.is_empty());
            assert!(words[i + 1..].iter().all(|b| a != b), "{a}");
        }
    }
}
