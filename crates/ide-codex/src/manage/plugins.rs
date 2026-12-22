//! What the plugin and marketplace calls take and answer.

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::CodexError;
use crate::session::SessionError;

/// The plugins of the marketplaces a project folder sees.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginList {
    /// The marketplaces with their plugins.
    pub marketplaces: Vec<Marketplace>,
    /// The marketplaces that could not be read.
    #[serde(default, rename = "marketplaceLoadErrors")]
    pub load_errors: Vec<MarketplaceLoadError>,
    /// The ids of the plugins OpenAI features.
    #[serde(default, rename = "featuredPluginIds")]
    pub featured: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marketplace {
    /// Its name, which installing from a remote marketplace names.
    pub name: String,
    /// Where it lies, for a local one; installing names it.
    pub path: Option<PathBuf>,
    pub display_name: Option<String>,
    pub plugins: Vec<Plugin>,
}

impl<'de> Deserialize<'de> for Marketplace {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Marketplace, D::Error> {
        #[derive(Deserialize)]
        struct Interface {
            #[serde(default, rename = "displayName")]
            display_name: Option<String>,
        }
        #[derive(Deserialize)]
        struct Wire {
            name: String,
            #[serde(default)]
            path: Option<PathBuf>,
            #[serde(default)]
            interface: Option<Interface>,
            plugins: Vec<Plugin>,
        }
        let wire = Wire::deserialize(deserializer)?;
        Ok(Marketplace {
            name: wire.name,
            path: wire.path,
            display_name: wire.interface.and_then(|i| i.display_name),
            plugins: wire.plugins,
        })
    }
}

/// Why a marketplace could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceLoadError {
    /// The marketplace's file.
    pub marketplace_path: PathBuf,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    /// Its id, which uninstalling names.
    pub id: String,
    /// Its name in the marketplace, which installing names.
    pub name: String,
    pub display_name: Option<String>,
    /// What it does, in short.
    pub description: Option<String>,
    /// The version the marketplace offers.
    pub version: Option<String>,
    /// The version installed.
    pub local_version: Option<String>,
    pub enabled: bool,
    pub installed: bool,
    pub source: PluginSource,
    /// `NOT_AVAILABLE`, `AVAILABLE` or `INSTALLED_BY_DEFAULT`.
    pub install_policy: String,
    /// `ON_INSTALL` or `ON_USE`: when its apps ask for a sign-in.
    pub auth_policy: String,
    /// `AVAILABLE`, or `DISABLED_BY_ADMIN`.
    pub availability: String,
    /// Why it cannot be used, such as `plan_not_eligible`.
    pub disabled_reason: Option<String>,
}

impl<'de> Deserialize<'de> for Plugin {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Plugin, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Interface {
            #[serde(default)]
            display_name: Option<String>,
            #[serde(default)]
            short_description: Option<String>,
            #[serde(default)]
            long_description: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Wire {
            id: String,
            name: String,
            #[serde(default)]
            interface: Option<Interface>,
            #[serde(default)]
            version: Option<String>,
            #[serde(default)]
            local_version: Option<String>,
            enabled: bool,
            installed: bool,
            source: PluginSource,
            #[serde(default)]
            install_policy: String,
            #[serde(default)]
            auth_policy: String,
            #[serde(default)]
            availability: Option<String>,
            #[serde(default)]
            disabled_reason: Option<String>,
        }
        let wire = Wire::deserialize(deserializer)?;
        let (display_name, description) = match wire.interface {
            Some(i) => (i.display_name, i.short_description.or(i.long_description)),
            None => (None, None),
        };
        Ok(Plugin {
            id: wire.id,
            name: wire.name,
            display_name,
            description,
            version: wire.version,
            local_version: wire.local_version,
            enabled: wire.enabled,
            installed: wire.installed,
            source: wire.source,
            install_policy: wire.install_policy,
            auth_policy: wire.auth_policy,
            availability: wire.availability.unwrap_or_else(|| "AVAILABLE".into()),
            disabled_reason: wire.disabled_reason,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PluginSource {
    Local {
        path: PathBuf,
    },
    #[serde(rename_all = "camelCase")]
    Git {
        url: String,
        /// The folder in it.
        #[serde(default)]
        path: Option<String>,
        /// The branch or tag.
        #[serde(default)]
        ref_name: Option<String>,
        #[serde(default)]
        sha: Option<String>,
    },
    Npm {
        package: String,
        /// The version or range.
        #[serde(default)]
        version: Option<String>,
        /// The registry, if not npm's own.
        #[serde(default)]
        registry: Option<String>,
    },
    /// OpenAI's plugin service.
    Remote,
    /// A source this crate does not know yet.
    #[serde(other)]
    Other,
}

/// One plugin with what it brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginDetail {
    pub plugin: Plugin,
    pub marketplace_name: String,
    /// Its marketplace's file, for a local one.
    pub marketplace_path: Option<PathBuf>,
    /// What it does, at length.
    pub description: Option<String>,
    pub skills: Vec<PluginSkill>,
    pub apps: Vec<AppSummary>,
    pub hooks: Vec<PluginHook>,
    pub mcp_servers: Vec<String>,
}

impl<'de> Deserialize<'de> for PluginDetail {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<PluginDetail, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Wire {
            summary: Plugin,
            marketplace_name: String,
            #[serde(default)]
            marketplace_path: Option<PathBuf>,
            #[serde(default)]
            description: Option<String>,
            #[serde(default)]
            skills: Vec<PluginSkill>,
            #[serde(default)]
            apps: Vec<AppSummary>,
            #[serde(default)]
            hooks: Vec<PluginHook>,
            #[serde(default)]
            mcp_servers: Vec<String>,
        }
        let wire = Wire::deserialize(deserializer)?;
        Ok(PluginDetail {
            plugin: wire.summary,
            marketplace_name: wire.marketplace_name,
            marketplace_path: wire.marketplace_path,
            description: wire.description,
            skills: wire.skills,
            apps: wire.apps,
            hooks: wire.hooks,
            mcp_servers: wire.mcp_servers,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PluginSkill {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginHook {
    pub key: String,
    /// The event it runs on, such as `preToolUse`.
    #[serde(rename = "eventName")]
    pub event: String,
}

/// An app (connector) a plugin needs.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSummary {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// The page that connects it.
    #[serde(default)]
    pub install_url: Option<String>,
}

/// The marketplace a plugin is installed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginOrigin {
    /// A local marketplace, by its file.
    Path(PathBuf),
    /// A remote marketplace, by its name.
    Remote(String),
}

impl PluginOrigin {
    /// The parameters that name `plugin` in this marketplace.
    pub(crate) fn params(&self, plugin: &str) -> Value {
        match self {
            PluginOrigin::Path(path) => json!({"pluginName": plugin, "marketplacePath": path.to_string_lossy()}),
            PluginOrigin::Remote(name) => json!({"pluginName": plugin, "remoteMarketplaceName": name}),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInstalled {
    /// The apps the user still has to connect.
    #[serde(default)]
    pub apps_needing_auth: Vec<AppSummary>,
    /// `ON_INSTALL` or `ON_USE`.
    #[serde(default)]
    pub auth_policy: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceAdded {
    pub marketplace_name: String,
    /// Where Codex keeps it.
    pub installed_root: PathBuf,
    /// Whether it was there before.
    #[serde(default)]
    pub already_added: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceRemoved {
    pub marketplace_name: String,
    /// Where Codex kept it.
    #[serde(default)]
    pub installed_root: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceUpgraded {
    /// The marketplaces it looked at.
    #[serde(default, rename = "selectedMarketplaces")]
    pub selected: Vec<String>,
    /// The folders it updated.
    #[serde(default)]
    pub upgraded_roots: Vec<PathBuf>,
    #[serde(default)]
    pub errors: Vec<MarketplaceError>,
}

/// Why one marketplace could not be fetched.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceError {
    pub marketplace_name: String,
    pub message: String,
}

pub(crate) fn plugin_detail(result: Value) -> Result<PluginDetail, SessionError> {
    let plugin = ide_agent_core::json::read::<crate::protocol::PluginRead>(&result)
        .plugin
        .ok_or_else(|| SessionError::Own(CodexError::Malformed("plugin/read has no plugin".into())))?;
    crate::session::typed(plugin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_read_with_their_source_and_the_interface_flattened() {
        let list: PluginList = crate::session::typed(json!({"marketplaces": [{"name": "openai", "path": "/m.json",
            "interface": {"displayName": "OpenAI"}, "plugins": [{"id": "docs@openai", "name": "docs",
            "enabled": true, "installed": false, "authPolicy": "ON_USE", "installPolicy": "AVAILABLE",
            "source": {"type": "git", "url": "https://example.test/docs.git", "refName": "main"},
            "interface": {"shortDescription": "Docs", "capabilities": [], "screenshots": [], "screenshotUrls": []}},
            {"id": "x@openai", "name": "x", "enabled": false, "installed": false, "authPolicy": "ON_USE",
            "installPolicy": "AVAILABLE", "source": {"type": "future"}}]}],
            "marketplaceLoadErrors": [{"marketplacePath": "/bad.json", "message": "broken"}]}))
        .unwrap();
        let market = &list.marketplaces[0];
        assert_eq!(market.display_name.as_deref(), Some("OpenAI"));
        assert_eq!(market.plugins[0].description.as_deref(), Some("Docs"));
        assert_eq!(market.plugins[0].availability, "AVAILABLE");
        assert!(matches!(&market.plugins[0].source, PluginSource::Git { ref_name: Some(r), .. } if r == "main"));
        assert_eq!(market.plugins[1].source, PluginSource::Other);
        assert_eq!(list.load_errors[0].message, "broken");
        assert_eq!(
            PluginOrigin::Remote("openai".into()).params("docs"),
            json!({"pluginName": "docs", "remoteMarketplaceName": "openai"})
        );
    }
}
