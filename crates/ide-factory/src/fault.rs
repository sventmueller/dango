//! What went wrong in a step of an order, as its log keeps it (E519): its kind, by which the app tries again or not,
//! a code with its arguments, which the app puts into the user's words only when it shows them, and the detail in the
//! words of the program that failed. An entry without a code shows its detail as it is, as those do that were written
//! when the app still logged its own words.

use serde::{Deserialize, Serialize};

/// The codes of what the factory itself finds missing before a step.
pub const NO_WORKTREE: &str = "step.no_worktree";
pub const NO_BASE: &str = "step.no_base";
pub const NOT_FROZEN: &str = "step.not_frozen";

/// The app answered an action with a result of another one.
pub const UNEXPECTED_RESULT: &str = "step.unexpected_result";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "&'static str")]
pub enum FaultKind {
    /// It goes away by itself, such as a lock another git holds.
    Transient,
    /// The user has to do something, such as sign in or free disk space.
    NeedsUser,
    /// Trying again gives the same.
    Permanent,
}

impl From<FaultKind> for &'static str {
    fn from(kind: FaultKind) -> &'static str {
        match kind {
            FaultKind::Transient => "transient",
            FaultKind::NeedsUser => "needs_user",
            FaultKind::Permanent => "permanent",
        }
    }
}

/// A kind this build does not know is none it may try again.
impl From<String> for FaultKind {
    fn from(name: String) -> FaultKind {
        match name.as_str() {
            "transient" => FaultKind::Transient,
            "needs_user" => FaultKind::NeedsUser,
            _ => FaultKind::Permanent,
        }
    }
}

/// Why a step failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<FaultKind>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    code: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    of: Option<Box<Fault>>,
}

impl Fault {
    /// A fault without a code, shown as `detail` reads.
    pub fn said(detail: impl Into<String>) -> Fault {
        Fault {
            detail: detail.into(),
            kind: None,
            code: String::new(),
            args: Vec::new(),
            of: None,
        }
    }

    pub fn new(kind: FaultKind, code: &str, detail: impl Into<String>) -> Fault {
        Fault {
            kind: Some(kind),
            code: code.to_string(),
            ..Fault::said(detail)
        }
    }

    /// The same with what its sentence names, such as a hook or files.
    #[must_use]
    pub fn with(mut self, args: impl IntoIterator<Item = String>) -> Fault {
        self.args = args.into_iter().collect();
        self
    }

    #[must_use]
    pub fn from_fault(mut self, of: Fault) -> Fault {
        self.of = Some(Box::new(of));
        self
    }

    /// What the program that failed said, untranslated; the app's own words in an entry from before the code.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// `None` in an entry from before faults had a kind.
    pub fn kind(&self) -> Option<FaultKind> {
        self.kind
    }

    /// Which sentence says it, empty where the detail does.
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn args(&self) -> &[String] {
        &self.args
    }

    pub fn of(&self) -> Option<&Fault> {
        self.of.as_deref()
    }

    pub fn transient(&self) -> bool {
        self.kind == Some(FaultKind::Transient)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::OpResult;
    use crate::publish::{PublishFailure, PublishStep};
    use crate::station::FailReason;

    #[test]
    fn an_entry_from_before_the_kinds_keeps_its_words_and_is_written_as_it_was() {
        let effect = r#"{"reason":"effect","effect":"commit","detail":"Git ist fehlgeschlagen."}"#;
        let reason: FailReason = serde_json::from_str(effect).unwrap();
        assert_eq!(
            reason,
            FailReason::Effect {
                effect: "commit".into(),
                fault: Fault::said("Git ist fehlgeschlagen.")
            }
        );
        assert_eq!(serde_json::to_string(&reason).unwrap(), effect);
        let step = r#"{"failure":"step","step":"push","detail":"Kein Token."}"#;
        let failure: PublishFailure = serde_json::from_str(step).unwrap();
        let (step_, fault) = (PublishStep::Push, Fault::said("Kein Token."));
        assert_eq!(failure, PublishFailure::Step { step: step_, fault });
        assert_eq!(serde_json::to_string(&failure).unwrap(), step);
    }

    #[test]
    fn a_fault_reads_back_with_its_kind_and_an_older_build_finds_its_detail() {
        let inner = Fault::new(FaultKind::Transient, "git.timed_out", "git took too long");
        let fault = Fault::new(FaultKind::NeedsUser, "git.hook_failed", "the hook failed")
            .with(["pre-commit".to_string()])
            .from_fault(inner);
        let result = OpResult::Failed { fault };
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["detail"], "the hook failed");
        assert_eq!(serde_json::from_value::<OpResult>(json).unwrap(), result);
    }

    #[test]
    fn an_unknown_kind_is_not_tried_again() {
        let fault: Fault = serde_json::from_str(r#"{"detail":"x","kind":"cosmic"}"#).unwrap();
        assert_eq!(fault.kind(), Some(FaultKind::Permanent));
        assert!(!fault.transient());
    }
}
