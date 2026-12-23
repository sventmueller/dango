//! The words for the steps that stop an order when they fail.

use ide_factory::checks;
use splat_i18n::t;

/// The words for the step the log keeps as `name`; a name of another version, or one that is git's own word, stays.
pub(super) fn step(name: &str) -> &str {
    match name {
        checks::CHANGED_FILES => t("Geänderte Dateien"),
        checks::PATH_SCOPE => t("Erlaubte Pfade"),
        checks::SECRETS_SCAN => t("Secrets-Prüfung"),
        checks::REF_WATCH => t("Branches"),
        checks::GATE => t("Prüfschritte"),
        checks::REVIEW_INPUT => t("Prüfer"),
        checks::MANIFEST => t("Eingaben der Prüfung"),
        checks::FREEZE => t("Agenten-Konfiguration"),
        checks::DAY_BUDGET => t("Tagesbudget"),
        "prepare worktree" | "remove worktree" | "remove checkpoints" => t("Worktree"),
        "setup" => t("Einrichtung"),
        "test services" => t("Testdienste"),
        "commit" => t("Commit"),
        "reject hunks" => t("Abschnitte des Diffs"),
        "merge target" | "take over" => t("Übernahme"),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_has_its_words_and_an_unknown_one_keeps_its_name() {
        assert_eq!(step(checks::SECRETS_SCAN), "Secrets-Prüfung");
        assert_eq!(step(checks::REF_WATCH), "Branches");
        assert_eq!(step("merge target"), "Übernahme");
        assert_eq!(step("a step of a later version"), "a step of a later version");
    }
}
