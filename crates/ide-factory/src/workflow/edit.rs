//! Writing one changed value back into the workflow file's text, with comments, order and formatting of everything
//! else kept (E183); the dialog "Software Factory für `<Ordner>`" saves through it.

use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value};

use super::WorkflowError;

#[derive(Debug, Clone, PartialEq)]
pub enum EditValue {
    Switch(bool),
    /// A whole number.
    Count(u64),
    Number(f64),
    Text(String),
    Texts(Vec<String>),
    /// A list of tables of strings, such as a role's ranked list.
    Tables(Vec<Vec<(String, String)>>),
}

impl EditValue {
    fn into_item(self) -> Item {
        let value = match self {
            EditValue::Switch(b) => Value::from(b),
            EditValue::Count(n) => Value::from(i64::try_from(n).unwrap_or(i64::MAX)),
            EditValue::Number(n) => Value::from(n),
            EditValue::Text(s) => Value::from(s),
            EditValue::Texts(list) => Value::Array(list.into_iter().collect::<Array>()),
            EditValue::Tables(tables) => {
                let mut array = toml_edit::ArrayOfTables::new();
                for pairs in tables {
                    let mut table = Table::new();
                    for (key, value) in pairs {
                        table.insert(&key, Item::Value(Value::from(value)));
                    }
                    array.push(table);
                }
                return Item::ArrayOfTables(array);
            }
        };
        Item::Value(value)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EditError {
    /// The text is not valid TOML, so it cannot be edited safely.
    Invalid(Vec<WorkflowError>),
    /// A part of the key path holds a value, not a table.
    NotATable {
        /// The dotted path up to that part.
        key: String,
    },
    EmptyKey,
}

fn document(text: &str) -> Result<DocumentMut, EditError> {
    text.parse::<DocumentMut>().map_err(|error| {
        EditError::Invalid(vec![WorkflowError {
            key: String::new(),
            line: None,
            column: None,
            kind: super::WorkflowErrorKind::Syntax {
                message: error.message().to_string(),
            },
        }])
    })
}

/// The table at `path` within `root`, made where missing.
fn table_at<'d>(root: &'d mut Table, path: &[&str]) -> Result<&'d mut dyn toml_edit::TableLike, EditError> {
    let mut table: &mut dyn toml_edit::TableLike = root;
    for (depth, key) in path.iter().enumerate() {
        let item = table.entry(key).or_insert_with(|| {
            let mut new = Table::new();
            new.set_implicit(true);
            Item::Table(new)
        });
        table = item.as_table_like_mut().ok_or_else(|| EditError::NotATable {
            key: path[..=depth].join("."),
        })?;
    }
    Ok(table)
}

/// `text` with the value at `key` (such as `["limits", "turn_minutes"]`) set to `value`; a value that was there keeps
/// its comments.
pub fn set(text: &str, key: &[&str], value: EditValue) -> Result<String, EditError> {
    let (last, parents) = key.split_last().ok_or(EditError::EmptyKey)?;
    let mut doc = document(text)?;
    let table = table_at(doc.as_table_mut(), parents)?;
    match (table.get_mut(last), value.into_item()) {
        (Some(Item::Value(old)), Item::Value(mut new)) => {
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        (Some(Item::ArrayOfTables(old)), Item::ArrayOfTables(mut new)) => {
            if let (Some(first), Some(was)) = (new.get_mut(0), old.get(0)) {
                *first.decor_mut() = was.decor().clone();
            }
            *old = new;
        }
        (Some(item), new) => *item = new,
        (None, new) => {
            table.insert(last, new);
        }
    }
    Ok(doc.to_string())
}

/// `text` with the gate commands `commands`, each a name and its command line: one the text has under that name keeps
/// everything else it says, such as its risk classes, and one it has that is not among `commands` goes.
pub fn set_commands(text: &str, commands: &[(&str, &str)]) -> Result<String, EditError> {
    let mut doc = document(text)?;
    let gates = table_at(doc.as_table_mut(), &["gates"])?;
    let wanted = |table: &dyn TableLike| commands.iter().find(|(name, _)| command_name(table) == Some(name));
    let missing = |there: Vec<Option<&str>>| -> Vec<(&str, &str)> {
        let new = commands.iter().filter(|(name, _)| !there.contains(&Some(name)));
        new.copied().collect()
    };
    match gates.get_mut("command") {
        Some(Item::Value(Value::Array(list))) => {
            list.retain(|value| value.as_inline_table().is_some_and(|table| wanted(table).is_some()));
            for table in list.iter_mut().filter_map(Value::as_inline_table_mut) {
                if let Some((_, run)) = wanted(table) {
                    set_run(table, run);
                }
            }
            let there = list
                .iter()
                .map(|value| command_name(value.as_inline_table()?))
                .collect();
            for (name, run) in missing(there) {
                list.push(InlineTable::from_iter([("name", name), ("run", run)]));
            }
        }
        Some(Item::ArrayOfTables(list)) => {
            let heading = list.get(0).map(|first| first.decor().clone());
            list.retain(|table| wanted(table).is_some());
            for table in list.iter_mut() {
                if let Some((_, run)) = wanted(table) {
                    set_run(table, run);
                }
            }
            let there = list.iter().map(|table| command_name(table)).collect();
            for (name, run) in missing(there) {
                list.push(command_table(name, run));
            }
            if let (Some(first), Some(heading)) = (list.get_mut(0), heading) {
                *first.decor_mut() = heading;
            }
        }
        _ => {
            let list: ArrayOfTables = commands.iter().map(|(name, run)| command_table(name, run)).collect();
            gates.insert("command", Item::ArrayOfTables(list));
        }
    }
    Ok(doc.to_string())
}

fn command_name(table: &dyn TableLike) -> Option<&str> {
    table.get("name").and_then(Item::as_str)
}

fn command_table(name: &str, run: &str) -> Table {
    Table::from_iter([("name", name), ("run", run)])
}

/// Sets the command line of the gate command `table`, with its comment kept.
fn set_run(table: &mut dyn TableLike, run: &str) {
    match table.get_mut("run") {
        Some(Item::Value(old)) if old.as_str() == Some(run) => {}
        Some(Item::Value(old)) => {
            let mut new = Value::from(run);
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        _ => {
            table.insert("run", Item::Value(Value::from(run)));
        }
    }
}

/// Whether `text` sets a value at `key`, which the project dialog shows as coming from the file; `false` for a text
/// that is no valid TOML.
pub fn has(text: &str, key: &[&str]) -> bool {
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return false;
    };
    let mut item = doc.as_item();
    for part in key {
        match item.as_table_like().and_then(|table| table.get(part)) {
            Some(inner) => item = inner,
            None => return false,
        }
    }
    !key.is_empty() && !item.is_none()
}

/// `text` without the value at `key`, so the default applies again ("zurücksetzen", E183).
pub fn remove(text: &str, key: &[&str]) -> Result<String, EditError> {
    let (last, parents) = key.split_last().ok_or(EditError::EmptyKey)?;
    let mut doc = document(text)?;
    let mut table: &mut dyn toml_edit::TableLike = doc.as_table_mut();
    for part in parents {
        match table.get_mut(part).and_then(Item::as_table_like_mut) {
            Some(inner) => table = inner,
            None => return Ok(text.to_string()),
        }
    }
    table.remove(last);
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\
# Gates for this repository.
version = 1

[limits]
# Long builds.
turn_minutes = 45 # keep under an hour
attempts = 2

[gates]
network = [\"crates.io\"]
";

    #[test]
    fn a_changed_value_keeps_comments_and_order() {
        let out = set(FILE, &["limits", "turn_minutes"], EditValue::Count(30)).unwrap();
        assert_eq!(out, FILE.replace("turn_minutes = 45", "turn_minutes = 30"));
    }

    #[test]
    fn a_new_value_goes_into_its_table_or_a_new_one() {
        let out = set(FILE, &["limits", "review_rounds"], EditValue::Count(2)).unwrap();
        assert!(out.contains("attempts = 2\nreview_rounds = 2\n"), "{out}");
        let out = set(FILE, &["review", "rule"], EditValue::Text("preferred".into())).unwrap();
        assert!(out.starts_with("# Gates for this repository."), "{out}");
        assert!(out.ends_with("[review]\nrule = \"preferred\"\n"), "{out}");
        assert!(super::super::parse(&out).is_ok());
    }

    #[test]
    fn lists_and_removal() {
        let out = set(
            FILE,
            &["gates", "network"],
            EditValue::Texts(vec!["a.org".into(), "b.org".into()]),
        )
        .unwrap();
        assert!(out.contains("network = [\"a.org\", \"b.org\"]"), "{out}");
        let out = remove(FILE, &["limits", "attempts"]).unwrap();
        assert!(
            !out.contains("attempts") && out.contains("# keep under an hour"),
            "{out}"
        );
        assert_eq!(remove(FILE, &["nothing", "here"]).unwrap(), FILE);
    }

    #[test]
    fn a_key_counts_as_set_where_the_text_has_it() {
        assert!(has(FILE, &["limits", "turn_minutes"]));
        assert!(has(FILE, &["gates", "network"]));
        assert!(!has(FILE, &["limits", "review_rounds"]));
        assert!(!has(FILE, &["version", "x"]));
        assert!(!has("a = [", &["a"]));
        let roles = "[[roles.builder]]\nagent = \"codex\"\n";
        assert!(has(roles, &["roles", "builder"]));
        let out = remove(roles, &["roles", "builder"]).unwrap();
        assert!(!has(&out, &["roles", "builder"]), "{out}");
    }

    #[test]
    fn a_ranked_list_is_written_as_tables_and_replaces_the_one_before() {
        let entry = |agent: &str, model: Option<&str>| {
            let mut pairs = vec![("agent".to_string(), agent.to_string())];
            pairs.extend(model.map(|m| ("model".to_string(), m.to_string())));
            pairs
        };
        let text = "# Ours.\n[[roles.builder]]\nagent = \"claude\"\n\n[limits]\nattempts = 2\n";
        let tables = vec![entry("codex", Some("gpt-a")), entry("claude", None)];
        let out = set(text, &["roles", "builder"], EditValue::Tables(tables)).unwrap();
        assert!(out.starts_with("# Ours.") && out.contains("attempts = 2"), "{out}");
        let workflow = super::super::parse(&out).unwrap().workflow;
        let builders = workflow.role(crate::station::Role::Builder).unwrap();
        assert_eq!(builders.len(), 2);
        assert_eq!(builders[0].model.as_deref(), Some("gpt-a"));
        assert_eq!(builders[1].agent, crate::routing::Agent::Claude);
        let out = set(
            &out,
            &["roles", "planner"],
            EditValue::Tables(vec![entry("codex", None)]),
        )
        .unwrap();
        assert!(
            super::super::parse(&out)
                .unwrap()
                .workflow
                .role(crate::station::Role::Planner)
                .is_some()
        );
    }

    #[test]
    fn gate_commands_keep_what_the_file_says_of_them() {
        let text = "# Ours.\n[[gates.command]]\nname = \"unit\"\nrun = \"make unit\" # fast\n\n# Slow.\n\
                    [[gates.command]]\nname = \"e2e\"\nrun = \"make e2e\"\nclasses = [\"high\"]\n";
        let same = [("e2e", "make e2e"), ("unit", "make unit")];
        assert_eq!(set_commands(text, &same).unwrap(), text);
        let out = set_commands(
            text,
            &[("unit", "make fast"), ("e2e", "make e2e"), ("lint", "make lint")],
        )
        .unwrap();
        let expected = text.replace("make unit", "make fast");
        assert!(out.starts_with(&expected), "{out}");
        let gates = |text: &str| super::super::parse(text).unwrap().workflow.gates().to_vec();
        assert_eq!(gates(&out).len(), 3, "{out}");
        assert_eq!(gates(&out)[2].run, "make lint");
        let out = set_commands(text, &[("e2e", "make e2e")]).unwrap();
        assert!(out.starts_with("# Ours.") && !out.contains("unit"), "{out}");
        assert_eq!(gates(&out)[0].classes, [crate::station::RiskClass::High]);
    }

    #[test]
    fn gate_commands_written_inline_or_not_at_all_are_set_too() {
        let gates = |text: &str| super::super::parse(text).unwrap().workflow.gates().to_vec();
        let text = "[gates]\ncommand = [{ name = \"e2e\", run = \"make e2e\", classes = [\"high\"] }]\n";
        let out = set_commands(text, &[("e2e", "make slow"), ("lint", "make lint")]).unwrap();
        let read = gates(&out);
        assert_eq!(
            (read[0].run.as_str(), read[1].run.as_str()),
            ("make slow", "make lint"),
            "{out}"
        );
        assert_eq!(read[0].classes, [crate::station::RiskClass::High], "{out}");
        let out = set_commands(FILE, &[("check", "make check")]).unwrap();
        assert_eq!(gates(&out)[0].name, "check", "{out}");
        assert!(out.contains("network = [\"crates.io\"]"), "{out}");
    }

    #[test]
    fn a_value_in_the_way_of_a_table_is_refused() {
        assert_eq!(
            set(FILE, &["version", "x"], EditValue::Switch(true)),
            Err(EditError::NotATable { key: "version".into() })
        );
        assert!(matches!(
            set("a = [", &["a"], EditValue::Count(1)),
            Err(EditError::Invalid(_))
        ));
    }
}
