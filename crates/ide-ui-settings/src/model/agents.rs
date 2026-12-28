//! Which agents new tabs offer by the user's choices, and what the registry window says about an entry.

use std::collections::BTreeMap;

use ide_acp::install::{Plan, Refusal, Source};
use ide_acp::register::Entry;
use splat_i18n::{t, tf};

/// The user's `choices` of offered agents once `id` is offered or not as `on` says; what is the default anyway leaves no
/// entry, so that a later version can change it.
pub fn offering(mut choices: BTreeMap<String, bool>, id: &str, on: bool, default: bool) -> BTreeMap<String, bool> {
    if on == default {
        choices.remove(id);
    } else {
        choices.insert(id.to_string(), on);
    }
    choices
}

/// What `entry` offers, given the version installed of it if any, and whether it can be installed.
pub fn offer(entry: &Entry, installed: Option<&str>) -> (String, bool) {
    if let Some(version) = installed {
        return (tf("Installiert: Version {}", &[version]), false);
    }
    match Plan::of_entry(entry) {
        Ok(plan) => {
            let how = match plan.source {
                Source::Archive { sha256: Some(_), .. } => t("Archiv mit Prüfsumme"),
                Source::Archive { sha256: None, .. } => t("Archiv ohne Prüfsumme"),
                Source::Npm { .. } => t("npm-Paket"),
                Source::Uv { .. } => t("Python-Paket über uv"),
            };
            (tf("Version {} · {}", &[&plan.version, how]), true)
        }
        Err(Refusal::Unversioned(package)) => (tf("{} nennt keine feste Version", &[&package]), false),
        Err(Refusal::Nothing { unknown }) => (tf("Nicht für diesen Mac ({})", &[&unknown.join(", ")]), false),
    }
}

#[cfg(test)]
mod tests {
    use ide_acp::register::{self, Distribution};

    use super::*;

    #[test]
    fn only_a_choice_against_the_default_is_kept() {
        let off = offering(BTreeMap::new(), "gemini", false, true);
        assert_eq!(off, BTreeMap::from([("gemini".to_string(), false)]));
        assert!(offering(off, "gemini", true, true).is_empty());
    }

    fn binary(sha256: Option<&str>) -> Distribution {
        Distribution::Binary {
            archive: "https://example.invalid/a.tar.gz".into(),
            cmd: "./agent".into(),
            args: Vec::new(),
            env: Vec::new(),
            sha256: sha256.map(str::to_string),
        }
    }

    fn entry(distributions: Vec<Distribution>, unknown: &[&str]) -> Entry {
        Entry {
            id: "agent".into(),
            name: "Agent".into(),
            version: "1.2.0".into(),
            distributions,
            unknown: unknown.iter().map(|u| u.to_string()).collect(),
            ..Entry::default()
        }
    }

    #[test]
    fn an_installed_agent_is_not_offered_again() {
        let offered = offer(&entry(vec![binary(Some("ab"))], &[]), Some("1.1.0"));
        assert_eq!(offered, ("Installiert: Version 1.1.0".to_string(), false));
    }

    #[test]
    fn the_offer_says_whether_the_archive_is_checked() {
        assert_eq!(
            offer(&entry(vec![binary(Some("ab"))], &[]), None),
            ("Version 1.2.0 · Archiv mit Prüfsumme".to_string(), true)
        );
        assert_eq!(
            offer(&entry(vec![binary(None)], &[]), None).0,
            "Version 1.2.0 · Archiv ohne Prüfsumme"
        );
    }

    fn parsed(distribution: &str) -> Entry {
        let json = format!(r#"{{"agents":[{{"id":"a","name":"A","version":"9.9.9","distribution":{distribution}}}]}}"#);
        register::Register::parse(&json).unwrap().entries.remove(0)
    }

    #[test]
    fn a_package_is_offered_at_its_own_version() {
        assert_eq!(
            offer(&parsed(r#"{"npx":{"package":"@scope/agent@1.2.3"}}"#), None),
            ("Version 1.2.3 · npm-Paket".to_string(), true)
        );
        assert_eq!(
            offer(&parsed(r#"{"uvx":{"package":"agent@0.10.1"}}"#), None),
            ("Version 0.10.1 · Python-Paket über uv".to_string(), true)
        );
    }

    #[test]
    fn a_package_without_a_fixed_version_is_not_offered() {
        for spec in ["agent@latest", "agent", "agent@^1.2.0"] {
            let entry = parsed(&format!(r#"{{"npx":{{"package":"{spec}"}}}}"#));
            assert_eq!(
                offer(&entry, None),
                ("agent nennt keine feste Version".to_string(), false),
                "{spec}"
            );
        }
    }

    #[test]
    fn every_unknown_way_is_named() {
        let (text, installable) = offer(&parsed(r#"{"docker":{},"winget":{}}"#), None);
        assert!(!installable);
        assert_eq!(text, "Nicht für diesen Mac (docker, winget)");
    }

    #[test]
    fn an_installed_version_wins_over_a_refusal() {
        let offered = offer(&entry(Vec::new(), &["windows"]), Some("0.1.0"));
        assert_eq!(offered, ("Installiert: Version 0.1.0".to_string(), false));
    }

    #[test]
    fn an_agent_without_a_way_onto_this_mac_names_the_ways_it_has() {
        let (text, installable) = offer(&entry(Vec::new(), &["windows"]), None);
        assert!(!installable);
        assert_eq!(text, "Nicht für diesen Mac (windows)");
    }

    #[test]
    fn the_offer_names_the_distribution_the_plan_installs() {
        let mut unversioned_first = parsed(r#"{"npx":{"package":"agent"}}"#);
        unversioned_first.distributions.push(binary(Some("ab")));
        assert_eq!(
            offer(&unversioned_first, None),
            ("Version 9.9.9 · Archiv mit Prüfsumme".to_string(), true)
        );
    }
}
