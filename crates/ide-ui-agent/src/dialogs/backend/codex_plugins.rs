//! `/plugins` for Codex over its app-server: the plugins of the marketplaces the project folder sees, installed for
//! every project of the user, which is the only place Codex installs to, and the marketplaces added, fetched anew and
//! removed through Codex's own calls.

use ide_codex::{PluginInstalled, PluginList, PluginOrigin, Session};
use ide_core::explain::Explained;
use splat_i18n::{t, tf};

use super::Done;
use super::codex_map::failed;
use crate::dialogs::model::{
    Blocked, MarketChange, Marketplace, Plugin, PluginCaps, PluginChange, PluginStep, Plugins, Scope,
};

fn user_only() -> Blocked {
    Some(t("Codex installiert Plugins nur für alle deine Projekte."))
}

fn no_toggle() -> Blocked {
    Some(t("Codex schaltet Plugins nur in seiner config.toml."))
}

pub(super) fn caps() -> PluginCaps {
    PluginCaps {
        scopes: vec![
            (Scope::User, None),
            (Scope::Project, user_only()),
            (Scope::Local, user_only()),
        ],
        install: None,
        toggle: no_toggle(),
        update: Some(t("Neue Versionen holt „Aktualisieren“ beim Marktplatz.")),
        remove: None,
        markets: None,
    }
}

/// The plugins of `list`: those installed, those the marketplaces offer for installing, and the marketplaces.
pub(super) fn read(list: &PluginList) -> Plugins {
    let mut plugins = Plugins::default();
    for market in &list.marketplaces {
        let shown_market = market.display_name.clone().unwrap_or_else(|| market.name.clone());
        for plugin in &market.plugins {
            let read = Plugin {
                id: plugin.id.clone(),
                name: plugin.display_name.clone().unwrap_or_else(|| plugin.name.clone()),
                marketplace: shown_market.clone(),
                description: plugin.description.clone().unwrap_or_default(),
                version: plugin.local_version.clone().or_else(|| plugin.version.clone()),
                scope: plugin.installed.then_some(Scope::User),
                enabled: plugin.enabled,
                installs: None,
                update_blocked: None,
            };
            if plugin.installed {
                plugins.installed.push(read);
            } else if plugin.availability == "AVAILABLE" && plugin.install_policy != "NOT_AVAILABLE" {
                plugins.available.push(read);
            }
        }
        plugins.marketplaces.push(Marketplace {
            name: market.name.clone(),
            source: market
                .path
                .as_ref()
                .map_or(shown_market, |path| path.display().to_string()),
        });
    }
    plugins
}

/// The name installing takes for the plugin `id` and the marketplace it comes from.
fn origin(list: &PluginList, id: &str) -> Option<(String, PluginOrigin)> {
    list.marketplaces.iter().find_map(|market| {
        let plugin = market.plugins.iter().find(|plugin| plugin.id == id)?;
        let origin = match &market.path {
            Some(path) => PluginOrigin::Path(path.clone()),
            None => PluginOrigin::Remote(market.name.clone()),
        };
        Some((plugin.name.clone(), origin))
    })
}

pub(super) fn plugins(session: &Session, done: Done<Plugins>) {
    session
        .plugins()
        .then(move |list| done(list.map(|list| read(&list)).map_err(|e| failed(&e))));
}

pub(super) fn install(session: &Session, id: &str, scope: Scope, done: Done<PluginStep>) {
    if let (Scope::Local | Scope::Project, Some(why)) = (scope, user_only()) {
        return done(Err(Explained(why.to_string())));
    }
    let (installer, id) = (session.clone(), id.to_string());
    session.plugins().then(move |list| {
        let list = match list {
            Ok(list) => list,
            Err(error) => return done(Err(failed(&error))),
        };
        let Some((name, origin)) = origin(&list, &id) else {
            return done(Err(Explained(tf("Codex kennt das Plugin „{}“ nicht.", &[&id]))));
        };
        installer
            .plugin_install(&name, &origin)
            .then(move |installed| done(installed.map(|i| installed_step(&i)).map_err(|e| failed(&e))));
    });
}

/// How an installation ended: done, or done with the apps that still need a sign-in named.
fn installed_step(installed: &PluginInstalled) -> PluginStep {
    if installed.apps_needing_auth.is_empty() {
        return PluginStep::Done;
    }
    let names: Vec<&str> = installed
        .apps_needing_auth
        .iter()
        .map(|app| {
            if app.name.is_empty() {
                app.id.as_str()
            } else {
                app.name.as_str()
            }
        })
        .collect();
    PluginStep::Note(tf(
        "Installiert. Diese Apps brauchen noch eine Anmeldung: {}",
        &[&names.join(", ")],
    ))
}

pub(super) fn change(session: &Session, id: &str, change: PluginChange, done: Done<()>) {
    match change {
        PluginChange::Uninstall => session
            .plugin_uninstall(id)
            .then(move |result| done(result.map_err(|e| failed(&e)))),
        PluginChange::Enable | PluginChange::Disable => {
            done(Err(Explained(no_toggle().unwrap_or_default().to_string())));
        }
    }
}

pub(super) fn market(session: &Session, name: &str, change: MarketChange, done: Done<()>) {
    match change {
        MarketChange::Add => session
            .marketplace_add(name, None)
            .then(move |result| done(result.map(|_| ()).map_err(|e| failed(&e)))),
        MarketChange::Remove => session
            .marketplace_remove(name)
            .then(move |result| done(result.map(|_| ()).map_err(|e| failed(&e)))),
        MarketChange::Update => session.marketplace_upgrade(Some(name)).then(move |result| {
            done(match result {
                Ok(upgraded) if upgraded.errors.is_empty() => Ok(()),
                Ok(upgraded) => Err(Explained(
                    upgraded
                        .errors
                        .iter()
                        .map(|e| format!("{}: {}", e.marketplace_name, e.message))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )),
                Err(error) => Err(failed(&error)),
            });
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

    fn list() -> PluginList {
        serde_json::from_value(json!({"marketplaces": [
            {"name": "local", "path": "/m/marketplace.json", "interface": {"displayName": "Mine"}, "plugins": [
                {"id": "docs@local", "name": "docs", "enabled": true, "installed": true, "authPolicy": "ON_USE",
                 "installPolicy": "AVAILABLE", "localVersion": "1.2.0", "version": "1.3.0",
                 "source": {"type": "local", "path": "/m/docs"},
                 "interface": {"displayName": "Docs", "shortDescription": "Reads docs"}},
                {"id": "lint@local", "name": "lint", "enabled": false, "installed": false, "authPolicy": "ON_USE",
                 "installPolicy": "AVAILABLE", "source": {"type": "local", "path": "/m/lint"}},
                {"id": "paid@local", "name": "paid", "enabled": false, "installed": false, "authPolicy": "ON_USE",
                 "installPolicy": "NOT_AVAILABLE", "source": {"type": "local", "path": "/m/paid"}}]},
            {"name": "openai", "plugins": [
                {"id": "gh@openai", "name": "gh", "enabled": false, "installed": false, "authPolicy": "ON_USE",
                 "installPolicy": "AVAILABLE", "availability": "DISABLED_BY_ADMIN", "source": {"type": "remote"}},
                {"id": "web@openai", "name": "web", "enabled": false, "installed": false, "authPolicy": "ON_USE",
                 "installPolicy": "AVAILABLE", "source": {"type": "remote"}}]}]}))
        .expect("a plugin list")
    }

    #[test]
    fn installed_plugins_are_the_users_and_only_installable_ones_are_offered() {
        let plugins = read(&list());
        assert_eq!(plugins.installed.len(), 1);
        let docs = &plugins.installed[0];
        assert_eq!(
            (docs.id.as_str(), docs.name.as_str(), docs.marketplace.as_str()),
            ("docs@local", "Docs", "Mine")
        );
        assert_eq!(docs.version.as_deref(), Some("1.2.0"), "the installed version");
        assert_eq!(docs.scope, Some(Scope::User));
        assert_eq!(docs.description, "Reads docs");
        let offered: Vec<&str> = plugins.available.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(offered, ["lint@local", "web@openai"]);
        assert!(plugins.available.iter().all(|p| p.scope.is_none()));
        assert_eq!(
            plugins.marketplaces,
            [
                Marketplace {
                    name: "local".into(),
                    source: "/m/marketplace.json".into()
                },
                Marketplace {
                    name: "openai".into(),
                    source: "openai".into()
                },
            ]
        );
    }

    #[test]
    fn installing_names_the_plugin_by_its_marketplace_file_or_remote_name() {
        let list = list();
        assert_eq!(
            origin(&list, "lint@local"),
            Some(("lint".into(), PluginOrigin::Path(PathBuf::from("/m/marketplace.json"))))
        );
        assert_eq!(
            origin(&list, "web@openai"),
            Some(("web".into(), PluginOrigin::Remote("openai".into())))
        );
        assert_eq!(origin(&list, "nothing@here"), None);
    }

    #[test]
    fn plugins_install_for_every_project_only_and_switch_only_in_the_config_file() {
        let caps = caps();
        assert_eq!(
            caps.scopes[0],
            (Scope::User, None),
            "the place offered first is allowed"
        );
        assert!(caps.scopes[1..].iter().all(|(_, why)| *why == user_only()));
        assert_eq!(caps.toggle, no_toggle());
        assert!(caps.update.is_some());
        assert_eq!((caps.install, caps.remove, caps.markets), (None, None, None));
    }

    #[test]
    fn an_installation_names_the_apps_that_still_need_a_sign_in() {
        let none: PluginInstalled =
            serde_json::from_value(json!({"appsNeedingAuth": [], "authPolicy": "ON_USE"})).expect("an answer");
        assert_eq!(installed_step(&none), PluginStep::Done);
        let some: PluginInstalled = serde_json::from_value(json!({"authPolicy": "ON_INSTALL", "appsNeedingAuth": [
            {"id": "gmail", "name": "Gmail"}, {"id": "drive", "name": ""}]}))
        .expect("an answer");
        assert_eq!(
            installed_step(&some),
            PluginStep::Note(tf(
                "Installiert. Diese Apps brauchen noch eine Anmeldung: {}",
                &["Gmail, drive"]
            ))
        );
    }
}
