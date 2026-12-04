//! What an order knows of its planner's questions and of its split (E221, E222), and how long it waited for the user.

use serde::Serialize;

use crate::event::Event;
use crate::ids::OrderId;
use crate::split::{Clarification, Part};
use crate::time::Stamp;

/// An order's questions, split and sub-orders.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Family {
    clarifications: Vec<Clarification>,
    proposal: Option<Vec<Part>>,
    parts: Vec<Part>,
    children: Vec<OrderId>,
    landed: Option<(String, Stamp)>,
}

impl Family {
    /// The planner's rounds of questions and the user's answers (E221).
    pub fn clarifications(&self) -> &[Clarification] {
        &self.clarifications
    }

    /// The planner's questions while they wait for the user's answers.
    pub fn open_questions(&self) -> Option<&[String]> {
        self.clarifications
            .last()
            .filter(|round| round.answers.is_none())
            .map(|round| round.questions.as_slice())
    }

    /// The planner's split while it waits for G1 (E222).
    pub fn proposed_split(&self) -> Option<&[Part]> {
        self.proposal.as_deref()
    }

    /// The split as G1 approved it, one part per child in [`Family::children`].
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The sub-orders, once G1 approved the split.
    pub fn children(&self) -> &[OrderId] {
        &self.children
    }

    /// Whether the order was split: it has no worktree of its own, and its sub-orders do the work.
    pub fn is_parent(&self) -> bool {
        !self.children.is_empty()
    }

    /// The commit the order's take-over made on the base branch, and when.
    pub fn landed(&self) -> Option<(&str, Stamp)> {
        self.landed.as_ref().map(|(commit, at)| (commit.as_str(), *at))
    }

    pub(super) fn land(&mut self, commit: &str, at: Stamp) {
        self.landed = Some((commit.to_string(), at));
    }

    /// Takes `event` in; whether it proposed a split, which replaces the specification.
    pub(super) fn apply(&mut self, event: &Event) -> bool {
        match event {
            Event::Clarifying { questions } => self.clarifications.push(Clarification {
                questions: questions.clone(),
                answers: None,
            }),
            Event::Clarified { answers } => {
                if let Some(round) = self.clarifications.last_mut().filter(|r| r.answers.is_none()) {
                    round.answers = Some(answers.clone());
                }
            }
            Event::SplitProposed { parts } => {
                self.proposal = Some(parts.clone());
                return true;
            }
            Event::SplitApproved { parts, children } => {
                self.proposal = None;
                self.parts.clone_from(parts);
                self.children.clone_from(children);
            }
            _ => {}
        }
        false
    }

    /// Drops the proposal, as a specification that comes instead does.
    pub(super) fn drop_proposal(&mut self) {
        self.proposal = None;
    }
}

/// How long an order waited for the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Waited {
    since: Option<Stamp>,
    ms: u64,
}

impl Waited {
    /// Since when it waits, while it does.
    pub fn since(&self) -> Option<Stamp> {
        self.since
    }

    /// How long it waited in total, the running wait up to `now` (wall clock) included.
    pub fn ms(&self, now: u64) -> u64 {
        self.ms + self.since.map_or(0, |since| now.saturating_sub(since.wall))
    }

    /// The order waits for the user at `at`, or stops waiting.
    pub(super) fn set(&mut self, waiting: bool, at: Stamp) {
        if waiting {
            self.since.get_or_insert(at);
        } else if let Some(since) = self.since.take() {
            self.ms += at.wall.saturating_sub(since.wall);
        }
    }
}
