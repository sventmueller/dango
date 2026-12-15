//! The planner's answer in the planned flow (E221, E222): a specification goes to G1 as before, questions let the
//! order wait for the user's answers, which go back to the planner in its next prompt, and a split waits for G1 of
//! the split. Whatever cannot stand goes back to the planner with the reason.

use super::{Cx, Factory, Refused};
use crate::event::{Event, Phase};
use crate::ids::OrderId;
use crate::order::Order;
use crate::split::{MAX_ROUNDS, PlanAnswer, SplitProblem, read_plan_answer};
use crate::station::{Condition, WaitReason};

/// Takes the planner's `answer`: a specification, questions, or a split.
pub(super) fn planned(factory: &mut Factory, cx: &mut Cx, id: &OrderId, answer: &str) {
    let Some(order) = factory.ledger.orders.get(id) else {
        return;
    };
    match read_plan_answer(answer) {
        PlanAnswer::Spec => factory.specified(cx, id, answer),
        PlanAnswer::Questions(questions) if may_ask(order) => {
            factory.ledger.emit(
                cx,
                id,
                Event::Clarifying {
                    questions: questions.clone(),
                },
            );
            factory.ledger.wait(cx, id, WaitReason::Clarification { questions });
        }
        PlanAnswer::Questions(_) => {
            let text = "Do not ask further questions. Write the specification or the split now, and name the \
                        assumptions you made."
                .to_string();
            back_to_planner(factory, cx, id, text);
        }
        PlanAnswer::Split(_) if order.options().part().is_some() => {
            refuse_plan(factory, cx, id, SplitProblem::Nested);
        }
        PlanAnswer::Split(parts) => {
            factory.ledger.emit(cx, id, Event::SplitProposed { parts });
            factory.ledger.set_phase(cx, id, Phase::Idle);
            factory.advance(cx, id);
        }
        PlanAnswer::Refused(problem) => refuse_plan(factory, cx, id, problem),
    }
}

/// Records why the planner's split or questions cannot stand, and sends it back with the reason.
fn refuse_plan(factory: &mut Factory, cx: &mut Cx, id: &OrderId, problem: SplitProblem) {
    let text = format!(
        "{} Answer again: with a specification, or with questions or a split in the shape described.",
        problem.describe()
    );
    factory.ledger.emit(cx, id, Event::SplitRefused { problem });
    back_to_planner(factory, cx, id, text);
}

fn back_to_planner(factory: &mut Factory, cx: &mut Cx, id: &OrderId, text: String) {
    factory.ledger.emit(cx, id, Event::Findings { text, round: false });
    factory.ledger.set_phase(cx, id, Phase::Idle);
    factory.advance(cx, id);
}

/// The user's answers to the planner's questions, one per question; fewer leave the rest open, and none let the
/// planner decide by itself.
pub(super) fn answer_questions(factory: &mut Factory, cx: &mut Cx, id: &OrderId, mut answers: Vec<String>) {
    let waits = |o: &Order| matches!(o.condition(), Condition::Waiting(WaitReason::Clarification { .. }));
    if !factory.ledger.fitting(cx, id, waits) {
        return;
    }
    let asked = factory
        .ledger
        .orders
        .get(id)
        .and_then(|o: &Order| o.family().open_questions())
        .map_or(0, <[String]>::len);
    if asked == 0 {
        cx.refuse(Some(id), Refused::NotNow);
        return;
    }
    answers.truncate(asked);
    factory.ledger.emit(cx, id, Event::Clarified { answers });
    factory.ledger.run(cx, id);
    factory.ledger.set_phase(cx, id, Phase::Idle);
    factory.advance(cx, id);
}

/// Whether the planner of `order` may still ask: before its first specification or split, within the rounds.
pub(super) fn may_ask(order: &Order) -> bool {
    let rounds = u32::try_from(order.family().clarifications().len()).unwrap_or(u32::MAX);
    rounds < MAX_ROUNDS
        && order.review().spec().is_none()
        && order.family().proposed_split().is_none()
        && order.options().part().is_none()
}
