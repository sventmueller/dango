//! The checkers and formatters beside a language's server: which there are, which of them a file asks for, and where
//! they are (E545, E546).

use std::path::{Path, PathBuf};

use ide_process::tool;
use ide_project::prettier::Formatter;
use ide_tools::Tool;

use super::{Launch, NotFound, Registry, Source};
use crate::choices::Choices;
use crate::install::Install;
use crate::installed;
use crate::language::Language;

/// What a tool does for a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A language server: the main one, or Emmet beside it.
    Server,
    Check,
    Format,
}

/// The checkers and formatters the app installs for `language`; one that does both is listed for each.
pub(super) fn of(language: &Language) -> &'static [(Role, Tool)] {
    match language {
        Language::TypeScript => &[
            (Role::Check, Tool::Eslint),
            (Role::Check, Tool::Oxlint),
            (Role::Format, Tool::Prettier),
            (Role::Format, Tool::Oxfmt),
        ],
        Language::Python => &[(Role::Check, Tool::Ruff), (Role::Format, Tool::Ruff)],
        Language::Shell => &[(Role::Check, Tool::ShellCheck), (Role::Format, Tool::Shfmt)],
        Language::Css | Language::Html => &[
            (Role::Server, Tool::Emmet),
            (Role::Format, Tool::Prettier),
            (Role::Format, Tool::Oxfmt),
        ],
        Language::Yaml | Language::Json | Language::Markdown => {
            &[(Role::Format, Tool::Prettier), (Role::Format, Tool::Oxfmt)]
        }
        Language::Toml => &[(Role::Format, Tool::Oxfmt)],
        _ => &[],
    }
}

/// Whether `tool` serves every file of its language, configured or not.
pub(super) fn always(tool: Tool) -> bool {
    matches!(tool, Tool::Ruff | Tool::ShellCheck | Tool::Shfmt)
}

/// The folders from that of `file` up to `root`.
fn folders<'a>(file: &'a Path, root: &'a Path) -> impl Iterator<Item = &'a Path> {
    file.ancestors().skip(1).take_while(move |dir| dir.starts_with(root))
}

/// Whether `tool`, which has no server of its own, checks or formats `file` of the project at `root` in `language`.
fn uses(tool: Tool, language: &Language, file: &Path, root: &Path, choices: &Choices) -> bool {
    match tool {
        Tool::ShellCheck => !choices.unchecked(language),
        Tool::Shfmt => true,
        Tool::Prettier => choices.formatter(file, root, Some(language)) == Formatter::Prettier,
        // These have a slot of their own, which finds and installs them.
        _ => false,
    }
}

/// The places in a project's folder where it has the program of `tool` itself.
fn own_places(tool: Tool) -> &'static [&'static str] {
    match tool {
        Tool::Ruff => &[".venv/bin/ruff", "venv/bin/ruff"],
        Tool::Prettier => &["node_modules/.bin/prettier"],
        Tool::Oxlint => &["node_modules/.bin/oxlint"],
        Tool::Oxfmt => &["node_modules/.bin/oxfmt"],
        _ => &[],
    }
}

/// The program of `tool` that the project has itself in one of `folders`, the nearest first.
fn in_project<'a>(tool: Tool, folders: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    folders
        .flat_map(|dir| own_places(tool).iter().map(move |place| dir.join(place)))
        .find(|program| tool::is_executable(program))
}

impl Registry {
    /// The checkers and formatters that `file` of the trusted folder `trusted` asks for in `language` and that neither
    /// the project nor the PATH nor, in its pinned version, the tools folder has; those with a server of their own are
    /// looked for as such.
    pub fn missing_side_tools(
        &self,
        language: &Language,
        file: &Path,
        trusted: &Path,
        choices: &Choices,
    ) -> Vec<Install> {
        let mut missing = Vec::new();
        for (_, tool) in of(language) {
            let what = Install::Tool(*tool);
            if !missing.contains(&what)
                && uses(*tool, language, file, trusted, choices)
                && in_project(*tool, folders(file, trusted)).is_none()
                && self.on_path(*tool).is_none()
                && installed::pinned(&self.tools, *tool, None, None).is_none()
            {
                missing.push(what);
            }
        }
        missing
    }

    /// The tools the server of `language` runs itself that neither the PATH nor, in its pinned version, the tools folder
    /// has.
    pub fn missing_helpers(&self, language: &Language) -> Vec<Install> {
        helpers(language)
            .iter()
            .filter(|tool| self.on_path(**tool).is_none())
            .filter(|tool| installed::pinned(&self.tools, **tool, None, None).is_none())
            .map(|tool| Install::Tool(*tool))
            .collect()
    }

    /// The server the checker or formatter `language` is itself, for the project at `root` in the trusted folder
    /// `trusted`: the project's own, then the one on the PATH, then the app's.
    pub(super) fn side_server(
        &self,
        language: &Language,
        tool: Tool,
        root: &Path,
        trusted: &Path,
    ) -> Result<Launch, NotFound> {
        let args: &[&str] = match language {
            Language::Ruff => &["server"],
            _ => &["--lsp"],
        };
        let up = root.ancestors().take_while(|dir| dir.starts_with(trusted));
        let own = in_project(tool, up).map(|program| (program, Source::Project));
        if let Some((program, source)) = own.or_else(|| Some((self.on_path(tool)?, Source::Path))) {
            return Ok(Registry::launch(language.clone(), program, args, source));
        }
        let name = Path::new(tool.pin().program)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(tool.pin().program);
        self.ours(language, tool, (name, args), root)
            .map_err(|missing| NotFound {
                program: tool.pin().name.to_string(),
                ..missing
            })
    }

    /// The program of `tool` on the PATH.
    pub(super) fn on_path(&self, tool: Tool) -> Option<PathBuf> {
        let name = Path::new(tool.pin().program).file_name()?.to_str()?;
        tool::which(name, self.path())
    }
}

/// The tools the server of `language` runs itself.
pub fn helpers(language: &Language) -> &'static [Tool] {
    match language {
        Language::Shell => &[Tool::ShellCheck, Tool::Shfmt],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use ide_process::Supervisor;
    use ide_project::prettier::FormatterChoice;

    use super::*;
    use crate::choices::CheckerChoice;
    use crate::installed::tests::{put, script};

    struct Project {
        dir: ide_core::testing::Scratch,
        registry: Registry,
    }

    fn project(files: &[&str]) -> Project {
        let dir = ide_core::testing::scratch("lsp-side");
        for file in files {
            script(&dir.join("project").join(file), "");
        }
        let env = vec![("PATH".to_string(), dir.join("path").display().to_string())];
        let registry = Registry::with_tools(&Supervisor::new(), env, dir.join("tools"));
        Project { dir, registry }
    }

    impl Project {
        fn missing(&self, language: &Language, file: &str) -> Vec<Install> {
            let root = self.dir.join("project");
            self.registry
                .missing_side_tools(language, &root.join(file), &root, &Choices::default())
        }
    }

    #[test]
    fn shell_scripts_get_their_tools_without_a_configuration() {
        let project = project(&["b.sh"]);
        assert_eq!(
            project.missing(&Language::Shell, "b.sh"),
            [Install::Tool(Tool::ShellCheck), Install::Tool(Tool::Shfmt)]
        );
        assert_eq!(project.registry.missing_helpers(&Language::Shell).len(), 2);
        assert_eq!(project.registry.missing_helpers(&Language::Python), []);
        let off = Choices {
            checkers: BTreeMap::from([("Shell".to_string(), CheckerChoice::Off)]),
            ..Choices::default()
        };
        let root = project.dir.join("project");
        let missing = project
            .registry
            .missing_side_tools(&Language::Shell, &root.join("b.sh"), &root, &off);
        assert_eq!(missing, [Install::Tool(Tool::Shfmt)]);
        put(&project.dir.join("tools"), Tool::ShellCheck, "");
        script(&project.dir.join("path/shfmt"), "");
        assert_eq!(project.missing(&Language::Shell, "b.sh"), []);
    }

    #[test]
    fn a_checker_with_a_server_comes_from_the_project_then_the_path_then_the_tools_folder() {
        let project = project(&["svc/.venv/bin/ruff", "svc/app/a.py", "other/b.py"]);
        let root = project.dir.join("project");
        let find = |at: &Path| project.registry.find(&Language::Ruff, at, &root);
        let own = find(&root.join("svc")).unwrap();
        assert_eq!(
            (own.program, own.source),
            (root.join("svc/.venv/bin/ruff"), Source::Project)
        );
        assert_eq!(own.args, ["server"]);
        let missing = find(&root).unwrap_err();
        assert_eq!(missing.program, "Ruff");
        assert_eq!(missing.installable(), Some(Install::Tool(Tool::Ruff)));
        put(&project.dir.join("tools"), Tool::Ruff, "");
        assert_eq!(find(&root).unwrap().source, Source::Tools);
        script(&project.dir.join("path/ruff"), "");
        assert_eq!(find(&root).unwrap().source, Source::Path);
    }

    #[test]
    fn prettier_is_missing_only_where_it_formats() {
        let project = project(&[
            "plain/a.ts",
            "pretty/.prettierrc",
            "pretty/data.json",
            "local/.prettierrc",
            "local/node_modules/.bin/prettier",
            "local/data.json",
        ]);
        let prettier = [Install::Tool(Tool::Prettier)];
        assert_eq!(project.missing(&Language::TypeScript, "plain/a.ts"), []);
        assert_eq!(project.missing(&Language::Json, "pretty/data.json"), prettier);
        assert_eq!(project.missing(&Language::Json, "local/data.json"), []);
    }

    #[test]
    fn markdown_gets_prettier_unless_the_user_chose_the_server() {
        let project = project(&["README.md"]);
        let root = project.dir.join("project");
        assert_eq!(
            project.missing(&Language::Markdown, "README.md"),
            [Install::Tool(Tool::Prettier)]
        );
        let server = Choices {
            formatters: BTreeMap::from([("Markdown".to_string(), FormatterChoice::Server)]),
            ..Choices::default()
        };
        let missing = project
            .registry
            .missing_side_tools(&Language::Markdown, &root.join("README.md"), &root, &server);
        assert_eq!(missing, []);
    }
}
