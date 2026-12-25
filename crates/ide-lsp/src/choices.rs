//! What the user chose per language: who checks it, who formats it and which server serves PHP; and the second servers
//! a file gets by that (E546, E556).

use std::collections::BTreeMap;
use std::path::Path;

use ide_project::prettier::{self, Formatter, FormatterChoice};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use splat_i18n::t;

use crate::language::{Language, configures_oxlint, uses_eslint};
use crate::state::ServerConfig;

/// Who checks a language, as the setting `checker` names it (E546).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckerChoice {
    Eslint,
    Oxlint,
    Ruff,
    /// Clippy in place of `cargo check`.
    Clippy,
    /// Nothing beside the language server's own errors.
    Off,
    /// A word the app does not know, kept as written; the language is then checked as without a choice.
    #[serde(untagged)]
    Other(String),
}

impl CheckerChoice {
    /// The words for a menu.
    pub fn label(&self) -> &str {
        match self {
            CheckerChoice::Eslint => "ESLint",
            CheckerChoice::Oxlint => "Oxlint",
            CheckerChoice::Ruff => "Ruff",
            CheckerChoice::Clippy => "Clippy",
            CheckerChoice::Off => t("Aus"),
            CheckerChoice::Other(word) => word,
        }
    }
}

/// Which server serves PHP, as the setting `phpServer` names it (E556).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PhpServer {
    /// The one that is there, else Intelephense.
    #[default]
    Automatic,
    Intelephense,
    Phpactor,
    /// A word the app does not know, kept as written; it counts as `Automatic`.
    #[serde(untagged)]
    Other(String),
}

impl PhpServer {
    /// The words for a menu.
    pub fn label(&self) -> &str {
        match self {
            PhpServer::Automatic => t("Automatisch"),
            PhpServer::Intelephense => "Intelephense",
            PhpServer::Phpactor => "Phpactor",
            PhpServer::Other(word) => word,
        }
    }
}

/// The checkers a menu offers for `language` beside automatic; none where there is no choice.
pub fn checkers(language: &Language) -> &'static [CheckerChoice] {
    use CheckerChoice::{Clippy, Eslint, Off, Oxlint, Ruff};
    match language {
        Language::TypeScript => &[Eslint, Oxlint, Off],
        Language::Python => &[Ruff, Off],
        Language::Rust => &[Clippy, Off],
        Language::Go | Language::Shell | Language::Swift | Language::Css | Language::Markdown | Language::Php => &[Off],
        _ => &[],
    }
}

/// The formatters a menu offers for `language` beside automatic; none where there is no choice.
pub fn formatters(language: &Language) -> &'static [FormatterChoice] {
    use FormatterChoice::{Oxfmt, Prettier, Ruff, Server};
    match language {
        Language::TypeScript | Language::Json | Language::Yaml | Language::Css | Language::Html => {
            &[Server, Prettier, Oxfmt]
        }
        Language::Python => &[Ruff, Server],
        Language::Markdown => &[Prettier, Oxfmt],
        Language::Toml => &[Server, Oxfmt],
        _ => &[],
    }
}

/// Under which other names the setting `formatter` held `language` when it named the highlighter's languages (E546).
pub fn old_names(language: &Language) -> &'static [&'static str] {
    match language {
        Language::TypeScript => &["typescript", "javascript"],
        Language::Json => &["json"],
        Language::Css => &["css"],
        Language::Html => &["html"],
        Language::Yaml => &["yaml"],
        Language::Markdown => &["markdown"],
        Language::Toml => &["toml"],
        Language::Python => &["python"],
        _ => &[],
    }
}

/// The settings of a project that say which tools serve a file beside its language's server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    /// Whether Emmet's abbreviations show in completion (E109).
    pub emmet: bool,
    /// The setting `checker`, by the language's name.
    pub checkers: BTreeMap<String, CheckerChoice>,
    /// The setting `formatter`, by the language's name.
    pub formatters: BTreeMap<String, FormatterChoice>,
}

impl Choices {
    /// The checker chosen for `language`, if it is one the language has.
    pub fn checker(&self, language: &Language) -> Option<&CheckerChoice> {
        self.checkers
            .get(language.name())
            .filter(|choice| checkers(language).contains(choice))
    }

    /// Whether the user switched the checker of `language` off.
    pub fn unchecked(&self, language: &Language) -> bool {
        self.checker(language) == Some(&CheckerChoice::Off)
    }

    /// Who formats `file` of the project at `root`, whose server is that of `language` if it has one.
    pub fn formatter(&self, file: &Path, root: &Path, language: Option<&Language>) -> Formatter {
        let name = language.map_or("", Language::name);
        let chosen = self
            .formatters
            .get(name)
            .or_else(|| self.formatters.get(syntax_name(file)?));
        let setting = chosen.map(|choice| (name.to_string(), choice.clone()));
        prettier::choose(file, root, name, &setting.into_iter().collect())
    }

    /// Whether the user chose the formatter of `file`, whose server is that of `language` if it has one.
    pub fn chose_formatter(&self, file: &Path, language: Option<&Language>) -> bool {
        language.is_some_and(|language| self.formatters.contains_key(language.name()))
            || syntax_name(file).is_some_and(|name| self.formatters.contains_key(name))
    }
}

/// The highlighter's name for the language of `file`, under which the setting `formatter` held it at first (E546).
fn syntax_name(file: &Path) -> Option<&'static str> {
    Some(match file.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "json" | "jsonc" => "json",
        "css" | "scss" | "less" => "css",
        "html" | "htm" | "vue" => "html",
        "yaml" | "yml" => "yaml",
        "md" | "markdown" => "markdown",
        "toml" => "toml",
        "py" | "pyi" => "python",
        _ => return None,
    })
}

/// The second servers for `path` in the trusted folder `root` (E140, E546): the checkers the project configures or the
/// user chose, the formatter where it is a server of its own, and Emmet for HTML, CSS and JSX.
pub fn companions(path: &Path, root: &Path, choices: &Choices) -> Vec<Language> {
    let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    let extension = extension.as_deref().unwrap_or_default();
    let language = Language::of_path(path).map(|(language, _)| language);
    let mut out = Vec::new();
    let formatter = choices.formatter(path, root, language.as_ref());
    match &language {
        Some(language @ Language::TypeScript) => match choices.checker(language) {
            Some(CheckerChoice::Eslint) => out.push(Language::Eslint),
            Some(CheckerChoice::Oxlint) => out.push(Language::Oxlint),
            Some(_) => {}
            None => {
                if uses_eslint(path, root) {
                    out.push(Language::Eslint);
                }
                if configures_oxlint(path, root) {
                    out.push(Language::Oxlint);
                }
            }
        },
        Some(language @ Language::Python) if !choices.unchecked(language) || formatter == Formatter::Ruff => {
            out.push(Language::Ruff);
        }
        _ => {}
    }
    if formatter == Formatter::Oxfmt {
        out.push(Language::Oxfmt);
    }
    if choices.emmet && matches!(extension, "html" | "htm" | "css" | "scss" | "less" | "jsx" | "tsx") {
        out.push(Language::Emmet);
    }
    out
}

/// How a server takes a changed choice of its language's checker.
#[derive(Debug, Clone, PartialEq)]
pub enum Follows {
    /// With these settings while it runs.
    Settings(Value),
    /// Only when it starts anew.
    Restart,
}

/// The settings that make the server of `language` check as `choices` say.
fn checking(language: &Language, choices: &Choices) -> Option<Value> {
    Some(match language {
        Language::Rust => {
            let choice = choices.checker(language);
            let command = match choice {
                Some(CheckerChoice::Clippy) => "clippy",
                _ => "check",
            };
            json!({"rust-analyzer": {"check": {"command": command}, "checkOnSave": !choices.unchecked(language)}})
        }
        Language::Go => json!({"gopls": {"staticcheck": !choices.unchecked(language)}}),
        // An empty path is how the server is told to run no ShellCheck.
        Language::Shell if choices.unchecked(language) => json!({"bashIde": {"shellcheckPath": ""}}),
        Language::Ruff => json!({"ruff": {"lint": {"enable": !choices.unchecked(&Language::Python)}}}),
        _ => return None,
    })
}

/// How the running server of `language` with `settings` takes up what `choices` say now; `None` when it checks that way
/// already.
pub fn follow_checker(language: &Language, settings: &Value, choices: &Choices) -> Option<Follows> {
    if *language == Language::Shell {
        let off = settings["bashIde"]["shellcheckPath"] == "";
        return (off != choices.unchecked(language)).then_some(Follows::Restart);
    }
    let wanted = checking(language, choices)?;
    let mut changed = settings.clone();
    merge(&mut changed, wanted);
    if changed == *settings {
        return None;
    }
    Some(match language {
        Language::Ruff => Follows::Restart,
        _ => Follows::Settings(changed),
    })
}

/// Merges `extra` into the object `into`, key by key and deep.
pub(crate) fn merge(into: &mut Value, extra: Value) {
    match (into, extra) {
        (Value::Object(into), Value::Object(extra)) => {
            for (key, value) in extra {
                merge(into.entry(key).or_insert(Value::Null), value);
            }
        }
        (into, extra) => *into = extra,
    }
}

impl ServerConfig {
    /// Starts the server of `language` with the checker `choices` name.
    pub fn set_checker(&mut self, language: &Language, choices: &Choices) {
        let Some(wanted) = checking(language, choices) else {
            return;
        };
        let options = match language {
            // Ruff reads its settings only from these options.
            Language::Ruff => Some(json!({"settings": wanted["ruff"].clone()})),
            Language::Rust => Some(wanted["rust-analyzer"].clone()),
            Language::Go => Some(wanted["gopls"].clone()),
            _ => None,
        };
        if let Some(options) = options {
            merge(self.initialization_options.get_or_insert_with(|| json!({})), options);
        }
        if self.settings.is_null() {
            self.settings = json!({});
        }
        merge(&mut self.settings, wanted);
    }

    /// Hands the license key `key` to Intelephense; a configuration of another server stays as it is.
    pub fn set_intelephense_key(&mut self, key: &str) {
        if let Some(options) = self
            .initialization_options
            .as_mut()
            .filter(|_| self.label == INTELEPHENSE)
        {
            options["licenceKey"] = key.into();
        }
    }
}

/// The program of Intelephense.
pub(crate) const INTELEPHENSE: &str = "intelephense";

#[cfg(test)]
mod tests;
