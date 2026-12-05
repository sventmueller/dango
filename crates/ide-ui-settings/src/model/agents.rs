//! What the Agents tab and the registry window say about an agent that does not start and about an entry of the
//! registry.

use ide_acp::install::{Plan, Refusal};
use ide_acp::register::{Distribution, Entry, Preset};
use splat_i18n::{t, tf};

/// What the tab says about `preset` when it does not start, and the title of its install button: Claude over ACP
/// as the fallback Claude's own program makes unnecessary (`claude`), an adapter whose agent's program is there
/// (`cli`), or nothing of it.
pub fn missing(preset: &Preset, cli: bool, claude: bool) -> (String, &'static str) {
    if claude {
        return (
            t("Nicht nötig, Claude läuft über sein eigenes Programm").to_string(),
            t("Installieren …"),
        );
    }
    match preset.cli.filter(|_| cli) {
        Some(program) => (
            tf("{} vorhanden, Adapter fehlt", &[program]),
            t("Adapter installieren …"),
        ),
        None => (t("Nicht vorhanden").to_string(), t("Installieren …")),
    }
}

/// What `entry` offers, given the version installed of it if any, and whether it can be installed.
pub fn offer(entry: &Entry, installed: Option<&str>) -> (String, bool) {
    if let Some(version) = installed {
        return (tf("Installiert: Version {}", &[version]), false);
    }
    match Plan::of_entry(entry) {
        Ok(plan) => {
            let how = match entry.distributions.first() {
                Some(Distribution::Binary { sha256: Some(_), .. }) => t("Archiv mit Prüfsumme"),
                Some(Distribution::Binary { sha256: None, .. }) => t("Archiv ohne Prüfsumme"),
                Some(Distribution::Npm(_)) => t("npm-Paket"),
                Some(Distribution::Uvx(_)) => t("Python-Paket über uv"),
                None => "",
            };
            (tf("Version {} · {}", &[&plan.version, how]), true)
        }
        Err(Refusal::Unversioned(package)) => (tf("{} nennt keine feste Version", &[&package]), false),
        Err(Refusal::Nothing { unknown }) => (tf("Nicht für diesen Mac ({})", &[&unknown.join(", ")]), false),
    }
}

#[cfg(test)]
mod tests {
    use ide_acp::register;

    use super::*;

    #[test]
    fn a_missing_adapter_and_the_claude_fallback_do_not_read_as_a_missing_agent() {
        let codex = register::preset("codex-acp").unwrap();
        let (state, button) = missing(codex, true, false);
        assert_eq!(state, "codex vorhanden, Adapter fehlt");
        assert_eq!(button, "Adapter installieren …");
        assert_eq!(missing(codex, false, false).0, "Nicht vorhanden");
        let fallback = register::preset("claude-acp").unwrap();
        assert!(missing(fallback, true, true).0.starts_with("Nicht nötig"));
        assert_eq!(
            missing(register::preset("gemini").unwrap(), true, false).0,
            "Nicht vorhanden"
        );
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

    #[test]
    fn an_agent_without_a_way_onto_this_mac_names_the_ways_it_has() {
        let (text, installable) = offer(&entry(Vec::new(), &["windows"]), None);
        assert!(!installable);
        assert_eq!(text, "Nicht für diesen Mac (windows)");
    }
}
