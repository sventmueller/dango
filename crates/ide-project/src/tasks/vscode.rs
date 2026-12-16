//! The tasks of a `.vscode/tasks.json`: those of type `shell` and `process`, with the settings for macOS over the
//! common ones. Tasks of an extension's type, such as `npm`, and those that only run others have no command of their
//! own and are left out.

use serde_json::{Map, Value};

use super::{Kind, Origin, Task, TasksError, task, task_list};

pub(super) fn parse(text: &str, origin: Origin) -> Result<Vec<Task>, TasksError> {
    Ok(task_list(text)?
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|object| {
            let object = for_mac(object);
            matches!(object.get("type").and_then(Value::as_str), Some("shell" | "process"))
                .then(|| task(&object, origin, Kind::Shell))
                .flatten()
        })
        .collect())
}

/// `object` as it applies on a Mac: its `osx` settings over the others, also within `options` and its `env`, and those of other
/// systems gone; an old file's `taskName` as its label.
fn for_mac(object: &Map<String, Value>) -> Map<String, Value> {
    let mut object = object.clone();
    if let Some(Value::Object(mac)) = object.remove("osx") {
        for (key, value) in mac {
            match (object.get_mut(&key), value) {
                (Some(Value::Object(common)), Value::Object(own)) if key == "options" => {
                    for (name, value) in own {
                        match (common.get_mut(&name), value) {
                            (Some(Value::Object(env)), Value::Object(mac_env)) if name == "env" => env.extend(mac_env),
                            (_, value) => {
                                common.insert(name, value);
                            }
                        }
                    }
                }
                (_, value) => {
                    object.insert(key, value);
                }
            }
        }
    }
    object.remove("windows");
    object.remove("linux");
    if !object.contains_key("label")
        && let Some(name) = object.get("taskName").cloned()
    {
        object.insert("label".into(), name);
    }
    object
}
