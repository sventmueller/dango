use super::*;

fn account(kind: Kind, harness: Harness) -> Account {
    Account {
        id: "k".into(),
        name: "Work".into(),
        kind,
        harness,
    }
}

#[test]
fn a_folder_with_a_quote_stays_one_word_for_the_shell() {
    assert_eq!(quoted("/a b/c"), "'/a b/c'");
    assert_eq!(quoted("/it's"), r"'/it'\''s'");
}

#[test]
fn an_api_key_account_says_it_bills_by_token() {
    let agents = ide_ui_agent::State::default();
    assert_eq!(
        usage_line(&agents, &account(Kind::ApiKey, Harness::Claude)),
        t("API-Schlüssel, Abrechnung nach Tokens")
    );
    assert_eq!(
        usage_line(&agents, &account(Kind::Login, Harness::Codex)),
        t("Verbrauch wird gelesen …")
    );
}

#[test]
fn an_entry_names_its_agent_and_account() {
    let codex = account(Kind::Login, Harness::Codex);
    assert_eq!(represent(&codex), "codex:k");
    assert_eq!(split("codex:k"), Some((Harness::Codex, "k".to_string())));
    assert_eq!(split("claude:own"), Some((Harness::Claude, "own".to_string())));
    assert_eq!(split("gemini:k"), None);
    assert_eq!(split("own"), None);
}

fn named(id: &str, name: &str, kind: Kind, harness: Harness) -> Account {
    Account {
        id: id.into(),
        name: name.into(),
        kind,
        harness,
    }
}

#[test]
fn codex_is_listed_once_installed_or_with_accounts_of_its_own() {
    assert_eq!(listed(false, || 1), vec![Harness::Claude]);
    assert_eq!(listed(false, || 2), vec![Harness::Claude, Harness::Codex]);
    let counted = std::cell::Cell::new(false);
    let installed = listed(true, || {
        counted.set(true);
        1
    });
    assert_eq!(installed, vec![Harness::Claude, Harness::Codex]);
    assert!(!counted.get(), "an installed Codex needs no count of its accounts");
}

#[test]
fn each_account_has_an_entry_and_the_active_one_is_checked() {
    let agents = ide_ui_agent::State::default();
    let all = [
        named("own", "Mine", Kind::Login, Harness::Claude),
        named("k", "Key", Kind::ApiKey, Harness::Claude),
    ];
    let rows = rows(&agents, &all, &all[1]);
    let shown: Vec<(&str, &str, bool, &str)> = rows
        .iter()
        .map(|row| {
            (
                row.title.as_str(),
                row.subtitle.as_str(),
                row.on,
                row.represented.as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        vec![
            ("Mine", t("Verbrauch wird gelesen …"), false, "claude:own"),
            ("Key", t("API-Schlüssel, Abrechnung nach Tokens"), true, "claude:k"),
        ]
    );
}

#[test]
fn only_the_accounts_besides_the_own_one_can_be_removed() {
    let all = [
        named("own", "Mine", Kind::Login, Harness::Codex),
        named("a1", "Work", Kind::Login, Harness::Codex),
    ];
    let ids: Vec<&str> = removable(&all).iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, vec!["a1"]);
    assert!(removable(&all[..1]).is_empty());
}

#[test]
fn the_tooltip_names_each_agents_active_account() {
    let agents = ide_ui_agent::State::default();
    let active = [
        named("own", "Mine", Kind::Login, Harness::Claude),
        named("k", "Key", Kind::ApiKey, Harness::Codex),
    ];
    assert_eq!(
        summary(&agents, &active),
        format!(
            "Claude: Mine – {}\nCodex: Key – {}",
            t("Verbrauch wird gelesen …"),
            t("API-Schlüssel, Abrechnung nach Tokens")
        )
    );
    assert_eq!(summary(&agents, &[]), String::new());
}

#[test]
fn the_account_item_goes_after_the_activity_or_at_the_end_and_out_again() {
    let ids = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
    let activity = crate::window::toolbar::ACTIVITY;
    assert_eq!(change(true, &ids(&["a", activity, "b"])), Some(Change::Insert(2)));
    assert_eq!(change(true, &ids(&["a", "b"])), Some(Change::Insert(2)));
    assert_eq!(change(true, &ids(&["a", ACCOUNT])), None, "already there");
    assert_eq!(change(false, &ids(&["a", ACCOUNT, "b"])), Some(Change::Remove(1)));
    assert_eq!(change(false, &ids(&["a", "b"])), None);
}

#[test]
fn a_typed_name_counts_only_when_confirmed_and_not_blank() {
    assert_eq!(entered(true, "  Work "), Some("Work".to_string()));
    assert_eq!(entered(false, "Work"), None);
    assert_eq!(entered(true, "   "), None);
}

#[test]
fn the_login_runs_the_agent_with_the_accounts_folder() {
    assert_eq!(
        login_line(Harness::Claude, Path::new("/x/a b")),
        "CLAUDE_CONFIG_DIR='/x/a b' claude auth login --claudeai"
    );
    assert_eq!(
        login_line(Harness::Codex, Path::new("/x/c")),
        "CODEX_HOME='/x/c' codex login"
    );
}

#[test]
fn a_key_account_needs_a_key_and_is_named_for_it_when_unnamed() {
    assert_eq!(key_account_name(true, "Work".into(), "sk-1"), Some("Work".to_string()));
    assert_eq!(
        key_account_name(true, "  ".into(), "sk-1"),
        Some(t("API-Schlüssel").to_string())
    );
    assert_eq!(key_account_name(true, "Work".into(), "  "), None);
    assert_eq!(key_account_name(false, "Work".into(), "sk-1"), None);
}

#[test]
fn each_agent_has_its_own_words_for_adding_an_account() {
    assert_ne!(add_login_title(Harness::Claude), add_login_title(Harness::Codex));
    assert_ne!(login_name_title(Harness::Claude), login_name_title(Harness::Codex));
    assert_ne!(key_note(Harness::Claude), key_note(Harness::Codex));
    assert_eq!(harness_named("claude"), Some(Harness::Claude));
    assert_eq!(harness_named("codex"), Some(Harness::Codex));
    assert_eq!(harness_named("gemini"), None);
}
