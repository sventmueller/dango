//! The app's own words for what Claude Code's overlays name only in English: the rows of `/status`, the files of
//! `/memory`, the wording of a permission rule and the values of its settings. Whatever is not here shows as the CLI
//! says it.

use serde_json::Value;
use splat_i18n::{t, tf};

/// The title of a section or the name of a row of `/status`.
pub(super) fn status_name(name: &str) -> &str {
    match name {
        "Session" => t("Sitzung"),
        "Environment" => t("Umgebung"),
        "Account" => t("Konto"),
        "Session ID" => t("Sitzungs-ID"),
        "Session name" => t("Name"),
        "Session kind" => t("Art der Sitzung"),
        "Peer address" => t("Adresse für andere Sitzungen"),
        "cwd" => t("Ordner"),
        "Model" => t("Modell"),
        "MCP servers" => t("MCP-Server"),
        "Setting sources" => t("Einstellungsquellen"),
        "Auto mode server" => t("Server für den Auto-Modus"),
        "Login method" => t("Anmeldung"),
        "Email" => t("Adresse"),
        other => other,
    }
}

/// The value of the row `name` of `/status`.
pub(super) fn status_value(name: &str, value: &str) -> String {
    match (name, value) {
        ("Session kind", "interactive") => t("Interaktiv").to_string(),
        (_, "Enabled") => t("Eingeschaltet").to_string(),
        (_, "Disabled") => t("Ausgeschaltet").to_string(),
        ("Setting sources", list) => list.split(", ").map(settings_name).collect::<Vec<_>>().join(", "),
        ("MCP servers", counts) => mcp_counts(counts).unwrap_or_else(|| counts.to_string()),
        _ => value.to_string(),
    }
}

/// The name of a settings file as the CLI's rows give it.
fn settings_name(name: &str) -> &str {
    match name {
        "User settings" => t("Alle meine Projekte"),
        "Project settings" | "Shared project settings" => t("Projekt"),
        "Local settings" | "Project local settings" => t("Nur dieses Projekt, nur für mich"),
        other => other,
    }
}

/// `1 pending, 1 failed · /mcp` with the states in the user's words; none when it reads otherwise.
fn mcp_counts(counts: &str) -> Option<String> {
    let states = counts.split(" · ").next()?;
    let parts: Option<Vec<String>> = states
        .split(", ")
        .map(|part| {
            let (count, state) = part.split_once(' ')?;
            let count: u32 = count.parse().ok()?;
            let state = match state {
                "connected" => t("Verbunden"),
                "pending" => t("Wartet"),
                "failed" => t("Fehlgeschlagen"),
                "needs auth" | "need auth" | "needs-auth" => t("Anmeldung nötig"),
                "disabled" => t("Ausgeschaltet"),
                _ => return None,
            };
            Some(format!("{state}: {count}"))
        })
        .collect();
    Some(parts?.join(" · "))
}

/// The label of an instruction file or memory folder of `/memory`.
pub(super) fn memory_label(label: &str) -> &str {
    match label {
        "User instructions" => t("Eigene Anweisungen"),
        "Project instructions" => t("Anweisungen des Projekts"),
        "Open auto-memory folder" => t("Gedächtnisordner öffnen"),
        other => other,
    }
}

/// Where an instruction file lives: its path without the CLI's words around it.
pub(super) fn memory_place(description: &str) -> &str {
    ["Saved in ", "Checked in at "]
        .into_iter()
        .find_map(|words| description.strip_prefix(words))
        .unwrap_or(description)
}

/// What a permission rule matches, from the CLI's words before the command or tool and that itself.
pub(super) fn rule(prefix: &str, emphasis: &str) -> String {
    match prefix.trim() {
        "The Bash command" => tf("Der Befehl „{}“", &[emphasis]),
        "Any Bash command starting with" => tf("Jeder Befehl, der mit „{}“ beginnt", &[emphasis]),
        "Any use of the" => tf("Jede Verwendung von {}", &[emphasis]),
        _ => format!("{prefix}{emphasis}"),
    }
}

/// The value of the setting `key`.
pub(super) fn value(key: &str, value: &Value) -> String {
    match (key, value) {
        (_, Value::Bool(true)) => t("An").to_string(),
        (_, Value::Bool(false)) => t("Aus").to_string(),
        ("effortLevel", Value::String(level)) => crate::words::effort_name(level),
        ("permissions.defaultMode", Value::String(mode)) => crate::modes::claude_table()
            .into_iter()
            .find(|(id, _, _)| id == mode)
            .map_or_else(|| mode.clone(), |(_, label, _)| label.to_string()),
        (_, Value::String(text)) => text.clone(),
        (_, other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_the_cli_says_in_english_reads_in_the_apps_words_and_the_rest_as_it_came() {
        assert_eq!(status_name("cwd"), "Ordner");
        assert_eq!(status_name("Something new"), "Something new");
        assert_eq!(
            status_value("MCP servers", "1 pending, 12 failed · /mcp"),
            "Wartet: 1 · Fehlgeschlagen: 12"
        );
        assert_eq!(status_value("MCP servers", "none yet"), "none yet");
        assert_eq!(
            status_value("Setting sources", "User settings, Managed settings"),
            "Alle meine Projekte, Managed settings"
        );
        assert_eq!(memory_place("Saved in ~/.claude/CLAUDE.md"), "~/.claude/CLAUDE.md");
        assert_eq!(rule("The Bash command ", "git status"), "Der Befehl „git status“");
        assert_eq!(rule("Whatever ", "x"), "Whatever x");
        assert_eq!(value("permissions.defaultMode", &json!("bypassPermissions")), "Umgehen");
        assert_eq!(value("effortLevel", &json!("high")), "Hoch");
        assert_eq!(value("autoMemoryEnabled", &json!(true)), "An");
        assert_eq!(value("cleanupPeriodDays", &json!(30)), "30");
    }
}
