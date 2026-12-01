//! The lists behind the agent's own commands and what can be done to their items: skills, plugins, saved
//! permissions, credentials and commands. Each answers through a `Reply`.

use serde_json::{Value, json};

use super::{After, Event, Reply, SLOW_CALL, Session, SessionError, unit};
use crate::capabilities::{self, Command};
use crate::http::encode;
use crate::manage::{self, Plugin, SavedPermission, Skill};

fn commands(result: Value) -> Result<Vec<Command>, SessionError> {
    Ok(capabilities::list(&result, Command::from_json))
}

impl Session {
    /// The skills of the project folder.
    pub fn skills(&self) -> Reply<Vec<Skill>> {
        let target = format!("/api/skill?{}", self.shared.location());
        self.shared.call("GET", target, None, None, manage::skills)
    }

    /// The plugins of the project folder with their state.
    pub fn plugins(&self) -> Reply<Vec<Plugin>> {
        let target = format!("/api/plugin?{}", self.shared.location());
        self.shared.call("GET", target, None, None, manage::plugins)
    }

    /// Looks for newer versions of the package plugin `target`, or of every one without, and lists the plugins with
    /// what it found.
    pub fn check_plugins(&self, target: Option<&str>) -> Reply<Vec<Plugin>> {
        let body = target.map_or_else(|| json!({}), |t| json!({"target": t}));
        let path = format!("/api/plugin/check?{}", self.shared.location());
        self.shared.call("POST", path, Some(body), None, manage::plugins)
    }

    /// Updates the package plugins `targets`, as `Plugin::target` names them; the answer comes once every update
    /// is done, and fails if one did.
    pub fn update_plugins(&self, targets: &[String]) -> Reply<()> {
        let path = format!("/api/plugin/update?{}", self.shared.location());
        let body = json!({"targets": targets});
        self.shared.call_within("POST", path, Some(body), None, unit, SLOW_CALL)
    }

    /// The permissions saved for the project the server runs in.
    pub fn saved_permissions(&self) -> Reply<Vec<SavedPermission>> {
        self.shared.call(
            "GET",
            "/api/permission/saved".into(),
            None,
            None,
            manage::saved_permissions,
        )
    }

    /// Removes the saved permission `id`, so its requests ask again.
    pub fn remove_permission(&self, id: &str) -> Reply<()> {
        let target = format!("/api/permission/saved/{}", encode(id));
        self.shared.call("DELETE", target, None, None, unit)
    }

    /// Removes the stored credential `id`, which signs its integration out.
    pub fn remove_credential(&self, id: &str) -> Reply<()> {
        let target = format!("/api/credential/{}", encode(id));
        self.shared.call("DELETE", target, None, None, unit)
    }

    /// The commands of the project folder, which the capabilities then list too.
    pub fn commands(&self) -> Reply<Vec<Command>> {
        let after: After = Box::new(|result, shared| {
            if let Ok(result) = result {
                shared.core.state().caps.learn_commands(result);
                shared.core.emit(Event::Capabilities);
            }
        });
        let target = format!("/api/command?{}", self.shared.location());
        self.shared.call("GET", target, None, Some(after), commands)
    }
}
