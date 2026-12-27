//! What the Agents tab says about the app's tools and the agents outside the app that may use them.

use ide_mcp::harness::{Harness, Registered, Standing, Step};
use splat_i18n::{t, tf};

/// The line under an agent outside the app, and whether it says that something failed. `standing` is how the agent
/// was found last, none before the first look, and `wanted` whether it is to have the tools.
pub fn standing_text(harness: Harness, wanted: bool, standing: Option<&Standing>) -> (String, bool) {
    let registered = match standing {
        None => return (t("Wird gesucht …").to_owned(), false),
        Some(Standing::NotInstalled) if wanted => {
            let text = t("Nicht installiert, wird nach der Installation eingerichtet");
            return (text.to_owned(), false);
        }
        Some(Standing::NotInstalled) => return (t("Nicht installiert").to_owned(), false),
        Some(Standing::Failed(why)) if why.is_empty() => {
            return (tf("{} hat nicht wie erwartet geantwortet", &[harness.name()]), true);
        }
        Some(Standing::Failed(why)) => return (tf("Einrichtung fehlgeschlagen: {}", &[why]), true),
        Some(Standing::Has(registered)) => *registered,
    };
    let text = match (harness.step(wanted, registered), registered) {
        (Step::Add, _) => t("Wird eingerichtet …").to_owned(),
        (Step::Remove, _) => t("Eintrag wird entfernt …").to_owned(),
        (Step::Leave, Registered::No) => t("Nicht eingerichtet").to_owned(),
        (Step::Leave, Registered::Ours) => t("Eingerichtet").to_owned(),
        (Step::Leave, Registered::Elsewhere) => {
            tf("Von einer anderen Version von {} eingerichtet", &[ide_product::NAME])
        }
        (Step::Leave, Registered::Other) => tf(
            "Dort heißt schon ein anderer Eintrag „{}“, er bleibt unverändert",
            &[ide_mcp::SERVER],
        ),
    };
    (text, false)
}

/// Whether anyone gets the tools, so that choosing among them does something.
pub fn anyone_served(in_app: bool, outside: &[String]) -> bool {
    in_app || outside.iter().any(|id| Harness::of_id(id).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(harness: Harness, wanted: bool, registered: Registered) -> String {
        let (text, failed) = standing_text(harness, wanted, Some(&Standing::Has(registered)));
        assert!(!failed);
        text
    }

    #[test]
    fn a_switch_just_turned_reads_as_under_way_until_the_agent_was_told() {
        assert_eq!(has(Harness::Codex, true, Registered::No), "Wird eingerichtet …");
        assert_eq!(has(Harness::Codex, true, Registered::Ours), "Eingerichtet");
        assert_eq!(has(Harness::Codex, false, Registered::Ours), "Eintrag wird entfernt …");
        assert_eq!(has(Harness::Codex, false, Registered::No), "Nicht eingerichtet");
    }

    #[test]
    fn an_entry_that_stays_says_why() {
        assert_eq!(
            has(Harness::OpenCode, false, Registered::Ours),
            "Eintrag wird entfernt …"
        );
        for wanted in [true, false] {
            assert!(has(Harness::Claude, wanted, Registered::Other).contains(ide_mcp::SERVER));
            assert!(has(Harness::Claude, wanted, Registered::Elsewhere).contains(ide_product::NAME));
        }
    }

    #[test]
    fn only_a_failure_reads_as_one() {
        let failed = |why: &str| standing_text(Harness::Claude, true, Some(&Standing::Failed(why.into())));
        assert_eq!(failed("no"), ("Einrichtung fehlgeschlagen: no".to_owned(), true));
        assert!(failed("").0.starts_with("Claude Code"));
        assert!(!standing_text(Harness::Claude, true, None).1);
        assert!(!standing_text(Harness::Claude, true, Some(&Standing::NotInstalled)).1);
    }

    #[test]
    fn the_choice_among_the_tools_counts_while_anyone_has_them() {
        assert!(anyone_served(true, &[]));
        assert!(anyone_served(false, &["codex".to_owned()]));
        assert!(!anyone_served(false, &[]));
        assert!(!anyone_served(false, &["later".to_owned()]));
    }
}
