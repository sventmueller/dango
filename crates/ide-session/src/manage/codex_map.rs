//! What the Codex backend reads from the app-server's answers, in the overlays' neutral model: hooks, permission
//! profiles, goals, token usage, memories, apps and experimental features, and what a failure says to the user.

use ide_codex::{HookHandler, MemoryStatus, PermissionProfile, SessionError, UsageSummary};
use ide_core::explain::Explained;
use serde_json::Value;
use splat_i18n::{t, tf};

use super::model::{
    App, AutoMemory, Blocked, Feature, Features, Goal, GoalStatus, Hook, Hooks, ReviewTarget, Setting, StatusSection,
};

/// Why something the installed Codex does not know is greyed.
pub(super) fn too_old() -> &'static str {
    t("Diese Codex-Version kann das nicht.")
}

/// `error` in the user's words; a method or field the server does not know reads as a Codex too old for it.
pub(super) fn failed(error: &SessionError) -> Explained {
    if error.is_unsupported() {
        Explained(too_old().to_string())
    } else {
        Explained::of(error)
    }
}

/// Why experimental features cannot be switched on the shared server, whose switches hold for every client.
pub(super) fn shared_features() -> Blocked {
    Some(t("Remote Control teilt den Codex-Server; ändere das in config.toml."))
}

/// The hooks of every folder Codex reported, grouped by event, with its warnings and unreadable files as notes.
pub(super) fn hooks(folders: Vec<ide_codex::Hooks>) -> Hooks {
    let mut hooks = Vec::new();
    let mut notes = Vec::new();
    for folder in folders {
        hooks.extend(folder.hooks.into_iter().map(hook));
        notes.extend(folder.warnings);
        notes.extend(
            folder
                .errors
                .into_iter()
                .map(|error| format!("{}: {}", error.path, error.message)),
        );
    }
    hooks.sort_by(|a, b| a.event.cmp(&b.event));
    Hooks {
        hooks,
        events: Vec::new(),
        notes,
    }
}

fn hook(hook: ide_codex::Hook) -> Hook {
    let (kind, text) = match hook.handler {
        HookHandler::Command { command, .. } => ("command", command),
        HookHandler::McpTool { server, tool } => ("mcpTool", format!("{server} · {tool}")),
        HookHandler::Prompt => ("prompt", String::new()),
        HookHandler::Agent => ("agent", String::new()),
        HookHandler::Other => ("other", String::new()),
    };
    let enabled = if hook.enabled {
        t("Eingeschaltet")
    } else {
        t("Ausgeschaltet")
    };
    let place = [
        hook.source_path.display().to_string(),
        trust(&hook.trust_status).to_string(),
        enabled.to_string(),
    ]
    .join(" · ");
    Hook {
        event: hook.event,
        matcher: hook.matcher.unwrap_or_default(),
        kind: kind.to_string(),
        text,
        place,
        source: hook.source,
        definition: None,
    }
}

/// How Codex trusts a hook, in the user's words.
fn trust(status: &str) -> &str {
    match status {
        "managed" => t("Verwaltet"),
        "untrusted" => t("Nicht vertraut"),
        "trusted" => t("Vertraut"),
        "modified" => t("Seit der Freigabe geändert"),
        other => other,
    }
}

/// The read-only row of `/config` that names the permission profiles Codex lets be chosen; none without one.
pub(super) fn profiles(profiles: &[PermissionProfile]) -> Option<Setting> {
    let allowed: Vec<&str> = profiles.iter().filter(|p| p.allowed).map(|p| p.id.as_str()).collect();
    if allowed.is_empty() {
        return None;
    }
    Some(Setting {
        key: "permissions".to_string(),
        label: t("Rechteprofile").to_string(),
        value: allowed.join(", "),
        source: t("Wählbar in der config.toml").to_string(),
        choices: Vec::new(),
        current: String::new(),
    })
}

pub(super) fn goal(goal: ide_codex::Goal) -> Goal {
    Goal {
        objective: goal.objective,
        status: match goal.status {
            ide_codex::GoalStatus::Active | ide_codex::GoalStatus::Other => GoalStatus::Active,
            ide_codex::GoalStatus::Paused => GoalStatus::Paused,
            ide_codex::GoalStatus::Blocked => GoalStatus::Blocked,
            ide_codex::GoalStatus::UsageLimited => GoalStatus::UsageLimited,
            ide_codex::GoalStatus::BudgetLimited => GoalStatus::BudgetLimited,
            ide_codex::GoalStatus::Complete => GoalStatus::Complete,
        },
        token_budget: goal.token_budget,
        tokens_used: goal.tokens_used,
        seconds_used: goal.time_used_seconds,
    }
}

/// The goal of a `thread/goal/get` answer; none while the thread has none.
pub(super) fn goal_of(result: &Value) -> Result<Option<Goal>, Explained> {
    match result.get("goal") {
        None | Some(Value::Null) => Ok(None),
        Some(read) => serde_json::from_value::<ide_codex::Goal>(read.clone())
            .map(|read| Some(goal(read)))
            .map_err(|error| Explained(tf("Unerwartete Antwort: {}", &[&error.to_string()]))),
    }
}

pub(super) fn goal_status(status: GoalStatus) -> ide_codex::GoalStatus {
    match status {
        GoalStatus::Active => ide_codex::GoalStatus::Active,
        GoalStatus::Paused => ide_codex::GoalStatus::Paused,
        GoalStatus::Blocked => ide_codex::GoalStatus::Blocked,
        GoalStatus::UsageLimited => ide_codex::GoalStatus::UsageLimited,
        GoalStatus::BudgetLimited => ide_codex::GoalStatus::BudgetLimited,
        GoalStatus::Complete => ide_codex::GoalStatus::Complete,
    }
}

pub(super) fn review_target(target: ReviewTarget) -> ide_codex::ReviewTarget {
    match target {
        ReviewTarget::Uncommitted => ide_codex::ReviewTarget::Uncommitted,
        ReviewTarget::BaseBranch(branch) => ide_codex::ReviewTarget::BaseBranch(branch),
        ReviewTarget::Commit { sha, title } => ide_codex::ReviewTarget::Commit { sha, title },
        ReviewTarget::Custom(instructions) => ide_codex::ReviewTarget::Custom(instructions),
    }
}

/// The section of `/status` with the account's token usage; none when Codex knows none of it.
pub(super) fn usage(summary: &UsageSummary) -> Option<StatusSection> {
    let days = |n: u64| tf("{} Tage", &[&n.to_string()]);
    let rows: Vec<(Option<String>, String)> = [
        (t("Tokens insgesamt"), summary.lifetime_tokens.map(crate::words::tokens)),
        (
            t("Meiste Tokens an einem Tag"),
            summary.peak_daily_tokens.map(crate::words::tokens),
        ),
        (t("Tage in Folge"), summary.current_streak_days.map(days)),
        (t("Längste Serie"), summary.longest_streak_days.map(days)),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((Some(name.to_string()), value?)))
    .collect();
    (!rows.is_empty()).then(|| StatusSection {
        title: t("Verbrauch").to_string(),
        rows,
    })
}

/// Automatic memory as `memory/status` answered; a Codex that does not know it shows it greyed.
pub(super) fn auto_memory(status: Result<MemoryStatus, SessionError>) -> Result<Option<AutoMemory>, Explained> {
    match status {
        // Codex reports no memory mode to read back, so memories that are ready stand for it being on.
        Ok(status) => Ok(Some(AutoMemory {
            on: status.ready,
            blocked: None,
            status: Some(if status.ready {
                tf(
                    "Aus {} Unterhaltungen gelernt.",
                    &[&status.consolidated_threads.to_string()],
                )
            } else {
                t("Noch nicht bereit. Codex lernt erst nach einigen Unterhaltungen.").to_string()
            }),
            reset: None,
        })),
        Err(error) if error.is_unsupported() => Ok(Some(AutoMemory {
            on: false,
            blocked: Some(too_old()),
            status: None,
            reset: Some(too_old()),
        })),
        Err(error) => Err(failed(&error)),
    }
}

pub(super) fn apps(apps: Vec<ide_codex::App>) -> Vec<App> {
    apps.into_iter()
        .map(|app| App {
            name: app.name,
            description: app.description.unwrap_or_default(),
            reachable: app.is_accessible,
            enabled: app.is_enabled,
        })
        .collect()
}

/// Where a skill comes from, for people.
pub(super) fn skill_source(scope: String) -> String {
    match scope.as_str() {
        "user" => t("Alle meine Projekte").to_string(),
        "repo" => t("Projekt").to_string(),
        "system" => t("Eingebaut").to_string(),
        "admin" => t("Von der Organisation").to_string(),
        _ => scope,
    }
}

/// How far along a feature is, in the user's words.
fn stage(stage: String) -> String {
    match stage.as_str() {
        "underDevelopment" => t("In Entwicklung").to_string(),
        "stable" => t("Stabil").to_string(),
        "beta" => "Beta".to_string(),
        "experimental" => t("Experimentell").to_string(),
        _ => stage,
    }
}

/// The features `/experimental` lists; on the shared server their switches are greyed, elsewhere a switch holds
/// until the server ends with the session.
pub(super) fn features(features: Vec<ide_codex::ExperimentalFeature>, shared: bool) -> Features {
    let blocked = if shared { shared_features() } else { None };
    Features {
        features: features
            .into_iter()
            .filter(|feature| feature.stage != "removed")
            .map(|feature| Feature {
                shown: feature.display_name.unwrap_or_else(|| feature.name.clone()),
                description: feature.description.or(feature.announcement).unwrap_or_default(),
                name: feature.name,
                stage: stage(feature.stage),
                enabled: feature.enabled,
                blocked,
            })
            .collect(),
        session_only: !shared,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ide_codex::wire::RpcError;
    use serde_json::json;

    use super::*;

    fn codex_hook(event: &str, handler: HookHandler, trust: &str, enabled: bool) -> ide_codex::Hook {
        ide_codex::Hook {
            key: format!("{event}-key"),
            event: event.into(),
            matcher: Some("Bash".into()),
            handler,
            source_path: PathBuf::from("/w/.codex/hooks.json"),
            source: "project".into(),
            trust_status: trust.into(),
            enabled,
            is_managed: false,
            plugin_id: None,
            timeout_sec: 30,
        }
    }

    fn unsupported() -> SessionError {
        SessionError::Own(ide_codex::CodexError::Server(RpcError::new(
            RpcError::METHOD_NOT_FOUND,
            "method not found",
        )))
    }

    #[test]
    fn hooks_are_grouped_by_event_with_their_place_trust_and_state_and_the_problems_as_notes() {
        let folder = ide_codex::Hooks {
            cwd: PathBuf::from("/w"),
            hooks: vec![
                codex_hook(
                    "preToolUse",
                    HookHandler::Command {
                        command: "./check.sh".into(),
                        background: false,
                    },
                    "untrusted",
                    true,
                ),
                codex_hook(
                    "postToolUse",
                    HookHandler::McpTool {
                        server: "docs".into(),
                        tool: "lint".into(),
                    },
                    "modified",
                    false,
                ),
            ],
            warnings: vec!["duplicate key".into()],
            errors: vec![ide_codex::HookError {
                path: "/w/bad.json".into(),
                message: "broken".into(),
            }],
        };
        let hooks = hooks(vec![folder]);
        assert_eq!(hooks.hooks.len(), 2);
        assert_eq!(hooks.hooks[0].event, "postToolUse", "sorted by event");
        assert_eq!(hooks.hooks[0].kind, "mcpTool");
        assert_eq!(hooks.hooks[0].text, "docs · lint");
        assert_eq!(
            hooks.hooks[0].place,
            format!(
                "/w/.codex/hooks.json · {} · {}",
                t("Seit der Freigabe geändert"),
                t("Ausgeschaltet")
            )
        );
        let check = &hooks.hooks[1];
        assert_eq!((check.kind.as_str(), check.text.as_str()), ("command", "./check.sh"));
        assert_eq!(check.matcher, "Bash");
        assert_eq!(check.source, "project");
        assert!(check.place.contains(t("Nicht vertraut")) && check.place.contains(t("Eingeschaltet")));
        assert_eq!(check.definition, None, "Codex changes hooks only in its files");
        assert!(hooks.events.is_empty());
        assert_eq!(hooks.notes, ["duplicate key", "/w/bad.json: broken"]);
    }

    #[test]
    fn the_profiles_row_names_only_the_profiles_that_may_be_chosen_and_offers_no_choice() {
        let profile = |id: &str, allowed| PermissionProfile {
            id: id.into(),
            description: None,
            allowed,
        };
        let row = profiles(&[
            profile(":read-only", true),
            profile(":workspace", true),
            profile(":danger-full-access", false),
        ])
        .expect("a row");
        assert_eq!(row.value, ":read-only, :workspace");
        assert!(row.choices.is_empty(), "the profile is shown, not chosen");
        assert_eq!(profiles(&[profile(":workspace", false)]), None);
        assert_eq!(profiles(&[]), None);
    }

    #[test]
    fn a_goal_reads_with_its_budget_and_use_and_every_status_goes_back_as_it_came() {
        let read = goal_of(
            &json!({"goal": {"threadId": "t", "objective": "Ship", "status": "budgetLimited",
            "tokenBudget": 5000, "tokensUsed": 5, "timeUsedSeconds": 2, "createdAt": 1, "updatedAt": 2}}),
        )
        .expect("a goal")
        .expect("one is set");
        assert_eq!(
            read,
            Goal {
                objective: "Ship".into(),
                status: GoalStatus::BudgetLimited,
                token_budget: Some(5000),
                tokens_used: 5,
                seconds_used: 2,
            }
        );
        assert_eq!(goal_of(&json!({"goal": null})), Ok(None));
        assert_eq!(goal_of(&json!({})), Ok(None));
        assert!(goal_of(&json!({"goal": {"objective": 3}})).is_err());
        for status in [
            GoalStatus::Active,
            GoalStatus::Paused,
            GoalStatus::Blocked,
            GoalStatus::UsageLimited,
            GoalStatus::BudgetLimited,
            GoalStatus::Complete,
        ] {
            let wire = goal_status(status).wire().expect("a known status");
            let back = goal_of(&json!({"goal": {"threadId": "t", "objective": "x", "status": wire,
                "tokensUsed": 0, "timeUsedSeconds": 0, "createdAt": 1, "updatedAt": 1}}));
            assert_eq!(back.map(|g| g.map(|g| g.status)), Ok(Some(status)));
        }
    }

    #[test]
    fn usage_shows_what_codex_knows_and_no_section_without_anything() {
        let summary = UsageSummary {
            lifetime_tokens: Some(1_200_000),
            current_streak_days: Some(3),
            ..UsageSummary::default()
        };
        let section = usage(&summary).expect("a section");
        assert_eq!(section.title, t("Verbrauch"));
        assert_eq!(
            section.rows,
            [
                (Some(t("Tokens insgesamt").to_string()), crate::words::tokens(1_200_000)),
                (Some(t("Tage in Folge").to_string()), tf("{} Tage", &[&3.to_string()])),
            ]
        );
        assert_eq!(usage(&UsageSummary::default()), None);
    }

    #[test]
    fn memory_greys_out_on_a_codex_that_does_not_know_it() {
        let ready = auto_memory(Ok(MemoryStatus {
            consolidated_threads: 4,
            ready: true,
        }))
        .expect("an answer")
        .expect("automatic memory");
        assert!(ready.on);
        assert_eq!((ready.blocked, ready.reset), (None, None));
        let old = auto_memory(Err(unsupported())).expect("no failure").expect("greyed");
        assert_eq!((old.blocked, old.reset), (Some(too_old()), Some(too_old())));
        assert!(auto_memory(Err(SessionError::Timeout)).is_err());
    }

    #[test]
    fn an_unknown_method_reads_as_a_codex_too_old_and_other_errors_as_they_are() {
        assert_eq!(failed(&unsupported()).0, too_old());
        assert_ne!(failed(&SessionError::Timeout).0, too_old());
    }

    #[test]
    fn features_are_greyed_on_the_shared_server_and_hold_for_the_session_elsewhere() {
        let feature = |name: &str, stage: &str| ide_codex::ExperimentalFeature {
            name: name.into(),
            stage: stage.into(),
            display_name: None,
            description: None,
            announcement: Some("new".into()),
            enabled: true,
            default_enabled: false,
        };
        let own = features(vec![feature("a", "beta"), feature("gone", "removed")], false);
        assert!(own.session_only);
        assert_eq!(own.features.len(), 1, "removed features are left out");
        assert_eq!(
            (own.features[0].shown.as_str(), own.features[0].description.as_str()),
            ("a", "new")
        );
        assert_eq!(own.features[0].blocked, None);
        let shared = features(vec![feature("a", "beta")], true);
        assert!(!shared.session_only);
        assert_eq!(shared.features[0].blocked, shared_features());
    }

    #[test]
    fn apps_say_whether_the_account_reaches_them() {
        let app: ide_codex::App =
            serde_json::from_value(json!({"id": "gh", "name": "GitHub", "isAccessible": true})).expect("an app");
        assert_eq!(
            apps(vec![app]),
            [App {
                name: "GitHub".into(),
                description: String::new(),
                reachable: true,
                enabled: true,
            }]
        );
    }
}
