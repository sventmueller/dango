//! The plugins, as `GET /api/plugin` lists them for the agent's `/plugins`.

use serde_json::Value;

use super::{items, text};
use crate::session::SessionError;

/// Where a plugin comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginSource {
    /// It comes with OpenCode.
    Builtin,
    /// A package, which `Session::update_plugins` can update.
    Package {
        /// The package as the configuration names it, which updating takes.
        target: String,
        /// The installed version, when known.
        version: Option<String>,
        /// Whether a newer version is there, as the last check found.
        outdated: bool,
        /// Whether an update runs.
        updating: bool,
    },
    /// A file or folder of the user's.
    Local {
        /// Where it is.
        path: String,
    },
    /// Registered by a program through OpenCode's SDK.
    Sdk,
    /// A source this build does not know, by its `type`.
    Other(String),
}

/// Whether a plugin runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginState {
    /// It is loaded.
    Active,
    /// Loading it failed, for this reason.
    Failed(String),
}

/// A plugin as `GET /api/plugin` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    /// OpenCode's id of it, once it is loaded.
    pub id: Option<String>,
    /// Where it comes from.
    pub source: PluginSource,
    /// Whether it runs.
    pub state: PluginState,
}

impl Plugin {
    fn from_json(value: &Value) -> Option<Plugin> {
        let source = value.get("source")?;
        let state = value.get("state")?;
        let flag = |name: &str| source.get(name).and_then(Value::as_bool).unwrap_or(false);
        Some(Plugin {
            id: text(value, "id"),
            source: match source.get("type")?.as_str()? {
                "builtin" => PluginSource::Builtin,
                "package" => PluginSource::Package {
                    target: text(source, "target")?,
                    version: text(source, "version"),
                    outdated: flag("outdated"),
                    updating: flag("updating"),
                },
                "local" => PluginSource::Local {
                    path: text(source, "path")?,
                },
                "sdk" => PluginSource::Sdk,
                other => PluginSource::Other(other.to_string()),
            },
            state: match state.get("status")?.as_str()? {
                "active" => PluginState::Active,
                _ => PluginState::Failed(text(state, "error").unwrap_or_default()),
            },
        })
    }

    /// The package updating names, for a plugin from a package.
    pub fn target(&self) -> Option<&str> {
        match &self.source {
            PluginSource::Package { target, .. } => Some(target),
            _ => None,
        }
    }
}

pub(crate) fn plugins(result: Value) -> Result<Vec<Plugin>, SessionError> {
    items(&result, "plugin.list", Plugin::from_json)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn plugins_tell_their_source_and_state() {
        let read = plugins(json!({"location": {"directory": "/w"}, "data": [
            {"id": "plg_1", "source": {"type": "builtin"}, "features": {"server": true}, "state": {"status": "active"}},
            {"id": "plg_2", "source": {"type": "package", "target": "opencode-wakatime", "version": "1.2.0",
             "outdated": true}, "features": {}, "state": {"status": "active"}},
            {"source": {"type": "local", "path": "/w/.opencode/plugin/x.ts"}, "features": {},
             "state": {"status": "failed", "error": "SyntaxError", "ref": "x"}},
            {"source": {"type": "sdk"}, "features": {}, "state": {"status": "active"}},
            {"source": {"type": "remote"}, "features": {}, "state": {"status": "active"}}]}))
        .unwrap();
        assert_eq!(read[0].source, PluginSource::Builtin);
        assert_eq!(
            read[1].source,
            PluginSource::Package {
                target: "opencode-wakatime".into(),
                version: Some("1.2.0".into()),
                outdated: true,
                updating: false
            }
        );
        assert_eq!(read[1].target(), Some("opencode-wakatime"));
        assert_eq!(read[2].id, None);
        assert_eq!(read[2].state, PluginState::Failed("SyntaxError".into()));
        assert_eq!(read[2].target(), None);
        assert_eq!(read[3].source, PluginSource::Sdk);
        assert_eq!(read[4].source, PluginSource::Other("remote".into()));
        assert!(plugins(json!({})).is_err());
    }
}
