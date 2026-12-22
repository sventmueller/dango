//! What happens now in an order (E223): the last steps of the session that works, as short lines, and the head line in
//! everyday words, such as "Der Builder arbeitet · Zug 3 von 20 · 12 min · 0,84 $".

use ide_factory::order::Order;
use ide_factory::station::{Condition, Role};
use splat_i18n::tf;

use super::super::words;

/// How many of the session's last steps the tab shows.
pub const STEPS: usize = 5;

/// One step of the session that works, by what it does.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NowStep {
    Reads(String),
    Edits(String),
    Runs(String),
    Searches(String),
    /// Anything else, by its title.
    Other(String),
}

impl NowStep {
    /// Its line, such as "bearbeitet `src/export.rs`".
    pub fn words(&self) -> String {
        match self {
            NowStep::Reads(path) => tf("liest {}", &[path]),
            NowStep::Edits(path) => tf("bearbeitet {}", &[path]),
            NowStep::Runs(command) => tf("führt {} aus", &[command]),
            NowStep::Searches(what) => tf("sucht {}", &[what]),
            NowStep::Other(title) => title.clone(),
        }
    }
}

/// What the tab says of what happens now: the head line's facts and the session's last steps.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Now {
    live: Live,
    steps: Vec<NowStep>,
    turn_limit: u32,
    at: super::ReadAt,
}

impl Now {
    /// What `order` shows of it at `now` (wall clock), before the session's steps are known.
    pub(super) fn of(order: &Order, now: u64) -> Now {
        Now {
            live: Live::of(order),
            steps: Vec::new(),
            turn_limit: 0,
            at: super::ReadAt(now),
        }
    }

    /// Takes the session's last `steps` and the turns a station may take.
    pub(super) fn with_steps(&mut self, steps: Vec<NowStep>, turn_limit: u32) {
        self.steps = steps;
        self.turn_limit = turn_limit;
    }

    /// Moves the head line's time on by `ms`.
    pub(super) fn age(&mut self, ms: u64) {
        self.at.age(ms);
    }

    pub(super) fn steps(&self) -> &[NowStep] {
        &self.steps
    }

    pub(super) fn headline(&self) -> Option<String> {
        self.live.line(self.at.0, self.turn_limit)
    }
}

/// What the head line rests on, taken from the order when its model is built.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Live {
    /// The role whose turn runs.
    role: Option<Role>,
    turns: u32,
    /// When the order entered its station (wall clock).
    since: Option<u64>,
    spend: String,
}

impl Live {
    pub(super) fn of(order: &Order) -> Live {
        let running = *order.condition() == Condition::Running && !order.finished();
        Live {
            role: order.crew().turn().filter(|_| running).map(|turn| turn.role()),
            turns: order.crew().visit_turns(),
            since: order.visits().last().map(|visit| visit.at.wall),
            spend: if order.accounts().spend().is_zero() {
                String::new()
            } else {
                words::spend(order.accounts().spend())
            },
        }
    }

    /// The head line while a role works, at `now` with `limit` turns per station.
    pub(super) fn line(&self, now: u64, limit: u32) -> Option<String> {
        let role = self.role?;
        let mut parts = vec![working(role).to_string()];
        if limit > 0 {
            parts.push(tf(
                "Zug {} von {}",
                &[&self.turns.max(1).to_string(), &limit.to_string()],
            ));
        }
        if let Some(since) = self.since {
            parts.push(words::duration(now.saturating_sub(since)));
        }
        if !self.spend.is_empty() {
            parts.push(self.spend.clone());
        }
        Some(parts.join(" · "))
    }
}

fn working(role: Role) -> &'static str {
    match role {
        Role::Planner => splat_i18n::t("Der Planer arbeitet"),
        Role::Builder => splat_i18n::t("Der Builder arbeitet"),
        Role::Reviewer => splat_i18n::t("Der Prüfer arbeitet"),
        Role::Scout => splat_i18n::t("Der Helfer arbeitet"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_line_names_the_role_the_turn_the_time_and_the_spend() {
        let live = Live {
            role: Some(Role::Builder),
            turns: 3,
            since: Some(1_000),
            spend: "0,84 $".into(),
        };
        let line = live.line(1_000 + 12 * 60_000, 20).unwrap_or_default();
        assert!(line.starts_with("Der Builder arbeitet · Zug 3 von 20 · "), "{line}");
        assert!(line.ends_with(" · 0,84 $"), "{line}");
        assert_eq!(Live::default().line(0, 20), None);
        assert_eq!(NowStep::Edits("src/a.rs".into()).words(), "bearbeitet src/a.rs");
    }
}
