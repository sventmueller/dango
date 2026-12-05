//! The permissions the user saved by allowing a request always, as `GET /api/permission/saved` lists them.

use std::time::SystemTime;

use serde_json::Value;

use super::{items, text, time};
use crate::session::SessionError;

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

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use serde_json::json;

    use super::*;

    #[test]
    fn saved_permissions_read_into_their_type() {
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
    }
}
