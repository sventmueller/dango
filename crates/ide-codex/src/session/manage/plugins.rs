//! The plugin and marketplace calls of a session.

use serde_json::json;

use crate::manage::{
    self, MarketplaceAdded, MarketplaceRemoved, MarketplaceUpgraded, PluginDetail, PluginInstalled, PluginList,
    PluginOrigin,
};
use crate::protocol::method;
use crate::session::{Reply, Session, reply};

impl Session {
    /// The plugins of the marketplaces the project folder sees.
    pub fn plugins(&self) -> Reply<PluginList> {
        let params = json!({"cwds": [self.shared.launch.folder().to_string_lossy()]});
        self.shared.call(method::PLUGIN_LIST, params, None, reply::typed)
    }

    /// The plugin `name` of the marketplace `origin`, with what it brings.
    pub fn plugin_read(&self, name: &str, origin: &PluginOrigin) -> Reply<PluginDetail> {
        self.shared
            .call(method::PLUGIN_READ, origin.params(name), None, manage::plugin_detail)
    }

    /// Installs the plugin `name` of the marketplace `origin`.
    pub fn plugin_install(&self, name: &str, origin: &PluginOrigin) -> Reply<PluginInstalled> {
        self.shared
            .call(method::PLUGIN_INSTALL, origin.params(name), None, reply::typed)
    }

    /// Removes the installed plugin `id`.
    pub fn plugin_uninstall(&self, id: &str) -> Reply<()> {
        self.shared
            .call(method::PLUGIN_UNINSTALL, json!({"pluginId": id}), None, reply::unit)
    }

    /// Adds the marketplace at `source`, a git URL, `owner/repo` or a folder, at the branch or tag `ref_name`.
    pub fn marketplace_add(&self, source: &str, ref_name: Option<&str>) -> Reply<MarketplaceAdded> {
        let mut params = json!({"source": source});
        if let Some(name) = ref_name {
            params["refName"] = json!(name);
        }
        self.shared.call(method::MARKETPLACE_ADD, params, None, reply::typed)
    }

    /// Removes the marketplace `name`.
    pub fn marketplace_remove(&self, name: &str) -> Reply<MarketplaceRemoved> {
        let params = json!({"marketplaceName": name});
        self.shared.call(method::MARKETPLACE_REMOVE, params, None, reply::typed)
    }

    /// Fetches the marketplace `name` anew, or every one with `None`.
    pub fn marketplace_upgrade(&self, name: Option<&str>) -> Reply<MarketplaceUpgraded> {
        let params = match name {
            Some(name) => json!({"marketplaceName": name}),
            None => json!({}),
        };
        self.shared
            .call(method::MARKETPLACE_UPGRADE, params, None, reply::typed)
    }
}
