//! A split order in its tab (E221, E222): the planner's questions with a field per answer, the proposed sub-orders for
//! approval (G1) with a title, a merge, a strike and a comment each, and a parent's sub-orders with their condition, what they
//! build on, the family's spending and the next one to accept, as each sub-order is accepted on its own, one after another (O9).

use ide_ui_common::style::space;
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSControlStateValueOn, NSGridCellPlacement, NSPopUpButton, NSStackView, NSTextField};
use splat_i18n::{t, tf};

use super::OrderTab;
use crate::model::detail::{Detail, PartChoice, PartView};
use crate::project::form::{CONTENT, Form};
use crate::ui;

/// How wide the cards' text wraps.
const WIDTH: f64 = 600.0;

/// How wide a part's fields are, in the control column of its form.
const FIELD: f64 = 360.0;

/// The fields of the cards, which the buttons read.
#[derive(Default)]
pub(crate) struct PlanFields {
    answers: Vec<Retained<NSTextField>>,
    parts: Vec<PartFields>,
}

struct PartFields {
    title: Retained<NSTextField>,
    merge: Retained<NSPopUpButton>,
    strike: Retained<NSButton>,
    comment: Retained<NSTextField>,
}

impl OrderTab {
    /// Adds what the split of `detail` asks of the user and shows to `body`; typed answers and choices stay while the
    /// questions or parts are the same.
    pub(crate) fn fill_plan(&self, body: &NSStackView, detail: &Detail) {
        let mtm = self.mtm();
        if let Some(part_of) = detail.part_of() {
            body.addArrangedSubview(&ui::note(mtm, part_of, WIDTH));
        }
        let before = self.ivars().plan.take();
        let mut fields = PlanFields::default();
        if !detail.questions().is_empty() {
            let typed: Vec<String> = before.answers.iter().map(|f| f.stringValue().to_string()).collect();
            fields.answers = self.questions(body, detail.questions(), &typed);
        }
        if !detail.proposal().is_empty() {
            let kept = (before.parts.len() == detail.proposal().len()).then(|| choices(&before.parts));
            fields.parts = self.proposal(body, detail.proposal(), kept.as_deref());
        }
        if !detail.children().is_empty() {
            self.children(body, detail);
        }
        *self.ivars().plan.borrow_mut() = fields;
    }

    fn questions(&self, body: &NSStackView, questions: &[String], typed: &[String]) -> Vec<Retained<NSTextField>> {
        let mtm = self.mtm();
        let form = Form::new(mtm);
        form.note(t(
            "Beantworte, was du weißt; eine leere Antwort bleibt offen. „Weiter“ lässt die Runde ohne Antworten passieren.",
        ));
        let mut answers = Vec::new();
        for (index, question) in questions.iter().enumerate() {
            let asked = ui::text(mtm, question, CONTENT);
            let start = if typed.len() == questions.len() {
                typed[index].as_str()
            } else {
                ""
            };
            let answer = crate::actions::line_field(mtm, start, t("Antwort"));
            ide_ui_common::util::set_title_element(&answer, &asked);
            ide_ui_common::util::activate([ui::sized(answer.widthAnchor().constraintEqualToConstant(CONTENT))]);
            form.wide(&asked);
            form.group();
            form.wide(&answer);
            answers.push(answer);
        }
        let send = ui::button(
            mtm,
            t("Antworten senden"),
            self.me(),
            sel!(ideFactoryAnswerQuestions:),
            0,
        );
        ui::prominent(&send, true);
        trailing(&form, &send);
        ide_ui_common::util::activate([ui::sized(form.grid.widthAnchor().constraintEqualToConstant(CONTENT))]);
        ui::card(mtm, body, t("Fragen des Planers"), &[&form.grid]);
        answers
    }

    fn proposal(&self, body: &NSStackView, parts: &[PartView], kept: Option<&[PartChoice]>) -> Vec<PartFields> {
        let mtm = self.mtm();
        let form = Form::new(mtm);
        form.note(t(
            "„Teilaufträge anlegen“ gibt die Aufteilung frei. Umbenennen, zusammenlegen und streichen geht hier; ein Kommentar geht an den Builder des Teilauftrags.",
        ));
        let fields = parts
            .iter()
            .enumerate()
            .map(|(index, part)| self.part(&form, index, parts.len(), part, kept.and_then(|k| k.get(index))))
            .collect();
        let approve = ui::button(
            mtm,
            t("Teilaufträge anlegen"),
            self.me(),
            sel!(ideFactoryApproveSplit:),
            0,
        );
        ui::prominent(&approve, true);
        trailing(&form, &approve);
        ide_ui_common::util::activate([ui::sized(form.grid.widthAnchor().constraintEqualToConstant(CONTENT))]);
        ui::card(mtm, body, t("Vorgeschlagene Aufteilung"), &[&form.grid]);
        fields
    }

    /// The rows of part `index` of `count` in `form`, with `choice` where the user chose before.
    fn part(
        &self,
        form: &Form,
        index: usize,
        count: usize,
        part: &PartView,
        choice: Option<&PartChoice>,
    ) -> PartFields {
        let mtm = self.mtm();
        if index > 0 {
            let line = ui::rule(mtm);
            ide_ui_common::util::activate([ui::sized(line.widthAnchor().constraintEqualToConstant(CONTENT))]);
            form.wide(&line);
            form.group();
        }
        let number = index.saturating_add(1).to_string();
        let caption = ui::subheading(mtm, &tf("Teilauftrag {}", &[&number]));
        form.wide(&caption);
        if index == 0 {
            form.group();
        }
        if !part.goal().is_empty() {
            form.wide(&ui::text(mtm, part.goal(), CONTENT));
        }
        for criterion in part.criteria() {
            form.wide(&ui::text(mtm, &format!("– {criterion}"), CONTENT));
        }
        let facts = part.facts();
        if !facts.is_empty() {
            form.wide(&ui::note(mtm, &facts, CONTENT));
        }
        let title = crate::actions::line_field(mtm, choice.map_or(part.title(), PartChoice::title), t("Titel"));
        ide_ui_common::util::activate([ui::sized(title.widthAnchor().constraintEqualToConstant(FIELD))]);
        form.row(t("Titel:"), &title);
        let merge = ui::following(NSPopUpButton::new(mtm));
        merge.addItemWithTitle(&ns(t("Nicht zusammenlegen")));
        for other in merge_targets(index, count) {
            merge.addItemWithTitle(&ns(&tf(
                "In Teilauftrag {} aufgehen",
                &[&other.saturating_add(1).to_string()],
            )));
            if let Some(item) = merge.lastItem() {
                item.setTag(merge_tag(other));
            }
        }
        if let Some(into) = choice.and_then(PartChoice::merge_into) {
            merge.selectItemWithTag(merge_tag(into));
        }
        let merge_title = form.row(t("Zusammenlegen:"), &merge);
        ide_ui_common::util::set_title_element(&merge, &merge_title);
        // SAFETY: A checkbox without target or action, which the approval reads.
        let strike = unsafe { NSButton::checkboxWithTitle_target_action(&ns(t("Streichen")), None, None, mtm) };
        let strike = ui::following(strike);
        strike.setState(ui::state(choice.is_some_and(PartChoice::struck)));
        form.row("", &strike);
        let comment = crate::actions::line_field(
            mtm,
            choice.map_or("", PartChoice::comment),
            t("Kommentar für den Builder"),
        );
        ide_ui_common::util::activate([ui::sized(comment.widthAnchor().constraintEqualToConstant(FIELD))]);
        form.row(t("Kommentar:"), &comment);
        PartFields {
            title,
            merge,
            strike,
            comment,
        }
    }

    /// A parent's sub-orders, each opening its tab, with the family's spending and the next one to accept.
    fn children(&self, body: &NSStackView, detail: &Detail) {
        let mtm = self.mtm();
        body.addArrangedSubview(&ui::heading(mtm, t("Teilaufträge")));
        for (index, child) in detail.children().iter().enumerate() {
            let row = ui::row(mtm, space::S);
            row.addArrangedSubview(&ui::tone_image(mtm, child.tone()));
            let open = ui::button(
                mtm,
                &child.line(),
                self.me(),
                sel!(ideFactoryOpenPart:),
                isize::try_from(index).unwrap_or(isize::MAX),
            );
            open.setBordered(false);
            row.addArrangedSubview(&open);
            if let Some(after) = child.after() {
                row.addArrangedSubview(&ui::note(mtm, &after, WIDTH));
            }
            body.addArrangedSubview(&row);
        }
        if !detail.family_spend().is_empty() {
            body.addArrangedSubview(&ui::note(
                mtm,
                &tf("Zusammen verbraucht: {}", &[detail.family_spend()]),
                WIDTH,
            ));
        }
        if detail.next_acceptance().is_some() {
            let next = ui::button(
                mtm,
                t("Nächste Abnahme öffnen"),
                self.me(),
                sel!(ideFactoryNextAcceptance:),
                0,
            );
            ui::prominent(&next, true);
            body.addArrangedSubview(&next);
        }
    }

    /// Sends the typed answers to the planner.
    pub(crate) fn answer_questions(&self) {
        let answers: Vec<String> = self
            .ivars()
            .plan
            .borrow()
            .answers
            .iter()
            .map(|f| f.stringValue().to_string().trim().to_string())
            .collect();
        if let Some(input) = self.detail().and_then(|d| d.answer_questions(answers)) {
            crate::actions::send(&self.ivars().target, input);
        }
    }

    /// Approves the proposed split with the user's choices; whether one waits for approval (G1).
    pub(crate) fn approve_split(&self) -> bool {
        let choices = choices(&self.ivars().plan.borrow().parts);
        let Some(input) = self.detail().and_then(|d| d.approve_split(&choices)) else {
            return false;
        };
        crate::actions::send(&self.ivars().target, input);
        true
    }

    /// Opens the tab of the sub-order at `index`, or of the next one to accept.
    pub(crate) fn open_part(&self, index: Option<isize>) {
        let Some(detail) = self.detail() else { return };
        let id = match index {
            Some(index) => usize::try_from(index)
                .ok()
                .and_then(|i| detail.children().get(i))
                .map(|c| c.id().clone()),
            None => detail.next_acceptance().cloned(),
        };
        if let Some(id) = id {
            self.ivars().target.open_order(&id);
        }
    }
}

/// Puts `button`, the card's main action, at the trailing edge below the rows of `form`.
fn trailing(form: &Form, button: &NSButton) {
    let row = form.wide(button);
    form.grid
        .cellAtColumnIndex_rowIndex(0, row)
        .setXPlacement(NSGridCellPlacement::Trailing);
    form.group();
}

fn choices(parts: &[PartFields]) -> Vec<PartChoice> {
    parts
        .iter()
        .map(|part| {
            PartChoice::new(
                &part.title.stringValue().to_string(),
                part.merge.selectedItem().and_then(|item| merge_of_tag(item.tag())),
                part.strike.state() == NSControlStateValueOn,
                &part.comment.stringValue().to_string(),
            )
        })
        .collect()
}

/// The parts, counted from zero, that part `index` of `count` can merge into: every other one.
fn merge_targets(index: usize, count: usize) -> impl Iterator<Item = usize> {
    (0..count).filter(move |other| *other != index)
}

/// The tag of the merge menu's item for part `into`; tag 0 is "Nicht zusammenlegen".
fn merge_tag(into: usize) -> isize {
    isize::try_from(into.saturating_add(1)).unwrap_or(0)
}

/// The part the merge menu's item tagged `tag` merges into.
fn merge_of_tag(tag: isize) -> Option<usize> {
    usize::try_from(tag).ok().and_then(|tag| tag.checked_sub(1))
}

#[cfg(feature = "selftest")]
mod selftest_probe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_merges_into_every_other_part_but_itself() {
        assert_eq!(merge_targets(1, 4).collect::<Vec<_>>(), [0, 2, 3]);
        assert_eq!(merge_targets(0, 1).count(), 0);
        assert_eq!(merge_targets(0, 0).count(), 0);
    }

    #[test]
    fn a_merge_tag_reads_back_as_its_part() {
        for into in [0, 1, 7] {
            assert_eq!(merge_of_tag(merge_tag(into)), Some(into));
        }
    }

    #[test]
    fn the_first_item_and_a_stray_tag_merge_nowhere() {
        assert_eq!(merge_of_tag(0), None);
        assert_eq!(merge_of_tag(-1), None);
        assert_ne!(
            merge_tag(0),
            0,
            "part one must not share the tag of \"Nicht zusammenlegen\""
        );
    }
}
