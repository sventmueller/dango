//! The planner's two other answers in the planned flow (E221, E222): questions before the specification, and a split
//! of a large order into sub-orders with dependencies between them, read as structured answers like the reviewer's
//! verdict (A19, A29); and G1's edits of a split before it is approved.
//!
//! Limits: at most [`MAX_QUESTIONS`] questions per round and [`MAX_ROUNDS`] rounds per order, so a planner cannot keep
//! the order waiting on the user; [`MIN_PARTS`] to [`MAX_PARTS`] sub-orders, none of which splits again.

use serde::{Deserialize, Serialize};

use crate::gates::PathScope;
use crate::ids::OrderId;
use crate::station::RiskClass;

/// How many questions one round takes; further ones are dropped.
pub const MAX_QUESTIONS: usize = 5;

/// How many rounds of questions an order takes; after them the planner must write the specification or the split.
pub const MAX_ROUNDS: u32 = 2;

/// The fewest sub-orders a planner may propose.
pub const MIN_PARTS: usize = 2;

/// The most sub-orders an order splits into (E222).
pub const MAX_PARTS: usize = 8;

/// One round of the planner's questions and the user's answers (E221).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clarification {
    /// The questions.
    pub questions: Vec<String>,
    /// The answers, one per question, empty for one left open; `None` while the user has not answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<String>>,
}

/// One sub-order of a split (E222).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// Its title.
    pub title: String,
    /// What it does, in the planner's words; empty for the title alone.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goal: String,
    /// Its criteria, one testable criterion each.
    pub criteria: Vec<String>,
    /// Its allowed paths; empty for none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// The parts it builds on, by their place in the split counted from zero.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<usize>,
    /// The risk class the planner proposes for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<RiskClass>,
    /// The user's comment at G1, which goes to its builder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// What makes an order a sub-order: its parent and the sub-orders it waits for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartOf {
    /// The order it is part of.
    pub parent: OrderId,
    /// Its place in the approved split, from zero.
    pub index: usize,
    /// The sub-orders whose take-over it waits for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<OrderId>,
    /// The parent's goal, which its builder reads as context.
    pub parent_goal: String,
    /// Whether the parent's goal is foreign text, as an issue's (E176).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub foreign: bool,
    /// The user's comment at G1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Why a split cannot stand; places of parts count from zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "problem")]
pub enum SplitProblem {
    /// The answer names questions or a split but does not follow their shape.
    Unreadable,
    /// Fewer parts than allowed.
    TooFew {
        /// How many.
        count: usize,
    },
    /// More parts than allowed.
    TooMany {
        /// How many.
        count: usize,
    },
    /// A part has no title.
    MissingTitle {
        /// The part.
        part: usize,
    },
    /// A part has no criterion.
    MissingCriteria {
        /// The part.
        part: usize,
    },
    /// A pattern of a part's allowed paths does not parse.
    BadScope {
        /// The part.
        part: usize,
        /// The pattern.
        pattern: String,
        /// globset's words.
        message: String,
    },
    /// A part builds on itself.
    SelfDependency {
        /// The part.
        part: usize,
    },
    /// A part builds on a part the split does not have.
    UnknownDependency {
        /// The part.
        part: usize,
        /// The place it names.
        after: usize,
    },
    /// Parts build on each other in a circle.
    Cycle {
        /// The parts in or behind the circle.
        parts: Vec<usize>,
    },
    /// A part splits again, or a sub-order's planner proposed a split.
    Nested,
    /// An edit names a part that is not there, or no longer.
    UnknownPart {
        /// The part.
        part: usize,
    },
    /// An edit merges a part into itself.
    MergeWithItself {
        /// The part.
        part: usize,
    },
}

impl SplitProblem {
    /// The problem in words for the planner, with parts counted from one as its answer counts them.
    pub fn describe(&self) -> String {
        let n = |part: &usize| part.saturating_add(1);
        match self {
            SplitProblem::Unreadable => "Your answer could not be read as questions or a split.".into(),
            SplitProblem::TooFew { count } => format!("A split needs at least {MIN_PARTS} sub-orders, not {count}."),
            SplitProblem::TooMany { count } => format!("A split has at most {MAX_PARTS} sub-orders, not {count}."),
            SplitProblem::MissingTitle { part } => format!("Sub-order {} has no title.", n(part)),
            SplitProblem::MissingCriteria { part } => format!("Sub-order {} has no criterion.", n(part)),
            SplitProblem::BadScope { part, pattern, message } => {
                format!(
                    "Sub-order {} has an invalid path pattern `{pattern}`: {message}",
                    n(part)
                )
            }
            SplitProblem::SelfDependency { part } => format!("Sub-order {} builds on itself.", n(part)),
            SplitProblem::UnknownDependency { part, after } => {
                format!(
                    "Sub-order {} builds on sub-order {}, which does not exist.",
                    n(part),
                    n(after)
                )
            }
            SplitProblem::Cycle { parts } => {
                let list: Vec<String> = parts.iter().map(|p| n(p).to_string()).collect();
                format!("Sub-orders {} build on each other in a circle.", list.join(", "))
            }
            SplitProblem::Nested => "A sub-order cannot be split again.".into(),
            SplitProblem::UnknownPart { part } => format!("There is no sub-order {}.", n(part)),
            SplitProblem::MergeWithItself { part } => format!("Sub-order {} cannot merge with itself.", n(part)),
        }
    }
}

/// What the planner answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanAnswer {
    /// The specification, in Markdown.
    Spec,
    /// Questions for the user, at most [`MAX_QUESTIONS`].
    Questions(Vec<String>),
    /// A valid split.
    Split(Vec<Part>),
    /// Questions or a split that cannot stand.
    Refused(SplitProblem),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPart {
    title: String,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    criteria: Vec<String>,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    after: Vec<usize>,
    #[serde(default)]
    risk: Option<RiskClass>,
}

/// Reads the planner's `answer`: JSON with `questions` or `split` alone, else the specification.
pub fn read_plan_answer(answer: &str) -> PlanAnswer {
    let Some(value) =
        crate::verdict::json_in(answer).and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
    else {
        return PlanAnswer::Spec;
    };
    let Some(object) = value.as_object() else {
        return PlanAnswer::Spec;
    };
    let only = |key: &str| object.len() == 1 && object.contains_key(key);
    if only("questions") {
        return read_questions(&object["questions"]);
    }
    if !only("split") {
        return PlanAnswer::Spec;
    }
    let Some(items) = object["split"].as_array() else {
        return PlanAnswer::Refused(SplitProblem::Unreadable);
    };
    if items.iter().any(|item| item.get("split").is_some()) {
        return PlanAnswer::Refused(SplitProblem::Nested);
    }
    let Ok(raw) = serde_json::from_value::<Vec<RawPart>>(object["split"].clone()) else {
        return PlanAnswer::Refused(SplitProblem::Unreadable);
    };
    let mut parts = Vec::new();
    for raw in raw {
        let Some(after) = raw
            .after
            .iter()
            .map(|n| n.checked_sub(1))
            .collect::<Option<Vec<usize>>>()
        else {
            return PlanAnswer::Refused(SplitProblem::Unreadable);
        };
        parts.push(Part {
            title: raw.title.trim().to_string(),
            goal: raw.goal.trim().to_string(),
            criteria: clean(raw.criteria),
            paths: clean(raw.paths),
            after,
            risk: raw.risk,
            comment: None,
        });
    }
    match check_split(&parts, MIN_PARTS) {
        Ok(()) => PlanAnswer::Split(parts),
        Err(problem) => PlanAnswer::Refused(problem),
    }
}

fn read_questions(value: &serde_json::Value) -> PlanAnswer {
    let Ok(questions) = serde_json::from_value::<Vec<String>>(value.clone()) else {
        return PlanAnswer::Refused(SplitProblem::Unreadable);
    };
    let mut questions = clean(questions);
    questions.truncate(MAX_QUESTIONS);
    if questions.is_empty() {
        PlanAnswer::Refused(SplitProblem::Unreadable)
    } else {
        PlanAnswer::Questions(questions)
    }
}

fn clean(items: Vec<String>) -> Vec<String> {
    items
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

/// Checks `parts` as a split of at least `min` parts: titles, criteria, allowed paths, and dependencies that name
/// other parts and run in no circle.
pub fn check_split(parts: &[Part], min: usize) -> Result<(), SplitProblem> {
    if parts.len() < min {
        return Err(SplitProblem::TooFew { count: parts.len() });
    }
    if parts.len() > MAX_PARTS {
        return Err(SplitProblem::TooMany { count: parts.len() });
    }
    for (index, part) in parts.iter().enumerate() {
        if part.title.trim().is_empty() {
            return Err(SplitProblem::MissingTitle { part: index });
        }
        if part.criteria.iter().all(|c| c.trim().is_empty()) {
            return Err(SplitProblem::MissingCriteria { part: index });
        }
        if let Err(error) = PathScope::new(&part.paths) {
            return Err(SplitProblem::BadScope {
                part: index,
                pattern: error.pattern,
                message: error.message,
            });
        }
        for &after in &part.after {
            if after == index {
                return Err(SplitProblem::SelfDependency { part: index });
            }
            if after >= parts.len() {
                return Err(SplitProblem::UnknownDependency { part: index, after });
            }
        }
    }
    let stuck = circled(parts);
    if stuck.is_empty() {
        Ok(())
    } else {
        Err(SplitProblem::Cycle { parts: stuck })
    }
}

/// The parts that never become free when parts are taken in the order their dependencies allow.
fn circled(parts: &[Part]) -> Vec<usize> {
    let mut done = vec![false; parts.len()];
    loop {
        let free: Vec<usize> = (0..parts.len())
            .filter(|&i| !done[i] && parts[i].after.iter().all(|&a| done.get(a).copied().unwrap_or(true)))
            .collect();
        if free.is_empty() {
            break;
        }
        for i in free {
            done[i] = true;
        }
    }
    (0..parts.len()).filter(|&i| !done[i]).collect()
}

/// A change the user makes to a split at G1; parts are named by their place in the proposal, from zero, whatever
/// edits before changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "edit")]
pub enum SplitEdit {
    /// Gives a part another title.
    Rename {
        /// The part.
        part: usize,
        /// The title.
        title: String,
    },
    /// Merges `from` into `into`: its goal, criteria, allowed paths and dependencies join `into`'s, and parts that
    /// built on it build on `into`.
    Merge {
        /// The part that stays.
        into: usize,
        /// The part that goes.
        from: usize,
    },
    /// Strikes a part; parts that built on it build on what it built on.
    Strike {
        /// The part.
        part: usize,
    },
    /// A comment for the part's builder.
    Comment {
        /// The part.
        part: usize,
        /// The comment.
        text: String,
    },
}

/// `parts` with `edits` applied in turn, checked as a split of at least one part.
pub fn edit_split(parts: &[Part], edits: &[SplitEdit]) -> Result<Vec<Part>, SplitProblem> {
    let mut slots: Vec<Option<Part>> = parts.iter().cloned().map(Some).collect();
    for edit in edits {
        apply_edit(&mut slots, edit)?;
    }
    let places: Vec<Option<usize>> = slots
        .iter()
        .scan(0, |next, slot| {
            Some(slot.as_ref().map(|_| {
                *next += 1;
                *next - 1
            }))
        })
        .collect();
    let edited: Vec<Part> = slots
        .into_iter()
        .flatten()
        .map(|mut part| {
            part.after = part
                .after
                .iter()
                .filter_map(|a| places.get(*a).copied().flatten())
                .collect();
            part
        })
        .collect();
    check_split(&edited, 1)?;
    Ok(edited)
}

fn apply_edit(slots: &mut [Option<Part>], edit: &SplitEdit) -> Result<(), SplitProblem> {
    match edit {
        SplitEdit::Rename { part, title } => {
            known(slots, *part)?;
            if title.trim().is_empty() {
                return Err(SplitProblem::MissingTitle { part: *part });
            }
            if let Some(Some(slot)) = slots.get_mut(*part) {
                slot.title = title.trim().to_string();
            }
        }
        SplitEdit::Comment { part, text } => {
            known(slots, *part)?;
            if let Some(Some(slot)) = slots.get_mut(*part)
                && !text.trim().is_empty()
            {
                slot.comment = Some(joined(slot.comment.as_deref(), text.trim()));
            }
        }
        SplitEdit::Strike { part } => {
            known(slots, *part)?;
            let struck = slots[*part].take().map(|p| p.after).unwrap_or_default();
            for slot in slots.iter_mut().flatten() {
                if slot.after.contains(part) {
                    slot.after.retain(|a| a != part);
                    slot.after.extend(struck.iter().copied());
                    slot.after.sort_unstable();
                    slot.after.dedup();
                }
            }
        }
        SplitEdit::Merge { into, from } => merge(slots, *into, *from)?,
    }
    Ok(())
}

fn known(slots: &[Option<Part>], part: usize) -> Result<(), SplitProblem> {
    if slots.get(part).is_some_and(Option::is_some) {
        Ok(())
    } else {
        Err(SplitProblem::UnknownPart { part })
    }
}

fn merge(slots: &mut [Option<Part>], into: usize, from: usize) -> Result<(), SplitProblem> {
    known(slots, into)?;
    known(slots, from)?;
    if into == from {
        return Err(SplitProblem::MergeWithItself { part: into });
    }
    let Some(gone) = slots[from].take() else {
        return Err(SplitProblem::UnknownPart { part: from });
    };
    if let Some(Some(kept)) = slots.get_mut(into) {
        if !gone.goal.is_empty() || !kept.goal.is_empty() {
            let goal = if kept.goal.is_empty() { &kept.title } else { &kept.goal };
            let other = if gone.goal.is_empty() { &gone.title } else { &gone.goal };
            kept.goal = joined(Some(goal), other);
        }
        for criterion in gone.criteria {
            if !kept.criteria.contains(&criterion) {
                kept.criteria.push(criterion);
            }
        }
        if kept.paths.is_empty() || gone.paths.is_empty() {
            kept.paths.clear();
        } else {
            for path in gone.paths {
                if !kept.paths.contains(&path) {
                    kept.paths.push(path);
                }
            }
        }
        kept.after.extend(gone.after);
        kept.risk = kept.risk.max(gone.risk);
        if let Some(comment) = gone.comment {
            kept.comment = Some(joined(kept.comment.as_deref(), &comment));
        }
    }
    for slot in slots.iter_mut().flatten() {
        for after in &mut slot.after {
            if *after == from {
                *after = into;
            }
        }
        slot.after.sort_unstable();
        slot.after.dedup();
    }
    if let Some(Some(kept)) = slots.get_mut(into) {
        kept.after.retain(|a| *a != into && *a != from);
    }
    Ok(())
}

fn joined(first: Option<&str>, second: &str) -> String {
    match first.filter(|f| !f.is_empty()) {
        Some(first) => format!("{first}\n\n{second}"),
        None => second.to_string(),
    }
}

/// The part of the planner's prompt that offers questions, while `ask` allows them, and a split.
pub fn planner_choices(ask: bool) -> String {
    let questions = if ask {
        format!(
            "\n\nIf something essential is unclear and you cannot decide it from the code, ask instead of guessing: \
             answer with JSON only, at most {MAX_QUESTIONS} questions, and you get the user's answers in your next \
             prompt:\n\n```json\n{{\"questions\": [\"Which format should the export use?\"]}}\n```"
        )
    } else {
        String::new()
    };
    format!(
        "## Before you write the specification{questions}\n\nIf the goal asks for sub-orders or the order is too large for one \
         builder, split it: then your whole answer is the JSON below and you write no specification. Give {MIN_PARTS} \
         to {MAX_PARTS} sub-orders, each with a title, a goal, \
         testable criteria, the paths it may change, and in `after` the numbers of the sub-orders it builds on, \
         counted from 1. A sub-order starts once those are taken over; sub-orders that build on nothing run side by \
         side, so give them paths that do not overlap. Sub-orders cannot be split again.\n\n```json\n{{\"split\": \
         [{{\"title\": \"Parser\", \"goal\": \"Read the format.\", \"criteria\": [\"parses the header\"], \
         \"paths\": [\"src/parse/**\"], \"after\": [], \"risk\": \"low\"}}, {{\"title\": \"Export\", \"goal\": \
         \"Write the format.\", \"criteria\": [\"writes the header\"], \"paths\": [\"src/export/**\"], \"after\": \
         [1]}}]}}\n```"
    )
}

/// The questions asked so far and the user's answers, for the planner's next prompt.
pub fn answers_text(rounds: &[Clarification]) -> String {
    let mut lines = Vec::new();
    for round in rounds {
        let Some(answers) = &round.answers else { continue };
        for (index, question) in round.questions.iter().enumerate() {
            let answer = answers.get(index).map(|a| a.trim()).filter(|a| !a.is_empty());
            lines.push(format!(
                "- Q: {question}\n  A: {}",
                answer.unwrap_or("(not answered; decide yourself and say so)")
            ));
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("## The user's answers to your questions\n\n{}", lines.join("\n"))
    }
}

/// The specification of a sub-order, which its G1 approved with the split.
pub fn part_spec(parent_title: &str, part: &Part) -> String {
    let mut text = format!("# {}\n\nPart of: {parent_title}\n", part.title);
    if !part.goal.is_empty() {
        text.push_str(&format!("\n## Goal\n\n{}\n", part.goal));
    }
    text.push_str("\n## Criteria\n\n");
    for criterion in &part.criteria {
        text.push_str(&format!("- {criterion}\n"));
    }
    if !part.paths.is_empty() {
        text.push_str("\n## Path scope\n\n");
        for path in &part.paths {
            text.push_str(&format!("- {path}\n"));
        }
    }
    if let Some(comment) = &part.comment {
        text.push_str(&format!("\n## Comment\n\n{comment}\n"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(title: &str, after: &[usize], paths: &[&str]) -> Part {
        Part {
            title: title.into(),
            goal: String::new(),
            criteria: vec![format!("{title} works")],
            paths: paths.iter().map(|p| p.to_string()).collect(),
            after: after.to_vec(),
            risk: None,
            comment: None,
        }
    }

    #[test]
    fn answers_are_told_apart() {
        assert_eq!(read_plan_answer("# Spec\n\n## Criteria\n- a {b}\n"), PlanAnswer::Spec);
        assert_eq!(
            read_plan_answer(r#"{"questions":["A?"," ","B?","C?","D?","E?","F?"]}"#),
            PlanAnswer::Questions(vec!["A?".into(), "B?".into(), "C?".into(), "D?".into(), "E?".into()])
        );
        let split = r#"```json
{"split":[{"title":"A","criteria":["a"],"paths":["src/a/**"]},{"title":"B","criteria":["b"],"after":[1]}]}
```"#;
        let PlanAnswer::Split(parts) = read_plan_answer(split) else {
            panic!("a split")
        };
        assert_eq!(parts[1].after, [0]);
        assert_eq!(
            read_plan_answer(r#"{"split":[{"title":"A","criteria":["a"],"split":[]}]}"#),
            PlanAnswer::Refused(SplitProblem::Nested)
        );
        assert_eq!(
            read_plan_answer(r#"{"questions":[]}"#),
            PlanAnswer::Refused(SplitProblem::Unreadable)
        );
    }

    #[test]
    fn invalid_splits_say_why() {
        let cases = [
            (vec![part("A", &[], &[])], SplitProblem::TooFew { count: 1 }),
            (
                vec![part("A", &[0], &[]), part("B", &[], &[])],
                SplitProblem::SelfDependency { part: 0 },
            ),
            (
                vec![part("A", &[5], &[]), part("B", &[], &[])],
                SplitProblem::UnknownDependency { part: 0, after: 5 },
            ),
            (
                vec![part("A", &[1], &[]), part("B", &[0], &[]), part("C", &[], &[])],
                SplitProblem::Cycle { parts: vec![0, 1] },
            ),
            (
                (0..9).map(|i| part(&format!("P{i}"), &[], &[])).collect(),
                SplitProblem::TooMany { count: 9 },
            ),
            (
                vec![part("", &[], &[]), part("B", &[], &[])],
                SplitProblem::MissingTitle { part: 0 },
            ),
        ];
        for (parts, want) in cases {
            assert_eq!(check_split(&parts, MIN_PARTS), Err(want));
        }
    }

    #[test]
    fn edits_rename_merge_strike_and_comment() {
        let parts = vec![
            part("A", &[], &["src/a/**"]),
            part("B", &[0], &["src/b/**"]),
            part("C", &[1], &["src/c/**"]),
            part("D", &[2], &[]),
        ];
        let edits = [
            SplitEdit::Rename {
                part: 0,
                title: "Core".into(),
            },
            SplitEdit::Merge { into: 0, from: 1 },
            SplitEdit::Strike { part: 2 },
            SplitEdit::Comment {
                part: 3,
                text: "Keep it small.".into(),
            },
        ];
        let edited = edit_split(&parts, &edits).unwrap();
        assert_eq!(edited.len(), 2);
        assert_eq!(edited[0].title, "Core");
        assert_eq!(edited[0].criteria, ["A works", "B works"]);
        assert_eq!(edited[0].paths, ["src/a/**", "src/b/**"]);
        assert!(edited[0].after.is_empty());
        assert_eq!(edited[1].after, [0], "D built on C, which built on what is now Core");
        assert_eq!(edited[1].comment.as_deref(), Some("Keep it small."));
        assert_eq!(
            edit_split(&parts, &[SplitEdit::Strike { part: 9 }]),
            Err(SplitProblem::UnknownPart { part: 9 })
        );
        assert_eq!(
            edit_split(&parts, &[SplitEdit::Merge { into: 1, from: 1 }]),
            Err(SplitProblem::MergeWithItself { part: 1 })
        );
    }
}
