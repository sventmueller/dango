//! The permission modes a session offers, as the Mac's mode pill, the server and the iPhone list them (E397).

use ide_thread::Capabilities;
use splat_i18n::t;

/// The tab's name for Plan+, which the CLI does not know (E196).
pub const PLAN_PLUS: &str = "planPlus";

/// A mode the pill offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    /// What picking it sends to the session, or Plan+.
    pub id: String,
    pub label: String,
    /// The SF Symbol of the pill's entry.
    pub symbol: Option<&'static str>,
    /// The group of the pill's menu it stands in.
    pub section: u8,
    /// The session runs in it.
    pub checked: bool,
    /// Whether it can be picked now.
    pub enabled: bool,
}

/// Claude's modes as the composer names them, with their symbols.
pub fn claude_table() -> [(&'static str, &'static str, &'static str); 6] {
    [
        ("default", t("Manuell"), "hand.raised"),
        ("acceptEdits", t("Änderungen annehmen"), "pencil.and.outline"),
        ("plan", t("Plan"), "list.bullet.clipboard"),
        (PLAN_PLUS, t("Plan+"), "list.bullet.clipboard.fill"),
        ("auto", t("Auto"), "wand.and.stars"),
        ("bypassPermissions", t("Umgehen"), "exclamationmark.shield"),
    ]
}

/// Claude's modes with `current` checked; Plan+ only with `plan_plus`, as only a tab can run it.
pub fn claude(current: &str, plan_plus: bool) -> Vec<Mode> {
    claude_table()
        .into_iter()
        .filter(|(id, _, _)| plan_plus || *id != PLAN_PLUS)
        .map(|(id, label, symbol)| Mode {
            id: id.to_owned(),
            label: label.to_owned(),
            symbol: Some(symbol),
            section: 0,
            checked: id == current,
            enabled: true,
        })
        .collect()
}

/// The modes an ACP agent, Codex or OpenCode with the id `agent` reports in `caps`, named in the app's words where it
/// has them.
pub fn reported(agent: &str, caps: &Capabilities) -> Vec<Mode> {
    caps.modes
        .iter()
        .map(|mode| Mode {
            id: mode.id.clone(),
            label: crate::words::mode(agent, &mode.id).map_or_else(|| mode.name.clone(), |(name, _)| name.to_owned()),
            symbol: None,
            section: 0,
            checked: caps.mode.as_ref() == Some(&mode.id),
            enabled: true,
        })
        .collect()
}

/// Whether `modes` offers `id` to be picked now.
pub fn offers(modes: &[Mode], id: &str) -> bool {
    modes.iter().any(|mode| mode.id == id && mode.enabled)
}

#[cfg(test)]
mod tests {
    use ide_thread::Mode as Reported;

    use super::*;

    #[test]
    fn claude_offers_plan_plus_only_where_a_tab_runs_it() {
        let tab = claude("bypassPermissions", true);
        assert_eq!(tab.len(), 6);
        assert!(offers(&tab, PLAN_PLUS));
        assert_eq!(tab.iter().filter(|m| m.checked).count(), 1);
        assert!(
            tab.iter()
                .find(|m| m.checked)
                .is_some_and(|m| m.id == "bypassPermissions")
        );
        let server = claude("default", false);
        assert_eq!(server.len(), 5);
        assert!(!offers(&server, PLAN_PLUS) && offers(&server, "auto"));
    }

    #[test]
    fn reported_modes_keep_the_agents_ids_and_take_the_apps_names() {
        let mode = |id: &str| Reported {
            id: id.into(),
            name: id.to_uppercase(),
            description: None,
        };
        let caps = Capabilities {
            modes: vec![mode("read-only"), mode("agent-full-access"), mode("future")],
            mode: Some("agent-full-access".into()),
            ..Capabilities::default()
        };
        let modes = reported("codex-acp", &caps);
        assert_eq!(modes[0].label, t("Nur lesen"));
        assert_eq!(modes[2].label, "FUTURE");
        assert!(modes[1].checked && !modes[0].checked);
        assert!(offers(&modes, "future") && !offers(&modes, "agent"));
    }
}
