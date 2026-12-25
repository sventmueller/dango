//! What the app knows of the tools of every built-in language, for a page that lists them: where each was found, its
//! version and its size (E555). How an installation stands is told by [`crate::Installs`].

use std::path::{Path, PathBuf};

use ide_tools::Tool;

use super::side;
use super::{Launch, NotFound, Registry, Role, Source};
use crate::choices::PhpServer;
use crate::install::Install;
use crate::installed;
use crate::language::{BUILT_IN, Language};

/// A language and the tools that serve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub language: Language,
    /// The main server first.
    pub parts: Vec<Part>,
}

/// A tool of a language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub role: Role,
    /// Whether the language counts as ready only with it; the others serve projects that ask for them.
    pub needed: bool,
    /// Its name as users read it.
    pub name: String,
    /// What the app installs for it, by which its installation is found and removed.
    pub install: Option<Install>,
    /// Where the program that runs is; `None` when it is missing.
    pub found: Option<(PathBuf, Source)>,
    /// The version of the program that runs, where it is known without starting it.
    pub version: Option<String>,
    /// The version the app installs.
    pub pinned: Option<&'static str>,
    /// Whether an earlier version of the app's runs until the pinned one is there.
    pub outdated: bool,
    /// The bytes it takes in the tools folder; `None` when it is not there or shares its folder with others.
    pub size: Option<u64>,
    /// What keeps the server from running, such as a missing toolchain with the command for it.
    pub missing: Option<NotFound>,
}

impl Part {
    /// Whether there is something in the tools folder to remove.
    pub fn removable(&self) -> bool {
        self.size.is_some() || matches!(self.found, Some((_, Source::Tools)))
    }
}

impl Registry {
    /// Every built-in language with its tools, found as for a file in the folder `home`, PHP with the server `php`
    /// chooses. Blocks while it asks
    /// toolchains and measures installations; call it off the main thread.
    pub fn overview(&self, home: &Path, php: &PhpServer) -> Vec<Row> {
        BUILT_IN
            .iter()
            .map(|language| {
                let server = match language {
                    Language::Php => self.php_part(php, home),
                    _ => self.server_part(language, home),
                };
                let beside = side::of(language).iter().map(|(role, tool)| match tool {
                    Tool::Emmet => Part {
                        needed: false,
                        ..self.server_part(&Language::Emmet, home)
                    },
                    Tool::Eslint => Part {
                        role: *role,
                        needed: false,
                        ..self.server_part(&Language::Eslint, home)
                    },
                    _ => self.side_part(*role, *tool),
                });
                Row {
                    language: language.clone(),
                    parts: std::iter::once(server).chain(beside).collect(),
                }
            })
            .collect()
    }

    fn php_part(&self, choice: &PhpServer, home: &Path) -> Part {
        let tool = Language::Php.tool().filter(|_| *choice != PhpServer::Phpactor);
        self.part_of(tool, self.php(choice, home))
    }

    fn server_part(&self, language: &Language, home: &Path) -> Part {
        self.part_of(language.tool(), self.find(language, home, home))
    }

    /// The server `tool` brings, as `found`.
    fn part_of(&self, tool: Option<Tool>, found: Result<Launch, NotFound>) -> Part {
        match found {
            Ok(launch) => {
                let name = match (launch.source, tool) {
                    (Source::Tools, Some(tool)) => tool.pin().name.to_string(),
                    _ => launch.label.clone(),
                };
                Part {
                    name,
                    outdated: launch.update.is_some(),
                    ..self.part(Role::Server, tool, Some((launch.program, launch.source)))
                }
            }
            Err(missing) => Part {
                name: tool.map_or_else(|| missing.program.clone(), |tool| tool.pin().name.to_string()),
                missing: Some(missing),
                ..self.part(Role::Server, tool, None)
            },
        }
    }

    fn side_part(&self, role: Role, tool: Tool) -> Part {
        let on_path = self.on_path(tool).map(|program| (program, Source::Path));
        let ours = || installed::installed_program(&self.tools, tool).map(|program| (program, Source::Tools));
        let found = on_path.or_else(ours);
        let ours_runs = matches!(found, Some((_, Source::Tools)));
        Part {
            needed: side::always(tool),
            outdated: ours_runs && self.update(tool, None).is_some(),
            ..self.part(role, Some(tool), found)
        }
    }

    fn part(&self, role: Role, tool: Option<Tool>, found: Option<(PathBuf, Source)>) -> Part {
        let own = tool.and_then(|tool| installed::installation(&self.tools, tool));
        let version = match found {
            Some((_, Source::Tools)) => own.as_ref().and_then(|own| own.version.clone()),
            _ => None,
        };
        Part {
            role,
            needed: true,
            name: tool.map_or_else(String::new, |tool| tool.pin().name.to_string()),
            install: tool.map(Install::Tool),
            found,
            version,
            pinned: tool.map(|tool| tool.pin().version),
            outdated: false,
            size: own.and_then(|own| own.size),
            missing: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_process::Supervisor;

    use super::*;
    use crate::installed::tests::{put, script};

    fn part<'a>(rows: &'a [Row], language: &Language, name: &str) -> &'a Part {
        let row = rows.iter().find(|row| row.language == *language).unwrap();
        row.parts.iter().find(|part| part.name == name).unwrap()
    }

    #[test]
    fn every_language_lists_its_tools_with_place_version_and_size() {
        let dir = ide_core::testing::scratch("lsp-overview");
        let tools = dir.join("tools");
        script(&dir.join("path/node"), "echo v22.0.0");
        script(&dir.join("path/shfmt"), "");
        put(&tools, Tool::Taplo, "");
        script(&tools.join("ruff/0.1.0/ruff"), "");
        let env = vec![
            ("PATH".to_string(), dir.join("path").display().to_string()),
            ("HOME".to_string(), dir.join("home").display().to_string()),
        ];
        let registry = Registry::with_tools(&Supervisor::new(), env, tools.clone());
        let rows = registry.overview(&dir, &PhpServer::Phpactor);
        assert_eq!(rows.len(), BUILT_IN.len());

        let taplo = part(&rows, &Language::Toml, "Taplo");
        assert_eq!(taplo.role, Role::Server);
        assert_eq!(taplo.version.as_deref(), Some(Tool::Taplo.pin().version));
        assert!(taplo.size.is_some() && taplo.removable() && !taplo.outdated);
        let ruff = part(&rows, &Language::Python, "Ruff");
        assert_eq!((ruff.version.as_deref(), ruff.outdated), (Some("0.1.0"), true));
        assert_eq!(ruff.pinned, Some(Tool::Ruff.pin().version));
        let shfmt = part(&rows, &Language::Shell, "shfmt");
        assert!(shfmt.needed && !part(&rows, &Language::TypeScript, "Oxlint").needed);
        assert_eq!(shfmt.found, Some((dir.join("path/shfmt"), Source::Path)));
        assert_eq!((&shfmt.version, shfmt.removable()), (&None, false));
        let ruby = part(&rows, &Language::Ruby, "ruby-lsp").missing.as_ref().unwrap();
        assert_eq!((ruby.missing, ruby.hint), (Some("ruby"), Some("brew install ruby")));
        let php = part(&rows, &Language::Php, "phpactor");
        assert_eq!(
            (php.install, php.missing.as_ref().unwrap().missing),
            (None, Some("php"))
        );
        let shellcheck = part(&rows, &Language::Shell, "ShellCheck");
        assert_eq!(
            (shellcheck.found.is_none(), shellcheck.install),
            (true, Some(Install::Tool(Tool::ShellCheck)))
        );
    }

    #[test]
    fn only_the_servers_of_apples_tools_are_beyond_the_app() {
        for language in BUILT_IN {
            let apple = matches!(language, Language::C | Language::Swift);
            assert_eq!(language.tool().is_none(), apple, "{language:?}");
            for (_, tool) in side::of(&language) {
                assert!(tool.pin().toolchain.is_none(), "{language:?}");
            }
        }
    }

    #[test]
    fn a_tool_nobody_installed_has_nothing_to_remove() {
        let dir = ide_core::testing::scratch("lsp-overview-empty");
        let registry = Registry::with_tools(&Supervisor::new(), vec![], dir.join("tools"));
        assert!(!registry.side_part(Role::Check, Tool::Ruff).removable());
    }
}
