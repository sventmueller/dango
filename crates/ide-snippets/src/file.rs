//! A snippet file: one JSON object with a snippet per name, in the format editors share.

use std::sync::Arc;

use serde_json::Value;

use crate::json;
use crate::language::Language;

/// A snippet as its file has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    /// What the user types to get it, at least one.
    pub prefixes: Vec<String>,
    /// In snippet syntax, its lines separated by `\n` and indented with tabs or as its author wrote them.
    pub body: String,
    pub description: Option<String>,
}

/// A snippet with the languages it is for; none stands for every language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) template: Arc<Template>,
    languages: Vec<Language>,
}

impl Entry {
    /// Whether it is offered in files of `language`.
    pub(crate) fn serves(&self, language: &Language) -> bool {
        self.languages.is_empty() || self.languages.iter().any(|own| language.takes(own))
    }
}

/// What a file is for by its `name`: `Some(None)` for every language, `None` for a file without snippets.
pub(crate) fn language_of(name: &str) -> Option<Option<Language>> {
    let (stem, extension) = name.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "code-snippets" => Some(None),
        // A package's own description may lie beside its snippets.
        "json" | "jsonc" if stem.eq_ignore_ascii_case("package") => None,
        "json" | "jsonc" if stem.eq_ignore_ascii_case("snippets") => Some(None),
        "json" | "jsonc" => Some(Some(Language::named(stem))),
        _ => None,
    }
}

/// How many snippets `text` holds, the content of a snippet file.
pub fn count(text: &str) -> Result<usize, serde_json::Error> {
    read(text, None).map(|snippets| snippets.len())
}

/// The snippets in `text`, a file for `language`; an entry that is no snippet is left out.
pub(crate) fn read(text: &str, language: Option<&Language>) -> Result<Vec<Entry>, serde_json::Error> {
    let text = json::plain(text.trim_start_matches('\u{feff}'));
    if text.trim().is_empty() {
        return Ok(vec![]);
    }
    let snippets: serde_json::Map<String, Value> = serde_json::from_str(&text)?;
    Ok(snippets
        .into_iter()
        .filter_map(|(name, value)| entry(name, &value, language))
        .collect())
}

fn entry(name: String, value: &Value, language: Option<&Language>) -> Option<Entry> {
    let body = lines(value.get("body")?)?.join("\n").replace("\r\n", "\n");
    let mut prefixes = value.get("prefix").and_then(lines).unwrap_or_default();
    prefixes.retain(|prefix| !prefix.trim().is_empty());
    if prefixes.is_empty() {
        prefixes.push(name.clone());
    }
    let scope = value.get("scope").and_then(Value::as_str).unwrap_or_default();
    let mut languages: Vec<Language> = scope
        .split(',')
        .filter(|name| !name.trim().is_empty())
        .map(Language::named)
        .collect();
    languages.extend(language.cloned());
    let description = value.get("description").and_then(lines).map(|lines| lines.join(" "));
    Some(Entry {
        template: Arc::new(Template {
            name,
            prefixes,
            body,
            description: description.filter(|text| !text.is_empty()),
        }),
        languages,
    })
}

/// A string or a list of them; `None` for anything else.
fn lines(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::String(one) => Some(vec![one.clone()]),
        Value::Array(many) => many.iter().map(|line| line.as_str().map(str::to_string)).collect(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named<'a>(entries: &'a [Entry], name: &str) -> &'a Entry {
        entries.iter().find(|e| e.template.name == name).unwrap()
    }

    #[test]
    fn strings_and_lists_are_read_with_comments_and_trailing_commas() {
        let text = r#"{
            // a loop
            "For": {"prefix": ["for", "each"], "body": ["for x {", "\t$0", "}",], "description": ["A", "loop"]},
            "Log": {"prefix": "log", "body": "log($1)"},
            "main fn": {"body": "fn main() {}"},
        }"#;
        let entries = read(text, None).unwrap();
        let first = &named(&entries, "For").template;
        assert_eq!(first.prefixes, ["for", "each"]);
        assert_eq!(first.body, "for x {\n\t$0\n}");
        assert_eq!(first.description.as_deref(), Some("A loop"));
        let log = &named(&entries, "Log").template;
        assert_eq!((log.body.as_str(), &log.description), ("log($1)", &None));
        assert_eq!(named(&entries, "main fn").template.prefixes, ["main fn"]);
    }

    #[test]
    fn an_entry_that_is_no_snippet_leaves_the_others() {
        let text = r#"{"a": 1, "b": {"prefix": "b"}, "c": {"body": [1]}, "d": {"prefix": "d", "body": "d"}}"#;
        let entries = read(text, None).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].template.name, "d");
        assert!(read("[]", None).is_err());
        assert!(read(r#"{"a": "#, None).is_err());
        assert_eq!(read("\u{feff} // nothing yet\n", None).unwrap(), []);
    }

    #[test]
    fn a_scope_adds_languages_to_those_of_the_file() {
        let text = r#"{"a": {"scope": "javascript, tsx", "body": "a"}, "b": {"scope": "", "body": "b"}}"#;
        let [js, tsx, rust] = ["javascript", "tsx", "rust"].map(Language::named);
        let every = read(text, None).unwrap();
        let scoped = named(&every, "a");
        assert!(scoped.serves(&js) && scoped.serves(&tsx) && !scoped.serves(&rust));
        assert!(named(&every, "b").serves(&rust));
        let of_rust = read(text, Some(&rust)).unwrap();
        assert!(named(&of_rust, "a").serves(&js) && named(&of_rust, "a").serves(&rust));
        assert!(!named(&of_rust, "b").serves(&js));
    }

    #[test]
    fn a_files_name_says_what_it_is_for() {
        assert_eq!(language_of("shell script.json"), Some(Some(Language::named("bash"))));
        assert_eq!(language_of("go.mod.jsonc"), Some(Some(Language::named("go.mod"))));
        assert_eq!(language_of("snippets.json"), Some(None));
        assert_eq!(language_of("react.code-snippets"), Some(None));
        assert_eq!(language_of("package.json"), None);
        assert_eq!(language_of("README.md"), None);
        assert_eq!(language_of("LICENSE"), None);
    }
}
