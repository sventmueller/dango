//! What a split order shows (E221, E222): the planner's open questions, the proposed sub-orders at G1 with the
//! user's edits, a parent's sub-orders, and for a sub-order the order it is part of.

use ide_factory::split::{Part, SplitEdit};
use ide_factory::{Factory, Families, InputKind, Order, OrderId};
use splat_i18n::tf;

use super::super::words::{self, Tone};

/// A proposed sub-order at G1.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PartView {
    title: String,
    goal: String,
    criteria: Vec<String>,
    paths: Vec<String>,
    /// The parts it builds on, counted from one.
    after: Vec<usize>,
    risk: Option<String>,
}

impl PartView {
    fn of(part: &Part) -> PartView {
        PartView {
            title: part.title.clone(),
            goal: part.goal.clone(),
            criteria: part.criteria.clone(),
            paths: part.paths.clone(),
            after: part.after.iter().map(|n| n.saturating_add(1)).collect(),
            risk: part.risk.map(|r| words::risk(r).to_string()),
        }
    }

    /// Its title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// What it does.
    pub fn goal(&self) -> &str {
        &self.goal
    }

    /// Its criteria.
    pub fn criteria(&self) -> &[String] {
        &self.criteria
    }

    /// Its line under the title: allowed paths, what it builds on and its risk class.
    pub fn facts(&self) -> String {
        let mut facts = Vec::new();
        if !self.paths.is_empty() {
            facts.push(tf("Pfade: {}", &[&self.paths.join(", ")]));
        }
        if !self.after.is_empty() {
            let list: Vec<String> = self.after.iter().map(ToString::to_string).collect();
            facts.push(tf("baut auf {} auf", &[&list.join(", ")]));
        }
        if let Some(risk) = &self.risk {
            facts.push(tf("Risikoklasse {}", &[risk]));
        }
        facts.join(" · ")
    }
}

/// What the user chose for one proposed part at G1.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PartChoice {
    title: String,
    merge_into: Option<usize>,
    struck: bool,
    comment: String,
}

impl PartChoice {
    /// The choice of a part titled `title`, merged into the part `merge_into` counted from zero, struck or not, with
    /// `comment` for its builder.
    pub fn new(title: &str, merge_into: Option<usize>, struck: bool, comment: &str) -> PartChoice {
        PartChoice {
            title: title.to_string(),
            merge_into,
            struck,
            comment: comment.to_string(),
        }
    }

    /// The title as the field reads.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The part, counted from zero, it merges into.
    pub fn merge_into(&self) -> Option<usize> {
        self.merge_into
    }

    /// Whether it is struck.
    pub fn struck(&self) -> bool {
        self.struck
    }

    /// The comment for its builder.
    pub fn comment(&self) -> &str {
        &self.comment
    }
}

/// A parent's sub-order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Child {
    id: OrderId,
    number: usize,
    title: String,
    condition: String,
    tone: Tone,
    after: Vec<String>,
}

impl Child {
    /// Its order.
    pub fn id(&self) -> &OrderId {
        &self.id
    }

    /// Its tone.
    pub fn tone(&self) -> Tone {
        self.tone
    }

    /// Its line: "2 · Export · läuft: Build".
    pub fn line(&self) -> String {
        format!("{} · {} · {}", self.number, self.title, self.condition)
    }

    /// What it waits for, if it builds on others.
    pub fn after(&self) -> Option<String> {
        (!self.after.is_empty()).then(|| tf("nach {}", &[&self.after.join(", ")]))
    }
}

/// The split of an order as its tab shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Plan {
    questions: Vec<String>,
    proposal: Vec<PartView>,
    children: Vec<Child>,
    family_spend: String,
    next: Option<OrderId>,
    part_of: Option<String>,
}

impl Plan {
    pub(super) fn of(order: &Order) -> Plan {
        Plan {
            questions: order
                .family()
                .open_questions()
                .map(<[String]>::to_vec)
                .unwrap_or_default(),
            proposal: order
                .family()
                .proposed_split()
                .map(|parts| parts.iter().map(PartView::of).collect())
                .unwrap_or_default(),
            ..Plan::default()
        }
    }

    /// The plan with what only the factory knows: a parent's sub-orders and their spending, a sub-order's parent.
    pub(super) fn with_family(mut self, factory: &Factory, order: &Order) -> Plan {
        let families = Families::of(factory);
        self.children = families
            .children_of(order.id())
            .into_iter()
            .map(|child| Child {
                id: child.id().clone(),
                number: child.options().part().map_or(0, |p| p.index.saturating_add(1)),
                title: child.title().to_string(),
                condition: words::status(
                    child.station(),
                    child.condition(),
                    ide_factory::panel::Hold::of(factory, child).as_ref(),
                ),
                tone: Tone::of(child.station(), child.condition()),
                after: families
                    .predecessors(child.id())
                    .iter()
                    .map(|o| o.title().to_string())
                    .collect(),
            })
            .collect();
        if order.family().is_parent() {
            self.family_spend = words::spend(&families.family_spend(order.id()));
            self.next = families.next_acceptance(order.id()).map(|o| o.id().clone());
        }
        self.part_of = order.options().part().and_then(|part| {
            let parent = factory.order(&part.parent)?;
            Some(tf(
                "Teilauftrag {} von „{}“",
                &[&part.index.saturating_add(1).to_string(), parent.title()],
            ))
        });
        self
    }

    pub(super) fn questions(&self) -> &[String] {
        &self.questions
    }

    pub(super) fn proposal(&self) -> &[PartView] {
        &self.proposal
    }

    pub(super) fn children(&self) -> &[Child] {
        &self.children
    }

    pub(super) fn family_spend(&self) -> &str {
        &self.family_spend
    }

    pub(super) fn next(&self) -> Option<&OrderId> {
        self.next.as_ref()
    }

    pub(super) fn part_of(&self) -> Option<&str> {
        self.part_of.as_deref()
    }

    /// The answers to the open questions; `None` while none is.
    pub(super) fn answers(&self, order: &OrderId, answers: Vec<String>) -> Option<InputKind> {
        (!self.questions.is_empty()).then(|| InputKind::AnswerQuestions {
            order: order.clone(),
            answers,
        })
    }

    /// G1 of the proposed split with `choices`, one per part in its order; `None` while none is proposed.
    pub(super) fn approve(&self, order: &OrderId, choices: &[PartChoice]) -> Option<InputKind> {
        if self.proposal.is_empty() {
            return None;
        }
        Some(InputKind::ApproveSplit {
            order: order.clone(),
            edits: edits(&self.proposal, choices),
        })
    }
}

/// The edits `choices` make to `proposal`: renames and comments first, then merges, then what is struck.
fn edits(proposal: &[PartView], choices: &[PartChoice]) -> Vec<SplitEdit> {
    let mut first = Vec::new();
    let mut merges = Vec::new();
    let mut strikes = Vec::new();
    for (part, (shown, choice)) in proposal.iter().zip(choices).enumerate() {
        let title = choice.title.trim();
        if !title.is_empty() && title != shown.title {
            first.push(SplitEdit::Rename {
                part,
                title: title.to_string(),
            });
        }
        let comment = choice.comment.trim();
        if !comment.is_empty() {
            first.push(SplitEdit::Comment {
                part,
                text: comment.to_string(),
            });
        }
        if choice.struck {
            strikes.push(SplitEdit::Strike { part });
        } else if let Some(into) = choice.merge_into.filter(|into| *into != part) {
            merges.push(SplitEdit::Merge { into, from: part });
        }
    }
    first.extend(merges);
    first.extend(strikes);
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(title: &str) -> PartView {
        PartView {
            title: title.into(),
            goal: String::new(),
            criteria: vec!["c".into()],
            paths: Vec::new(),
            after: vec![1],
            risk: None,
        }
    }

    #[test]
    fn choices_become_renames_and_comments_before_merges_and_strikes() {
        let proposal = [part("A"), part("B"), part("C")];
        let choices = [
            PartChoice {
                title: "A".into(),
                ..PartChoice::default()
            },
            PartChoice {
                title: " Bee ".into(),
                comment: "keep it small".into(),
                merge_into: Some(0),
                ..PartChoice::default()
            },
            PartChoice {
                title: "C".into(),
                struck: true,
                merge_into: Some(0),
                ..PartChoice::default()
            },
        ];
        assert_eq!(
            edits(&proposal, &choices),
            vec![
                SplitEdit::Rename {
                    part: 1,
                    title: "Bee".into()
                },
                SplitEdit::Comment {
                    part: 1,
                    text: "keep it small".into()
                },
                SplitEdit::Merge { into: 0, from: 1 },
                SplitEdit::Strike { part: 2 },
            ]
        );
        assert_eq!(proposal[0].facts(), "baut auf 1 auf");
    }
}
