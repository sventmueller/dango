//! What the calls behind the agent's own commands answer: skills, plugins, saved permissions and generated text.

use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::Value;

use super::{malformed, text, time};
use crate::session::SessionError;

/// The items of a list answer's `data`, read by `read`; an answer without that list has another shape.
fn items<T>(result: &Value, what: &str, read: fn(&Value) -> Option<T>) -> Result<Vec<T>, SessionError> {
    let list = result
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(what))?;
    Ok(list.iter().filter_map(read).collect())
}

/// A skill as `GET /api/skill` lists it; its instructions stay on the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    /// OpenCode's id of it.
    pub id: String,
    /// The name the agent calls it by.
    pub name: String,
    /// When the agent uses it.
    pub description: Option<String>,
    /// Its file.
    pub path: PathBuf,
}

impl Skill {
    fn from_json(value: &Value) -> Option<Skill> {
        Some(Skill {
            id: text(value, "id")?,
            name: text(value, "name")?,
            description: text(value, "description").filter(|d| !d.is_empty()),
            path: PathBuf::from(text(value, "path").unwrap_or_default()),
        })
    }
}

pub(crate) fn skills(result: Value) -> Result<Vec<Skill>, SessionError> {
    items(&result, "skill.list", Skill::from_json)
}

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

/// A permission the user saved by allowing a request always, as `GET /api/permission/saved` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPermission {
    /// OpenCode's id of it, which removing takes.
    pub id: String,
    /// The kind of request it allows, such as `shell` or `edit`.
    pub action: String,
    /// The pattern of what it allows, such as `git status *`.
    pub resource: String,
    /// The project it holds for.
    pub project: String,
    /// When it was saved.
    pub created: Option<SystemTime>,
}

impl SavedPermission {
    fn from_json(value: &Value) -> Option<SavedPermission> {
        Some(SavedPermission {
            id: text(value, "id")?,
            action: text(value, "action")?,
            resource: text(value, "resource").unwrap_or_default(),
            project: text(value, "projectID").unwrap_or_default(),
            created: time(value.get("time"), "created"),
        })
    }
}

pub(crate) fn saved_permissions(result: Value) -> Result<Vec<SavedPermission>, SessionError> {
    items(&result, "permission.saved.list", SavedPermission::from_json)
}

/// The text of `session.generate`.
pub(crate) fn generated(result: Value) -> Result<String, SessionError> {
    result
        .pointer("/data/text")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| malformed("session.generate"))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use serde_json::json;

    use super::*;

    #[test]
    fn skills_keep_their_names_and_leave_their_instructions_out() {
        let read = skills(json!({"location": {"directory": "/w"}, "data": [
            {"id": "skl_1", "name": "review", "description": "Reviews a diff", "autoinvoke": true,
             "path": "/w/.opencode/skill/review/SKILL.md", "content": "# Review\nRead the diff."},
            {"id": "skl_2", "name": "bare", "description": "", "path": "/w/bare.md", "content": ""},
            {"name": "no id", "path": "/x", "content": ""}]}))
        .unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].description.as_deref(), Some("Reviews a diff"));
        assert_eq!(read[0].path, PathBuf::from("/w/.opencode/skill/review/SKILL.md"));
        assert_eq!(read[1].description, None);
        assert!(!format!("{read:?}").contains("Read the diff"));
        assert!(skills(json!({"data": {}})).is_err());
    }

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

    #[test]
    fn saved_permissions_and_generated_text_read_into_their_types() {
        let read = saved_permissions(json!({"data": [
            {"id": "psv_1", "projectID": "prj_1", "action": "shell", "resource": "git status *",
             "time": {"created": 1000, "updated": 2000}},
            {"id": "psv_2", "projectID": "prj_1", "resource": "*", "time": {"created": 0, "updated": 0}}]}))
        .unwrap();
        assert_eq!(read.len(), 1, "an entry without an action is left out");
        assert_eq!(
            (
                read[0].action.as_str(),
                read[0].resource.as_str(),
                read[0].project.as_str()
            ),
            ("shell", "git status *", "prj_1")
        );
        assert_eq!(read[0].created, Some(UNIX_EPOCH + Duration::from_secs(1)));
        assert_eq!(
            generated(json!({"data": {"text": "An aside.", "tokens": {}, "cost": 0.001}})).unwrap(),
            "An aside."
        );
        assert!(generated(json!({"data": {}})).is_err());
    }
}
