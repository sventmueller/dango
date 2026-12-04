//! The self-test's hooks of `split.rs`.

use super::*;

impl OrderTab {
    /// Types `answers` into the answer fields; whether there are as many.
    pub(crate) fn type_answers(&self, answers: &[String]) -> bool {
        self.shown_now();
        let plan = self.ivars().plan.borrow();
        if plan.answers.len() != answers.len() {
            return false;
        }
        for (field, answer) in plan.answers.iter().zip(answers) {
            field.setStringValue(&ns(answer));
        }
        true
    }

    /// Sets the choices of the proposed parts; whether there are as many.
    pub(crate) fn choose_parts(&self, choices: &[PartChoice]) -> bool {
        self.shown_now();
        let plan = self.ivars().plan.borrow();
        if plan.parts.len() != choices.len() {
            return false;
        }
        for (part, choice) in plan.parts.iter().zip(choices) {
            part.title.setStringValue(&ns(choice.title()));
            part.merge.selectItemWithTag(
                choice
                    .merge_into()
                    .and_then(|i| isize::try_from(i.saturating_add(1)).ok())
                    .unwrap_or(0),
            );
            part.strike.setState(crate::draft::state(choice.struck()));
            part.comment.setStringValue(&ns(choice.comment()));
        }
        true
    }

    /// The choices the proposed parts' fields read.
    pub(crate) fn part_choices(&self) -> Vec<PartChoice> {
        self.shown_now();
        choices(&self.ivars().plan.borrow().parts)
    }

    /// Builds the views of the order read last if they wait for the tab to come into view.
    fn shown_now(&self) {
        if !self.ivars().shown.get() {
            self.show_detail();
        }
    }
}
