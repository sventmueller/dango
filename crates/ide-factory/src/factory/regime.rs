//! What a factory runs its orders under: the stage new orders get, the rule set in force and what is wrong with the
//! workflow file. A rule set with errors never takes the place of one without (E190).

use crate::ids::ConfirmationHash;
use crate::station::Stage;
use crate::workflow::rules::Rules;
use crate::workflow::{UserDefaults, WorkflowError};

/// The stage, the rule set and the workflow file's errors of a factory.
#[derive(Debug, Clone)]
pub struct Regime {
    stage: Stage,
    rules: Rules,
    errors: Vec<WorkflowError>,
}

/// The rule set handed in has errors, so the one before stays.
pub(super) struct Invalid;

impl Regime {
    pub(super) fn new(stage: Stage, rules: Rules) -> Regime {
        Regime {
            stage,
            errors: rules.errors().to_vec(),
            rules,
        }
    }

    /// The stage new orders run in; each order keeps the stage it was created in.
    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub(super) fn set_stage(&mut self, stage: Stage) {
        self.stage = stage;
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// The workflow file's errors; while there are any, no new station starts.
    pub fn errors(&self) -> &[WorkflowError] {
        &self.errors
    }

    /// How many orders may run at once: the rule set's number, one while the folder runs in stage 1.
    pub fn parallel_limit(&self) -> u32 {
        if self.stage == Stage::One {
            1
        } else {
            self.rules.limits().parallel_orders().max(1)
        }
    }

    /// Puts `rules` in force; whether they differ from those before.
    pub(super) fn take(&mut self, rules: Rules) -> Result<bool, Invalid> {
        self.errors = rules.errors().to_vec();
        if !self.errors.is_empty() {
            return Err(Invalid);
        }
        let changed = rules.hash() != self.rules.hash();
        self.rules = rules;
        Ok(changed)
    }

    /// The rules a new order is checked against, which are none that hold while the workflow file has errors.
    pub(super) fn for_new_order(&self) -> Rules {
        if self.errors.is_empty() {
            self.rules.clone()
        } else {
            Rules::invalid(&UserDefaults::default(), self.errors.clone())
        }
    }

    /// The user confirmed the gate commands with `hash`; whether that is still the hash of the rule set's.
    pub(super) fn confirm_gates(&mut self, hash: &ConfirmationHash) -> bool {
        let current = Some(hash) == self.rules.gate_hash();
        if current {
            self.rules.confirm_gates();
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::WorkflowErrorKind;
    use crate::workflow::rules::Confirmations;

    #[test]
    fn a_rule_set_with_errors_leaves_the_one_before_in_force_until_a_valid_one_comes() {
        let valid = || Rules::new(&UserDefaults::default(), None, &Confirmations::default());
        let mut regime = Regime::new(Stage::Two, valid());
        let error = WorkflowError {
            key: "stage".into(),
            line: None,
            column: None,
            kind: WorkflowErrorKind::UnknownKey,
        };
        let broken = Rules::invalid(&UserDefaults::default(), vec![error.clone()]);
        assert!(regime.take(broken).is_err());
        assert_eq!((regime.errors(), regime.rules()), (&[error][..], &valid()));
        assert!(!regime.for_new_order().errors().is_empty());
        assert!(matches!(regime.take(valid()), Ok(false)));
        assert!(regime.errors().is_empty() && regime.for_new_order().errors().is_empty());
    }
}
