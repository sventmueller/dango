//! The skills, as `GET /api/skill` lists them for the agent's `/skills`.

use std::path::PathBuf;

use serde_json::Value;

use super::{items, text};
use crate::session::SessionError;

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

#[cfg(test)]
mod tests {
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
}
