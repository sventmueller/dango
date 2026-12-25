//! The built-in languages as their page lists them: how each stands, and its tools with what a click on them does
//! (E545, E555).

use ide_lsp::{Install, NotFound, Part, Role, Row, Source, Standing, Tool};
use splat_i18n::{t, tf};

/// How an installation stands, from the app's installations.
pub type Standings<'a> = &'a dyn Fn(Install) -> Standing;

/// How a language stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ready {
    Yes,
    /// Something is being installed, with how far it is.
    Working(String),
    Failed(String),
    /// Something only the user can install is missing.
    Lacks(String),
    /// What is missing comes when a file is opened, or on a click where the user switched that off.
    Later,
}

/// What the button of a tool does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    None,
    Install(Install),
    /// Installs again after a failure.
    Retry(Install),
    /// Replaces an earlier version of the app's own.
    Update(Install),
    Cancel(Install),
    Remove(Tool),
    /// Copies the command that installs what is missing.
    Copy(&'static str),
}

/// A tool of the chosen language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolLine {
    title: String,
    detail: String,
    failed: bool,
    act: Act,
}

impl ToolLine {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn detail(&self) -> &str {
        &self.detail
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn act(&self) -> &Act {
        &self.act
    }
}

pub fn ready(row: &Row, standing: Standings) -> Ready {
    let installs = || row.parts.iter().filter_map(|part| part.install);
    let told = |wanted: fn(&Standing) -> bool| {
        installs()
            .map(standing)
            .find(wanted)
            .and_then(|standing| ide_ui_lsp::standing_text(&standing))
    };
    if let Some(text) = told(|standing| matches!(standing, Standing::Running(_))) {
        return Ready::Working(text);
    }
    if let Some(text) = told(|standing| matches!(standing, Standing::Failed(_))) {
        return Ready::Failed(text);
    }
    let mut needed = row.parts.iter().filter(|part| part.needed && part.found.is_none());
    match needed.next() {
        None => Ready::Yes,
        Some(part) => match part.missing.as_ref().filter(|missing| missing.installable().is_none()) {
            Some(missing) => Ready::Lacks(lacks(missing)),
            None => Ready::Later,
        },
    }
}

/// The words for `ready` in the list; `unasked` says whether opening a file installs what is missing.
pub fn ready_words(ready: &Ready, unasked: bool) -> String {
    match ready {
        Ready::Yes => t("Bereit").to_owned(),
        Ready::Working(text) | Ready::Failed(text) | Ready::Lacks(text) => text.clone(),
        Ready::Later if unasked => t("Wird beim ersten Öffnen geladen").to_owned(),
        Ready::Later => t("Noch nicht geladen").to_owned(),
    }
}

fn lacks(missing: &NotFound) -> String {
    tf("{} fehlt", &[missing.missing.unwrap_or(&missing.program)])
}

/// The tools of `row`, one that does two things once.
pub fn tools(row: &Row, standing: Standings) -> Vec<ToolLine> {
    let mut lines: Vec<(&Part, Vec<Role>)> = Vec::new();
    for part in &row.parts {
        match lines.iter_mut().find(|(known, _)| known.name == part.name) {
            Some((_, roles)) => roles.push(part.role),
            None => lines.push((part, vec![part.role])),
        }
    }
    lines.iter().map(|(part, roles)| tool(part, roles, standing)).collect()
}

fn tool(part: &Part, roles: &[Role], standing: Standings) -> ToolLine {
    let title = part.name.clone();
    let does: Vec<&str> = roles
        .iter()
        .map(|role| match role {
            Role::Server => t("Sprachserver"),
            Role::Check => t("Prüfwerkzeug"),
            Role::Format => t("Formatierer"),
        })
        .collect();
    let does = does.join(", ");
    let line = |detail: String, act: Act| ToolLine {
        title: title.clone(),
        detail,
        failed: false,
        act,
    };
    if let Some(what) = part.install {
        let now = standing(what);
        match (&now, ide_ui_lsp::standing_text(&now)) {
            (Standing::Running(_), Some(text)) => return line(text, Act::Cancel(what)),
            (Standing::Failed(_), Some(text)) => {
                return ToolLine {
                    failed: true,
                    ..line(text, Act::Retry(what))
                };
            }
            _ => {}
        }
    }
    let joined = |more: &[String]| {
        let mut all = vec![does.clone()];
        all.extend(more.iter().filter(|text| !text.is_empty()).cloned());
        all.join(" · ")
    };
    match (&part.found, &part.missing) {
        (Some((program, source)), _) => {
            let place = match source {
                Source::Tools => t("Von der App geladen").to_owned(),
                _ => ide_ui_common::panel::display_path(program),
            };
            let version = part
                .version
                .as_deref()
                .map(|own| tf("Version {}", &[own]))
                .unwrap_or_default();
            let size = part.size.map(size_words).unwrap_or_default();
            let act = match part.install {
                Some(what) if part.outdated => Act::Update(what),
                Some(Install::Tool(tool)) if part.removable() => Act::Remove(tool),
                _ => Act::None,
            };
            line(joined(&[version, size, place]), act)
        }
        (None, Some(missing)) if missing.installable().is_none() => {
            let act = missing.hint.map_or(Act::None, Act::Copy);
            line(
                joined(&[lacks(missing), missing.hint.unwrap_or_default().to_owned()]),
                act,
            )
        }
        (None, _) => {
            let act = part.install.map_or(Act::None, Act::Install);
            line(joined(&[t("Noch nicht geladen").to_owned()]), act)
        }
    }
}

fn size_words(bytes: u64) -> String {
    let megabytes = bytes.div_ceil(1_000_000);
    tf("{} MB", &[&megabytes.to_string()])
}

/// The title of the button that does `act`.
pub fn button(act: &Act) -> Option<&'static str> {
    Some(match act {
        Act::None => return None,
        Act::Install(_) => t("Installieren"),
        Act::Retry(_) => t("Erneut versuchen"),
        Act::Update(_) => t("Neue Version laden"),
        Act::Cancel(_) => t("Abbrechen"),
        Act::Remove(_) => t("Entfernen"),
        Act::Copy(_) => t("Befehl kopieren"),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ide_lsp::Language;

    use super::*;

    fn part(name: &str, role: Role, tool: Option<Tool>, found: Option<Source>) -> Part {
        Part {
            role,
            needed: true,
            name: name.into(),
            install: tool.map(Install::Tool),
            found: found.map(|source| (PathBuf::from("/bin/tool"), source)),
            version: None,
            pinned: None,
            outdated: false,
            size: None,
            missing: None,
        }
    }

    fn row(parts: Vec<Part>) -> Row {
        Row {
            language: Language::Python,
            parts,
        }
    }

    fn idle(_: Install) -> Standing {
        Standing::Idle
    }

    #[test]
    fn a_language_is_ready_once_all_it_needs_is_there() {
        let server = part("server", Role::Server, Some(Tool::Basedpyright), Some(Source::Tools));
        let check = part("Ruff", Role::Check, Some(Tool::Ruff), None);
        let extra = Part {
            needed: false,
            ..check.clone()
        };
        assert_eq!(ready(&row(vec![server.clone(), extra]), &idle), Ready::Yes);
        assert_eq!(ready(&row(vec![server.clone(), check.clone()]), &idle), Ready::Later);
        let failed = |_| Standing::Failed("offline".into());
        assert!(matches!(ready(&row(vec![server, check]), &failed), Ready::Failed(why) if why.contains("offline")));
    }

    #[test]
    fn a_missing_toolchain_offers_its_command() {
        let missing = NotFound {
            language: Language::Ruby,
            program: "ruby-lsp".into(),
            install: Some(Install::Tool(Tool::RubyLsp)),
            missing: Some("ruby"),
            hint: Some("brew install ruby"),
            in_copy: false,
        };
        let server = Part {
            missing: Some(missing),
            ..part("ruby-lsp", Role::Server, Some(Tool::RubyLsp), None)
        };
        let row = row(vec![server]);
        assert!(matches!(ready(&row, &idle), Ready::Lacks(text) if text.contains("ruby")));
        assert_eq!(tools(&row, &idle)[0].act, Act::Copy("brew install ruby"));
    }

    #[test]
    fn a_tool_that_does_two_things_stands_once_and_only_the_apps_own_is_removed() {
        let ours = |role| Part {
            size: Some(12_300_000),
            ..part("Ruff", role, Some(Tool::Ruff), Some(Source::Tools))
        };
        let lines = tools(&row(vec![ours(Role::Check), ours(Role::Format)]), &idle);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].act, Act::Remove(Tool::Ruff));
        assert!(lines[0].detail.contains("13"));
        let theirs = tools(
            &row(vec![part("Ruff", Role::Check, Some(Tool::Ruff), Some(Source::Path))]),
            &idle,
        );
        assert_eq!(theirs[0].act, Act::None);
        let running = |_| Standing::Running(None);
        let lines = tools(&row(vec![ours(Role::Check)]), &running);
        assert_eq!(lines[0].act, Act::Cancel(Install::Tool(Tool::Ruff)));
    }
}
