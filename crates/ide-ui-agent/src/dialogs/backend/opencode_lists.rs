//! OpenCode's lists in the overlays' model: skills, plugins, saved permissions and credentials. Credentials arrive
//! without their secrets (R42), and nothing here asks for them.

use std::path::Path;

use ide_opencode::{Credential, CredentialKind, PluginSource, PluginState, SavedPermission};
use serde_json::json;
use splat_i18n::{t, tf};

use crate::dialogs::model::{Account, Behavior, PermissionRule, Plugin, Plugins, Skill};

/// The project id OpenCode gives a folder outside a repository, whose saved permissions hold everywhere.
const GLOBAL_PROJECT: &str = "global";

pub(super) fn skill(skill: ide_opencode::Skill) -> Skill {
    Skill {
        handles: json!({"id": skill.id}),
        shown: skill.name.clone(),
        name: skill.name,
        description: skill.description.unwrap_or_default(),
        source: skill.path.display().to_string(),
        tokens: None,
        enabled: true,
    }
}

/// The installed plugins; OpenCode has no marketplaces.
pub(super) fn plugins(listed: &[ide_opencode::Plugin]) -> Plugins {
    Plugins {
        installed: listed.iter().map(plugin).collect(),
        ..Plugins::default()
    }
}

/// A plugin as `/plugins` lists it: a package's id is the target updating takes, and its state is the description.
pub(super) fn plugin(plugin: &ide_opencode::Plugin) -> Plugin {
    let own = || plugin.id.clone();
    let (id, name, from, version) = match &plugin.source {
        PluginSource::Package { target, version, .. } => {
            (target.clone(), target.clone(), t("Paket").to_string(), version.clone())
        }
        PluginSource::Local { path } => {
            let name = Path::new(path)
                .file_name()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
            (path.clone(), name, t("Lokal").to_string(), None)
        }
        PluginSource::Builtin => {
            let id = own().unwrap_or_else(|| "builtin".to_string());
            (id.clone(), id, t("Eingebaut").to_string(), None)
        }
        PluginSource::Sdk => {
            let id = own().unwrap_or_else(|| "sdk".to_string());
            (id.clone(), id, "SDK".to_string(), None)
        }
        PluginSource::Other(kind) => {
            let id = own().unwrap_or_else(|| kind.clone());
            (id.clone(), id, kind.clone(), None)
        }
    };
    let mut said: Vec<String> = Vec::new();
    if let PluginState::Failed(why) = &plugin.state {
        said.push(if why.is_empty() {
            t("Fehlgeschlagen").to_string()
        } else {
            tf("Fehler: {}", &[why])
        });
    }
    if let PluginSource::Package { outdated, updating, .. } = &plugin.source {
        if *updating {
            said.push(t("Wird aktualisiert …").to_string());
        } else if *outdated {
            said.push(t("Eine neuere Version ist da.").to_string());
        }
    }
    Plugin {
        id,
        name,
        marketplace: from,
        description: said.join(" · "),
        version,
        scope: None,
        enabled: plugin.state == PluginState::Active,
        installs: None,
        update_blocked: match plugin.source {
            PluginSource::Package { .. } => None,
            _ => Some(t("Nur Plugins aus einem Paket lassen sich aktualisieren.")),
        },
    }
}

/// A saved permission as an allowing rule; its id goes back to OpenCode when it is removed.
pub(super) fn rule(saved: SavedPermission) -> PermissionRule {
    let rule = if saved.resource.is_empty() {
        saved.action
    } else {
        format!("{}({})", saved.action, saved.resource)
    };
    let place = if saved.project.is_empty() || saved.project == GLOBAL_PROJECT {
        t("Alle meine Projekte")
    } else {
        t("Projekt")
    };
    PermissionRule {
        behavior: Behavior::Allow,
        rule,
        source: saved.id,
        place: place.to_string(),
        wording: None,
        editable: true,
    }
}

/// A provider as the user knows it: the integration and the name they gave the credential.
pub(super) fn shown(credential: &Credential) -> String {
    if credential.label.is_empty() {
        credential.integration.clone()
    } else {
        format!("{} ({})", credential.integration, credential.label)
    }
}

/// The active credential the session's model of `provider` signs in with, else the only active one.
pub(super) fn in_use<'a>(credentials: &'a [Credential], provider: Option<&str>) -> Option<&'a Credential> {
    let mut active = credentials.iter().filter(|c| c.active);
    if let Some(found) = provider.and_then(|p| active.clone().find(|c| c.integration == p)) {
        return Some(found);
    }
    let only = active.next();
    active.next().is_none().then_some(only).flatten()
}

/// Who is signed in: the active providers, the one in use first, and how that one signs in.
pub(super) fn account(credentials: &[Credential], provider: Option<&str>) -> Account {
    let used = in_use(credentials, provider);
    let mut active: Vec<&Credential> = credentials.iter().filter(|c| c.active).collect();
    if let Some(used) = used {
        active.sort_by_key(|c| c.id != used.id);
    }
    let method = match used.or_else(|| active.first().copied()).map(|c| &c.kind) {
        Some(CredentialKind::Key) => t("API-Schlüssel"),
        Some(CredentialKind::OAuth) => t("Anmeldung"),
        Some(CredentialKind::External) => t("Externe Anmeldung"),
        None => t("Nicht angemeldet"),
    };
    Account {
        signed_in: !active.is_empty(),
        method: method.to_string(),
        name: (!active.is_empty()).then(|| active.iter().map(|c| shown(c)).collect::<Vec<_>>().join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn credential(integration: &str, label: &str, active: bool, kind: CredentialKind) -> Credential {
        Credential {
            id: format!("cred_{integration}_{label}"),
            integration: integration.into(),
            label: label.into(),
            active,
            kind,
        }
    }

    fn saved(action: &str, resource: &str, project: &str) -> SavedPermission {
        SavedPermission {
            id: "per_1".into(),
            action: action.into(),
            resource: resource.into(),
            project: project.into(),
            created: None,
        }
    }

    fn package(outdated: bool, updating: bool, state: PluginState) -> ide_opencode::Plugin {
        ide_opencode::Plugin {
            id: Some("plg_1".into()),
            source: PluginSource::Package {
                target: "opencode-wakatime".into(),
                version: Some("1.2.0".into()),
                outdated,
                updating,
            },
            state,
        }
    }

    #[test]
    fn a_saved_permission_is_an_allowing_rule_its_removal_names_by_id() {
        let project = rule(saved("shell", "git status *", "prj_abc"));
        assert_eq!(project.behavior, Behavior::Allow);
        assert_eq!(project.rule, "shell(git status *)");
        assert_eq!(project.source, "per_1");
        assert_eq!(project.place, t("Projekt"));
        assert!(project.editable && project.wording.is_none());
        let everywhere = rule(saved("webfetch", "", GLOBAL_PROJECT));
        assert_eq!(everywhere.rule, "webfetch");
        assert_eq!(everywhere.place, t("Alle meine Projekte"));
        assert_eq!(rule(saved("edit", "*", "")).place, t("Alle meine Projekte"));
    }

    #[test]
    fn a_package_plugin_is_updated_by_its_target_and_tells_a_newer_version() {
        let row = plugin(&package(true, false, PluginState::Active));
        assert_eq!(
            (row.id.as_str(), row.name.as_str()),
            ("opencode-wakatime", "opencode-wakatime")
        );
        assert_eq!(row.marketplace, t("Paket"));
        assert_eq!(row.version.as_deref(), Some("1.2.0"));
        assert_eq!(row.description, t("Eine neuere Version ist da."));
        assert!(row.enabled);
        assert_eq!(row.scope, None, "OpenCode does not say where it is configured");
        let current = plugin(&package(false, false, PluginState::Active));
        assert!(current.description.is_empty());
        let updating = plugin(&package(true, true, PluginState::Active));
        assert_eq!(updating.description, t("Wird aktualisiert …"));
    }

    #[test]
    fn a_failed_plugin_is_off_with_its_error() {
        let failed = plugin(&package(false, false, PluginState::Failed("no module".into())));
        assert!(!failed.enabled);
        assert_eq!(failed.description, tf("Fehler: {}", &["no module"]));
        let silent = plugin(&ide_opencode::Plugin {
            id: None,
            source: PluginSource::Local {
                path: "/p/.opencode/plugin/notify.ts".into(),
            },
            state: PluginState::Failed(String::new()),
        });
        assert_eq!(silent.name, "notify.ts");
        assert_eq!(silent.id, "/p/.opencode/plugin/notify.ts");
        assert_eq!(silent.marketplace, t("Lokal"));
        assert_eq!(silent.description, t("Fehlgeschlagen"));
    }

    #[test]
    fn plugins_without_a_package_are_named_by_their_id_or_kind() {
        let builtin = plugin(&ide_opencode::Plugin {
            id: Some("copilot-auth".into()),
            source: PluginSource::Builtin,
            state: PluginState::Active,
        });
        assert_eq!(
            (builtin.name.as_str(), builtin.marketplace.as_str()),
            ("copilot-auth", t("Eingebaut"))
        );
        let other = plugin(&ide_opencode::Plugin {
            id: None,
            source: PluginSource::Other("remote".into()),
            state: PluginState::Active,
        });
        assert_eq!((other.id.as_str(), other.marketplace.as_str()), ("remote", "remote"));
        let listed = plugins(&[package(false, false, PluginState::Active)]);
        assert_eq!(listed.installed.len(), 1);
        assert!(listed.available.is_empty() && listed.marketplaces.is_empty());
    }

    #[test]
    fn a_skill_is_on_and_keeps_its_id() {
        let row = skill(ide_opencode::Skill {
            id: "skl_1".into(),
            name: "review".into(),
            description: Some("Reviews a diff.".into()),
            path: PathBuf::from("/p/.opencode/skill/review/SKILL.md"),
        });
        assert_eq!((row.name.as_str(), row.shown.as_str()), ("review", "review"));
        assert_eq!(row.source, "/p/.opencode/skill/review/SKILL.md");
        assert_eq!(row.description, "Reviews a diff.");
        assert!(row.enabled);
        assert_eq!(row.handles, json!({"id": "skl_1"}));
    }

    #[test]
    fn the_account_names_the_active_providers_with_the_one_in_use_first() {
        let credentials = [
            credential("openai", "", true, CredentialKind::Key),
            credential("anthropic", "Work", true, CredentialKind::OAuth),
            credential("google", "Old", false, CredentialKind::Key),
        ];
        let account = account(&credentials, Some("anthropic"));
        assert!(account.signed_in);
        assert_eq!(account.method, t("Anmeldung"));
        assert_eq!(account.name.as_deref(), Some("anthropic (Work), openai"));
        assert_eq!(
            in_use(&credentials, Some("anthropic")).map(|c| c.id.as_str()),
            Some("cred_anthropic_Work")
        );
    }

    #[test]
    fn signing_out_takes_the_only_active_credential_and_never_guesses_between_several() {
        let one = [
            credential("openai", "", true, CredentialKind::External),
            credential("google", "", false, CredentialKind::Key),
        ];
        assert_eq!(
            in_use(&one, Some("ollama")).map(|c| c.id.as_str()),
            Some("cred_openai_")
        );
        assert_eq!(account(&one, None).method, t("Externe Anmeldung"));
        let two = [
            credential("openai", "", true, CredentialKind::Key),
            credential("anthropic", "", true, CredentialKind::Key),
        ];
        assert_eq!(in_use(&two, None), None);
        assert_eq!(in_use(&two, Some("google")), None);
        assert_eq!(account(&two, None).method, t("API-Schlüssel"));
    }

    #[test]
    fn without_an_active_credential_nobody_is_signed_in() {
        let account = account(&[credential("google", "", false, CredentialKind::Key)], None);
        assert!(!account.signed_in);
        assert_eq!(account.method, t("Nicht angemeldet"));
        assert_eq!(account.name, None);
        assert_eq!(in_use(&[], Some("google")), None);
    }
}
