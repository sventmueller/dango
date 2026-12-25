//! The manifest of a package: `extension.toml`, or the older `extension.json`, which names its files in tables and has
//! no id.
//!
//! It is read piece by piece rather than into a fixed shape, so that a part this app does not use cannot cost the
//! whole package.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use serde_json::Value;

use crate::error::Error;
use crate::files;
use crate::id::{ExtensionId, Version};
use crate::kind::{Kind, NEWEST_SCHEMA, Support};
use crate::text;

/// What a package says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub id: ExtensionId,
    pub name: String,
    pub version: Version,
    /// The version of the package format, 0 for the older one.
    pub schema: u64,
    pub description: String,
    /// The project's web address, only if it is an HTTPS one.
    pub repository: Option<String>,
    /// The authors' names, without their mail addresses.
    pub authors: Vec<String>,
    /// The theme files as the package names them, relative to its folder; one from its sources may name none.
    pub themes: Vec<String>,
    /// The icon theme files, as `themes`.
    pub icon_themes: Vec<String>,
    /// The snippet files, as `themes`.
    pub snippets: Vec<String>,
    /// The folders of languages, as `themes`.
    pub languages: Vec<String>,
    /// The grammars by name.
    pub grammars: BTreeMap<String, Grammar>,
    /// The language servers its code finds or loads, by name.
    pub language_servers: BTreeMap<String, LanguageServer>,
    /// What the manifest says of the package's code, if anything.
    pub code: Option<Code>,
    /// What it brings beside these that no app uses, such as context servers.
    pub others: BTreeSet<Kind>,
}

/// Where a grammar comes from; the package holds it built.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Grammar {
    pub repository: String,
    pub revision: String,
}

/// A language server and the languages it serves.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LanguageServer {
    pub languages: Vec<String>,
    /// The protocol's id for a language where it differs, by the language's name.
    pub language_ids: BTreeMap<String, String>,
}

/// The package's code.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Code {
    /// The version of the interface it was built for.
    pub interface: Option<Version>,
}

impl Manifest {
    /// The manifest of the package in `root`. `known` is the id it was asked for by, which one without an id gets.
    pub fn read(root: &Path, known: Option<&ExtensionId>) -> Result<Manifest, Error> {
        let bad = |why: String| Error::Manifest(why);
        let value: Value = if let Some(text) = text_of(root, "extension.toml")? {
            toml::from_str(&text).map_err(|error| bad(error.to_string()))?
        } else if let Some(text) = text_of(root, "extension.json")? {
            serde_json::from_str(&text).map_err(|error| bad(error.to_string()))?
        } else {
            return Err(Error::NotAPackage);
        };
        Manifest::from_value(&value, known)
    }

    /// Whether `root` holds a manifest.
    pub(crate) fn is_in(root: &Path) -> bool {
        ["extension.toml", "extension.json"]
            .iter()
            .any(|name| root.join(name).is_file())
    }

    fn from_value(value: &Value, known: Option<&ExtensionId>) -> Result<Manifest, Error> {
        let schema = value.get("schema_version").and_then(Value::as_u64).unwrap_or(0);
        if schema > NEWEST_SCHEMA {
            return Err(Error::TooNew { schema });
        }
        let word = |key: &str| value.get(key).and_then(Value::as_str);
        let missing = |key: &str| Error::Manifest(format!("it has no usable {key}"));
        let name = text::clean(word("name").unwrap_or_default());
        if name.is_empty() {
            return Err(missing("name"));
        }
        let id = match word("id") {
            Some(id) => ExtensionId::new(id),
            None => known.cloned().or_else(|| ExtensionId::from_name(&name)),
        };
        let table = |key: &str| value.get(key).and_then(Value::as_object);
        let filled = |key: &str| table(key).is_some_and(|table| !table.is_empty());
        let named = |key: &str| table(key).into_iter().flatten();
        let others = [
            ("context_servers", Kind::ContextServers),
            ("agent_servers", Kind::AgentServers),
            ("slash_commands", Kind::SlashCommands),
            ("debug_adapters", Kind::DebugAdapters),
            ("debug_locators", Kind::DebugAdapters),
            ("indexed_docs_providers", Kind::Docs),
        ];
        Ok(Manifest {
            id: id.ok_or_else(|| missing("id"))?,
            version: word("version")
                .and_then(Version::new)
                .ok_or_else(|| missing("version"))?,
            name,
            schema,
            description: text::clean(word("description").unwrap_or_default()),
            repository: word("repository").and_then(text::link),
            authors: strings(value.get("authors")).iter().map(|a| text::author(a)).collect(),
            themes: strings(value.get("themes")),
            icon_themes: strings(value.get("icon_themes")),
            snippets: strings(value.get("snippets")),
            languages: strings(value.get("languages")),
            grammars: named("grammars")
                .map(|(name, value)| (name.clone(), grammar(value)))
                .collect(),
            language_servers: named("language_servers")
                .map(|(name, value)| (name.clone(), language_server(value)))
                .collect(),
            code: filled("lib").then(|| Code {
                interface: table("lib")
                    .and_then(|lib| lib.get("version"))
                    .and_then(Value::as_str)
                    .and_then(Version::new),
            }),
            others: others
                .into_iter()
                .filter(|(key, _)| filled(key))
                .map(|(_, kind)| kind)
                .collect(),
        })
    }

    /// Whether the app can run the package's code, if it has any.
    pub fn support(&self) -> Support {
        Support::of(self.schema, self.code.as_ref().and_then(|code| code.interface.as_ref()))
    }
}

/// The text of `name` in `root`; none if there is no such file.
fn text_of(root: &Path, name: &str) -> Result<Option<String>, Error> {
    match files::read_text(root, Path::new(name)) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if matches!(error.kind(), io::ErrorKind::InvalidData | io::ErrorKind::FileTooLarge) => {
            Err(Error::Manifest(error.to_string()))
        }
        Err(error) => Err(Error::Io(error)),
    }
}

/// The texts of a value that is one text, a list of them, or a table of them as the older format has it.
fn strings(value: Option<&Value>) -> Vec<String> {
    let own = |value: &Value| value.as_str().map(str::to_string);
    match value {
        Some(Value::String(one)) => vec![one.clone()],
        Some(Value::Array(list)) => list.iter().filter_map(own).collect(),
        Some(Value::Object(table)) => table.values().filter_map(own).collect(),
        _ => Vec::new(),
    }
}

fn grammar(value: &Value) -> Grammar {
    let word = |keys: &[&str]| {
        let found = keys.iter().find_map(|key| value.get(key)).and_then(Value::as_str);
        found.unwrap_or_default().to_string()
    };
    Grammar {
        repository: word(&["repository"]),
        revision: word(&["rev", "commit"]),
    }
}

fn language_server(value: &Value) -> LanguageServer {
    let mut languages = strings(value.get("languages"));
    for one in strings(value.get("language")) {
        if !languages.contains(&one) {
            languages.insert(0, one);
        }
    }
    let ids = value.get("language_ids").and_then(Value::as_object);
    LanguageServer {
        languages,
        language_ids: ids
            .into_iter()
            .flatten()
            .filter_map(|(name, id)| Some((name.clone(), id.as_str()?.to_string())))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::scratch;

    fn read(file: &str, text: &str, known: Option<&str>) -> Result<Manifest, Error> {
        let dir = scratch("extensions-manifest");
        std::fs::write(dir.join(file), text).unwrap();
        Manifest::read(&dir, known.and_then(ExtensionId::new).as_ref())
    }

    #[test]
    fn a_manifest_names_all_it_brings() {
        let manifest = read(
            "extension.toml",
            r#"
            id = "birch"
            name = "Birch"
            version = "0.3.5"
            schema_version = 1
            description = "Birch support."
            repository = "https://example.com/birch"
            authors = ["Ada Example <ada@example.com>"]
            themes = ["themes/birch.json"]
            languages = ["languages/birch"]
            snippets = "./snippets/birch.json"
            [lib]
            kind = "Rust"
            version = "0.7.0"
            [grammars.birch]
            repository = "https://example.com/grammar"
            rev = "abc"
            [language_servers.birch-lsp]
            language = "Birch"
            languages = ["Birch Script"]
            [language_servers.birch-lsp.language_ids]
            "Birch Script" = "birchscript"
            [context_servers.birch]
            [slash_commands]
            "#,
            None,
        )
        .unwrap();
        assert_eq!((manifest.id.as_str(), manifest.version.as_str()), ("birch", "0.3.5"));
        assert_eq!(manifest.authors, ["Ada Example"]);
        assert_eq!(manifest.snippets, ["./snippets/birch.json"]);
        assert_eq!(manifest.grammars["birch"].revision, "abc");
        let server = &manifest.language_servers["birch-lsp"];
        assert_eq!(server.languages, ["Birch", "Birch Script"]);
        assert_eq!(server.language_ids["Birch Script"], "birchscript");
        assert_eq!(manifest.others, BTreeSet::from([Kind::ContextServers]));
        assert_eq!(manifest.support(), Support::Works);
    }

    #[test]
    fn empty_tables_bring_nothing() {
        let text = "id = \"a\"\nname = \"A\"\nversion = \"1\"\n[lib]\n[grammars]\n[context_servers]\n";
        let manifest = read("extension.toml", text, None).unwrap();
        assert!(manifest.code.is_none() && manifest.others.is_empty() && manifest.grammars.is_empty());
    }

    #[test]
    fn the_older_manifest_gets_the_id_it_was_asked_for_by_or_one_from_its_name() {
        let text = r#"{"name": "Quiet Dusk", "version": "0.0.1", "themes": {"Dusk": "themes/dusk.json"},
            "grammars": {"birch": {"repository": "r", "commit": "abc"}}}"#;
        let manifest = read("extension.json", text, Some("dusk")).unwrap();
        assert_eq!((manifest.id.as_str(), manifest.schema), ("dusk", 0));
        assert_eq!(manifest.themes, ["themes/dusk.json"]);
        assert_eq!(manifest.grammars["birch"].revision, "abc");
        assert_eq!(read("extension.json", text, None).unwrap().id.as_str(), "quiet-dusk");
    }

    #[test]
    fn what_is_no_manifest_says_why() {
        assert!(matches!(read("readme", "", None), Err(Error::NotAPackage)));
        for bad in [
            "id = ",
            "id = \"a\"\nversion = \"1\"",
            "id = \"../a\"\nname = \"A\"\nversion = \"1\"",
            "id = \"a\"\nname = \"A\"\nversion = \"../1\"",
        ] {
            assert!(
                matches!(read("extension.toml", bad, None), Err(Error::Manifest(_))),
                "{bad}"
            );
        }
        let newer = "id = \"a\"\nname = \"A\"\nversion = \"1\"\nschema_version = 2";
        assert!(matches!(
            read("extension.toml", newer, None),
            Err(Error::TooNew { schema: 2 })
        ));
    }

    #[test]
    fn a_part_of_another_shape_does_not_cost_the_package() {
        let text =
            "id = \"a\"\nname = \"A\"\nversion = \"1\"\nagent_servers = [1]\ngrammars = 3\nthemes = [\"t.json\", 4]";
        assert_eq!(read("extension.toml", text, None).unwrap().themes, ["t.json"]);
    }
}
