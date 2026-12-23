//! Permission requests that could not be read in full (E516): the user may allow one once, but no lasting rule comes
//! of what nobody can read, and the request says why.

use serde_json::Value;
use splat_i18n::t;

/// What of a permission request could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    /// The command it is about.
    Command,
    /// Anything else that says what is to be allowed.
    Request,
}

impl Unreadable {
    /// What the user reads of it.
    pub fn words(self) -> String {
        match self {
            Unreadable::Command => t("Der Befehl ließ sich nicht vollständig lesen"),
            Unreadable::Request => t("Die Freigabeanfrage ließ sich nicht vollständig lesen"),
        }
        .to_string()
    }

    /// The words before the reason the agent gave, if any.
    pub fn reason(self, given: Option<&str>) -> String {
        crate::json::with_details(&self.words(), given)
    }
}

/// The command line under `command` of a tool call's `input`, one string or a list of words; an empty one and a list
/// with anything but strings in it is not readable.
pub fn command(input: &Value) -> Result<String, Unreadable> {
    let whole = match input.get("command") {
        Some(Value::String(_)) => true,
        Some(Value::Array(words)) => words.iter().all(Value::is_string),
        _ => false,
    };
    (ide_thread::shell::command_of(input).filter(|line| whole && !line.trim().is_empty())).ok_or(Unreadable::Command)
}

/// The strings under `name` of `value`, none when it is missing or `null`; anything but a list of strings is not
/// readable.
pub fn strings(value: &Value, name: &str) -> Result<Vec<String>, Unreadable> {
    match value.get(name) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => (items.iter())
            .map(|item| item.as_str().map(str::to_string).ok_or(Unreadable::Request))
            .collect(),
        Some(_) => Err(Unreadable::Request),
    }
}

/// Whether `value` has under each of `names` a string, nothing or `null`.
pub fn texts_or_nothing(value: &Value, names: &[&str]) -> bool {
    (names.iter().filter_map(|name| value.get(*name))).all(|field| field.is_string() || field.is_null())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_command_is_readable_only_whole() {
        assert_eq!(command(&json!({"command": "ls"})).as_deref(), Ok("ls"));
        assert_eq!(command(&json!({"command": ["git", "push"]})).as_deref(), Ok("git push"));
        for odd in [
            json!({}),
            json!(null),
            json!({"command": null}),
            json!({"command": 7}),
            json!({"command": " "}),
            json!({"command": []}),
            json!({"command": ["rm", 7]}),
            json!({"command": {"line": "ls"}}),
        ] {
            assert_eq!(command(&odd), Err(Unreadable::Command), "{odd}");
        }
    }

    #[test]
    fn a_list_of_strings_may_be_missing_but_not_mixed() {
        let value = json!({"a": ["x", "y"], "b": ["x", 1], "c": "x", "d": null});
        assert_eq!(strings(&value, "a"), Ok(vec!["x".to_string(), "y".to_string()]));
        assert_eq!(strings(&value, "b"), Err(Unreadable::Request));
        assert_eq!(strings(&value, "c"), Err(Unreadable::Request));
        assert_eq!(strings(&value, "d"), Ok(Vec::new()));
        assert_eq!(strings(&value, "e"), Ok(Vec::new()));
        assert!(texts_or_nothing(&value, &["c", "d", "e"]) && !texts_or_nothing(&value, &["a"]));
    }

    #[test]
    fn the_reason_of_the_agent_follows_the_words() {
        let words = Unreadable::Command.words();
        assert_eq!(Unreadable::Command.reason(None), words);
        assert_eq!(Unreadable::Command.reason(Some("why")), format!("{words}\nwhy"));
    }
}
