//! The checkers without a server of their own (E547): SwiftLint, PHPStan, markdownlint, golangci-lint and Stylelint. They
//! run after a file was saved, in trusted folders and only where the project configures them, with the program of the
//! project or of the PATH; nothing here is downloaded. [`place`] tells where one runs for a file, [`Runs`] keeps one run
//! per project and tool at a time, [`run`] runs it, and what it prints is untrusted: read within limits and shown as
//! text only.
//!
//! What the tools answer was checked against their documentation and recorded from them (A3 in docs/phase-37.md).

mod parse;
mod positions;
mod run;
mod runs;

use std::fs;
use std::path::{Path, PathBuf};

use ide_process::tool;

use crate::language::Language;

pub use run::{Ran, run};
pub use runs::{Findings, Job, Runs, Stand};

/// A checker without a server of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Linter {
    SwiftLint,
    PhpStan,
    Markdownlint,
    GolangciLint,
    Stylelint,
}

impl Linter {
    /// The one that checks files in `language`.
    pub fn of(language: &Language) -> Option<Linter> {
        Some(match language {
            Language::Swift => Linter::SwiftLint,
            Language::Php => Linter::PhpStan,
            Language::Markdown => Linter::Markdownlint,
            Language::Go => Linter::GolangciLint,
            Language::Css => Linter::Stylelint,
            _ => return None,
        })
    }

    /// The language it checks, whose setting `checker` switches it off.
    pub fn language(self) -> Language {
        match self {
            Linter::SwiftLint => Language::Swift,
            Linter::PhpStan => Language::Php,
            Linter::Markdownlint => Language::Markdown,
            Linter::GolangciLint => Language::Go,
            Linter::Stylelint => Language::Css,
        }
    }

    /// Its name as users read it.
    pub fn name(self) -> &'static str {
        match self {
            Linter::SwiftLint => "SwiftLint",
            Linter::PhpStan => "PHPStan",
            Linter::Markdownlint => "markdownlint",
            Linter::GolangciLint => "golangci-lint",
            Linter::Stylelint => "Stylelint",
        }
    }

    /// The command the user installs it with.
    pub fn hint(self) -> &'static str {
        match self {
            Linter::SwiftLint => "brew install swiftlint",
            Linter::PhpStan => "composer require --dev phpstan/phpstan",
            Linter::Markdownlint => "npm install --save-dev markdownlint-cli2",
            Linter::GolangciLint => "brew install golangci-lint",
            Linter::Stylelint => "npm install --save-dev stylelint",
        }
    }

    /// Whether a run checks the whole project, as a change of one file moves findings in others.
    fn whole_project(self) -> bool {
        matches!(self, Linter::PhpStan | Linter::GolangciLint)
    }

    /// Whether its program is a script for node.
    pub fn runs_on_node(self) -> bool {
        matches!(self, Linter::Markdownlint | Linter::Stylelint)
    }

    /// The files that configure it in a folder.
    fn configs(self) -> &'static [&'static str] {
        match self {
            Linter::SwiftLint => &[".swiftlint.yml"],
            Linter::PhpStan => &["phpstan.neon", "phpstan.neon.dist", "phpstan.dist.neon"],
            Linter::Markdownlint => &[
                ".markdownlint-cli2.jsonc",
                ".markdownlint-cli2.yaml",
                ".markdownlint-cli2.cjs",
                ".markdownlint-cli2.mjs",
                ".markdownlint.jsonc",
                ".markdownlint.json",
                ".markdownlint.yaml",
                ".markdownlint.yml",
                ".markdownlint.cjs",
                ".markdownlint.mjs",
                ".markdownlintrc",
            ],
            Linter::GolangciLint => &[".golangci.yml", ".golangci.yaml", ".golangci.toml", ".golangci.json"],
            Linter::Stylelint => &[
                "stylelint.config.js",
                "stylelint.config.mjs",
                "stylelint.config.cjs",
                "stylelint.config.ts",
                "stylelint.config.mts",
                "stylelint.config.cts",
                ".stylelintrc",
                ".stylelintrc.js",
                ".stylelintrc.mjs",
                ".stylelintrc.cjs",
                ".stylelintrc.json",
                ".stylelintrc.yml",
                ".stylelintrc.yaml",
            ],
        }
    }

    /// The file that configures it in `dir`.
    fn config_in(self, dir: &Path) -> Option<PathBuf> {
        let file = self.configs().iter().map(|name| dir.join(name)).find(|f| f.is_file());
        if file.is_some() || self != Linter::Stylelint {
            return file;
        }
        let package = dir.join("package.json");
        if !package.is_file() {
            return None;
        }
        let parsed: serde_json::Value = fs::read(&package)
            .and_then(|text| serde_json::from_slice(&text).map_err(Into::into))
            .inspect_err(|error| ide_core::diag::report("looking for Stylelint's settings in package.json", error))
            .ok()?;
        parsed.get("stylelint").map(|_| package)
    }

    /// Its programs, the preferred first: where a project's folder has it, and its name on the PATH.
    fn programs(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Linter::SwiftLint => &[("Pods/SwiftLint/swiftlint", "swiftlint")],
            Linter::PhpStan => &[("vendor/bin/phpstan", "phpstan")],
            Linter::Markdownlint => &[
                ("node_modules/.bin/markdownlint-cli2", MARKDOWNLINT_CLI2),
                ("node_modules/.bin/markdownlint", "markdownlint"),
            ],
            Linter::GolangciLint => &[("bin/golangci-lint", "golangci-lint")],
            Linter::Stylelint => &[("node_modules/.bin/stylelint", "stylelint")],
        }
    }

    /// The program for `file` of the project at `root`: the project's nearest, else the one on `path`.
    fn program(self, file: &Path, root: &Path, path: Option<&str>) -> Option<PathBuf> {
        let own = folders(file, root).find_map(|dir| {
            self.programs()
                .iter()
                .map(|(place, _)| dir.join(place))
                .find(|program| tool::is_executable(program))
        });
        own.or_else(|| self.programs().iter().find_map(|(_, name)| tool::which(name, path)))
    }
}

/// The program of markdownlint that also reads its own configuration files.
const MARKDOWNLINT_CLI2: &str = "markdownlint-cli2";

/// Where a checker runs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub linter: Linter,
    /// The folder it runs in.
    pub dir: PathBuf,
}

/// The folders from that of `file` up to `root`, the nearest first.
fn folders<'a>(file: &'a Path, root: &'a Path) -> impl Iterator<Item = &'a Path> {
    file.ancestors().skip(1).take_while(move |dir| dir.starts_with(root))
}

/// Where `linter` runs for `file` of the project at `root`, and the file that configures it there; `None` where the
/// project does not configure it. Reads the disk.
pub fn place(linter: Linter, file: &Path, root: &Path) -> Option<(Place, PathBuf)> {
    let configured = |dir: &Path| linter.config_in(dir).map(|config| (dir.to_path_buf(), config));
    let (dir, config) = match linter {
        // It checks the packages of a module and looks for its configuration from there upwards.
        Linter::GolangciLint => {
            let module = folders(file, root).find(|dir| dir.join("go.mod").is_file())?;
            let config = module
                .ancestors()
                .take_while(|dir| dir.starts_with(root))
                .find_map(|dir| linter.config_in(dir))?;
            (module.to_path_buf(), config)
        }
        Linter::PhpStan => folders(file, root).find_map(configured)?,
        // These read the configurations nested below the folder they run in themselves.
        Linter::SwiftLint | Linter::Markdownlint | Linter::Stylelint => {
            folders(file, root).filter_map(configured).last()?
        }
    };
    Some((Place { linter, dir }, config))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::tests::script;

    fn project(files: &[(&str, &str)]) -> ide_core::testing::Scratch {
        let root = ide_core::testing::scratch("checks");
        for (path, text) in files {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        root
    }

    #[test]
    fn a_checker_runs_only_where_the_project_configures_it() {
        let root = project(&[
            (".swiftlint.yml", ""),
            ("App/.swiftlint.yml", ""),
            ("php/a/phpstan.neon.dist", ""),
            ("php/phpstan.neon", ""),
            ("web/package.json", r#"{"stylelint":{}}"#),
            ("plain/package.json", "{}"),
        ]);
        let of = |linter, file: &str| place(linter, &root.join(file), &root).map(|(place, config)| (place.dir, config));
        assert_eq!(
            of(Linter::SwiftLint, "App/Sources/a.swift"),
            Some((root.to_path_buf(), root.join(".swiftlint.yml"))),
            "the topmost, which reads the nested one"
        );
        assert_eq!(
            of(Linter::PhpStan, "php/a/src/x.php"),
            Some((root.join("php/a"), root.join("php/a/phpstan.neon.dist")))
        );
        assert_eq!(
            of(Linter::Stylelint, "web/src/a.css"),
            Some((root.join("web"), root.join("web/package.json")))
        );
        assert_eq!(of(Linter::Stylelint, "plain/a.css"), None);
        assert_eq!(of(Linter::Markdownlint, "README.md"), None);
    }

    #[test]
    fn golangci_lint_runs_in_the_module_of_the_file() {
        let root = project(&[(".golangci.yml", ""), ("svc/go.mod", ""), ("svc/cmd/main.go", "")]);
        let of = |file: &str| place(Linter::GolangciLint, &root.join(file), &root);
        let (place, config) = of("svc/cmd/main.go").unwrap();
        assert_eq!((place.dir, config), (root.join("svc"), root.join(".golangci.yml")));
        assert_eq!(of("loose.go"), None, "no module");
    }

    #[test]
    fn the_projects_program_wins_over_the_path() {
        let root = project(&[]);
        script(&root.join("path/markdownlint"), "");
        script(&root.join("path/markdownlint-cli2"), "");
        let path = root.join("path").display().to_string();
        let of = |file: &str| Linter::Markdownlint.program(&root.join(file), &root, Some(&path));
        assert_eq!(of("docs/a.md"), Some(root.join("path/markdownlint-cli2")));
        script(&root.join("docs/node_modules/.bin/markdownlint"), "");
        assert_eq!(of("docs/a.md"), Some(root.join("docs/node_modules/.bin/markdownlint")));
        assert_eq!(Linter::PhpStan.program(&root.join("a.php"), &root, Some(&path)), None);
    }

    #[test]
    fn every_checker_belongs_to_the_language_that_can_switch_it_off() {
        for language in crate::language::BUILT_IN {
            if let Some(linter) = Linter::of(&language) {
                assert_eq!(linter.language(), language);
                assert!(!crate::choices::checkers(&language).is_empty());
            }
        }
    }
}
