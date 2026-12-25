//! A package in a folder: what it brings, read when asked for, and the check it passes before it is installed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_theme::Theme;

use crate::error::Error;
use crate::files;
use crate::icons::{self, IconTheme};
use crate::id::ExtensionId;
use crate::kind::{Kind, Support};
#[cfg(feature = "languages")]
use crate::languages::{self, Language};
use crate::license::License;
use crate::manifest::Manifest;

/// A package's code, which its author builds.
const CODE: &str = "extension.wasm";

/// A package on this Mac. While one from the store is held, its files stay, even after another version took its place.
#[derive(Debug, Clone)]
pub struct Package {
    root: PathBuf,
    manifest: Manifest,
    license: License,
    has_code: bool,
    /// What tells the store that this version is in use.
    lease: Option<Arc<()>>,
}

/// What was read of one kind of content, and which files of it could not be.
#[derive(Debug, Clone, PartialEq)]
pub struct Read<T> {
    pub items: Vec<T>,
    pub problems: Vec<Problem>,
}

/// A file of a package that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// As the package names it.
    pub file: String,
    pub why: String,
}

/// A colour theme and the file it is from.
#[derive(Debug, Clone, PartialEq)]
pub struct PackagedTheme {
    /// Its full path.
    pub file: PathBuf,
    pub theme: Theme,
}

impl Package {
    /// The package in the folder `root`. `known` is the id it was asked for by, which an older one lacks.
    pub fn read(root: &Path, known: Option<&ExtensionId>) -> Result<Package, Error> {
        Ok(Package {
            manifest: Manifest::read(root, known)?,
            license: License::of(root)?,
            has_code: root.join(CODE).is_file(),
            root: root.to_path_buf(),
            lease: None,
        })
    }

    pub(crate) fn leased(mut self, lease: Arc<()>) -> Package {
        self.lease = Some(lease);
        self
    }

    /// The folder with its files.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn license(&self) -> &License {
        &self.license
    }

    /// Whether it brings code of its own, which finds and loads language servers (E551). Nothing asks for rights before
    /// that code runs, so a page says it at once.
    pub fn carries_code(&self) -> bool {
        self.has_code || self.manifest.code.is_some()
    }

    /// Whether the app can use its format and its code.
    pub fn support(&self) -> Support {
        self.manifest.support()
    }

    /// The kinds of content it brings, also those no app uses ([`Kind::is_used`]).
    pub fn contents(&self) -> Result<BTreeSet<Kind>, Error> {
        let manifest = &self.manifest;
        let mut kinds = manifest.others.clone();
        for (kind, there) in [
            (Kind::Themes, !self.theme_files()?.is_empty()),
            (Kind::IconThemes, !self.icon_theme_files()?.is_empty()),
            (Kind::Snippets, !self.snippet_files()?.is_empty()),
            (Kind::Languages, !self.language_folders()?.is_empty()),
            (Kind::Grammars, !manifest.grammars.is_empty()),
            (Kind::LanguageServers, !manifest.language_servers.is_empty()),
        ] {
            if there {
                kinds.insert(kind);
            }
        }
        Ok(kinds)
    }

    /// Its colour themes, one file often with several, each file by its full path.
    pub fn themes(&self) -> Result<Read<PackagedTheme>, Error> {
        Ok(self.gather(self.theme_files()?, |file| {
            let text = files::read_text(&self.root, file)?;
            let themes = ide_theme::themes(&text).map_err(|error| Error::Manifest(error.to_string()))?;
            let packaged = |theme| PackagedTheme {
                file: self.root.join(file),
                theme,
            };
            Ok(themes.into_iter().map(packaged).collect())
        }))
    }

    /// Its icon themes.
    pub fn icon_themes(&self) -> Result<Read<IconTheme>, Error> {
        Ok(self.gather(self.icon_theme_files()?, |file| {
            let text = files::read_text(&self.root, file)?;
            icons::read(&text, &self.root).map_err(|error| Error::Manifest(error.to_string()))
        }))
    }

    /// Its files with snippets, by their full path; what is in them is read when it is asked for.
    #[cfg(feature = "languages")]
    pub fn snippets(&self) -> Result<Read<PathBuf>, Error> {
        Ok(self.gather(self.snippet_files()?, |file| {
            let text = files::read_text(&self.root, file)?;
            let count = ide_snippets::count(&text).map_err(|error| Error::Manifest(error.to_string()))?;
            Ok(if count > 0 { vec![self.root.join(file)] } else { vec![] })
        }))
    }

    /// Its languages.
    #[cfg(feature = "languages")]
    pub fn languages(&self) -> Result<Read<Language>, Error> {
        Ok(self.gather(self.language_folders()?, |folder| {
            Ok(vec![languages::read(&self.root, folder)?])
        }))
    }

    /// The built grammar called `name`, if the package holds it.
    #[cfg(feature = "languages")]
    pub fn grammar_file(&self, name: &str) -> Option<PathBuf> {
        let path = self.root.join(files::inside(&format!("grammars/{name}.wasm"))?);
        path.is_file().then_some(path)
    }

    /// The package's built code, if the package holds it.
    #[cfg(feature = "languages")]
    pub fn code_file(&self) -> Option<PathBuf> {
        self.has_code.then(|| self.root.join(CODE))
    }

    /// Reads `paths` with `read`; one that fails is told among the problems and does not cost the others.
    fn gather<T>(&self, paths: Named, read: impl Fn(&Path) -> Result<Vec<T>, Error>) -> Read<T> {
        let mut all = Read {
            items: Vec::new(),
            problems: Vec::new(),
        };
        for name in paths {
            let found = match files::inside(&name) {
                Some(path) => read(&path),
                None => Err(Error::Refused("the file lies outside the package".into())),
            };
            match found {
                Ok(items) => all.items.extend(items),
                Err(error) => all.problems.push(Problem {
                    file: name,
                    why: error.to_string(),
                }),
            }
        }
        all
    }

    fn theme_files(&self) -> Result<Named, Error> {
        self.named(&self.manifest.themes, "themes", is_json)
    }

    fn icon_theme_files(&self) -> Result<Named, Error> {
        self.named(&self.manifest.icon_themes, "icon_themes", is_json)
    }

    fn snippet_files(&self) -> Result<Named, Error> {
        self.named(&self.manifest.snippets, "snippets", is_json)
    }

    fn language_folders(&self) -> Result<Named, Error> {
        self.named(&self.manifest.languages, "languages", |path| {
            self.root.join(path).join("config.toml").is_file()
        })
    }

    /// The files the manifest names, else those in the folder they belong in, as an author's own folder leaves them out.
    fn named(&self, names: &[String], folder: &str, wanted: impl Fn(&Path) -> bool) -> Result<Named, Error> {
        if !names.is_empty() {
            return Ok(names.to_vec());
        }
        let found = files::listed(&self.root, folder, wanted)?;
        Ok(found.iter().map(|path| path.to_string_lossy().into_owned()).collect())
    }

    /// Fails unless the app can use something of the package: a file that reads, not only one that is named.
    pub(crate) fn check(&self) -> Result<(), Error> {
        let (themes, icons) = (self.themes()?, self.icon_themes()?);
        let mut usable = !themes.items.is_empty() || !icons.items.is_empty();
        let mut problems = themes.problems;
        problems.extend(icons.problems);
        let mut unbuilt = Vec::new();
        if cfg!(feature = "languages") {
            usable |= self.check_languages(&mut problems, &mut unbuilt)?;
        }
        if usable {
            return Ok(());
        }
        if let Some(problem) = problems.first() {
            return Err(Error::Unreadable(format!("{}: {}", problem.file, problem.why)));
        }
        if !unbuilt.is_empty() {
            return Err(Error::NotBuilt(unbuilt));
        }
        Err(Error::NothingUsable(self.contents()?.into_iter().collect()))
    }

    /// Whether a snippet, a language with its built grammar or a server's code is there; what is broken goes to
    /// `problems`, what is not built to `unbuilt`.
    #[cfg(feature = "languages")]
    fn check_languages(&self, problems: &mut Vec<Problem>, unbuilt: &mut Vec<String>) -> Result<bool, Error> {
        let (snippets, languages) = (self.snippets()?, self.languages()?);
        let mut usable = !snippets.items.is_empty();
        problems.extend(snippets.problems);
        problems.extend(languages.problems);
        for language in &languages.items {
            match &language.grammar {
                Some(grammar) if self.grammar_file(grammar).is_none() => {
                    unbuilt.push(format!("grammars/{grammar}.wasm"));
                }
                _ => usable = true,
            }
        }
        if !self.manifest.language_servers.is_empty() {
            if self.has_code {
                usable = true;
            } else {
                unbuilt.push(CODE.to_string());
            }
        }
        Ok(usable)
    }

    #[cfg(not(feature = "languages"))]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the same signature as with the feature `languages`"
    )]
    fn check_languages(&self, _: &mut Vec<Problem>, _: &mut Vec<String>) -> Result<bool, Error> {
        Ok(false)
    }
}

/// Files of a package as it names them.
type Named = Vec<String>;

fn is_json(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{ICONS, THEME, folder};

    #[test]
    fn a_mixed_package_brings_its_parts() {
        let dir = folder(&[
            (
                "extension.toml",
                "id = \"dusk\"\nname = \"Dusk\"\nversion = \"1.0.0\"\nthemes = [\"themes/dusk.json\", \"themes/lost.json\", \
                 \"../../x.json\"]\n[context_servers.dusk]\n[language_servers.dusk]\n[lib]\nversion = \"0.7.0\"\n",
            ),
            ("themes/dusk.json", THEME),
            ("icon_themes/dusk.json", ICONS),
            ("LICENSE", "MIT\nPermission is hereby granted, free of charge"),
        ]);
        let package = Package::read(&dir, None).unwrap();
        let expected = [
            Kind::Themes,
            Kind::IconThemes,
            Kind::LanguageServers,
            Kind::ContextServers,
        ];
        assert_eq!(package.contents().unwrap(), BTreeSet::from(expected));
        let themes = package.themes().unwrap();
        assert_eq!(themes.items.len(), 2);
        assert_eq!(themes.items[0].theme.name, "Dusk Dark");
        assert!(themes.items[0].file.is_file(), "a later launch opens it from anywhere");
        assert_eq!(themes.problems.len(), 2, "one is not there and one lies outside");
        assert_eq!(package.icon_themes().unwrap().items.len(), 1);
        assert_eq!(package.license(), &License::Named("MIT"));
        assert!(package.carries_code());
        package.check().unwrap();
    }

    #[test]
    fn a_package_with_nothing_to_use_says_why() {
        let head = "id = \"a\"\nname = \"A\"\nversion = \"1\"\n";
        let check = |files: &[(&str, &str)]| Package::read(&folder(files), None).unwrap().check().unwrap_err();
        let context = format!("{head}[context_servers.a]\n");
        assert!(
            matches!(check(&[("extension.toml", &context)]), Error::NothingUsable(kinds) if kinds == [Kind::ContextServers])
        );
        let broken = check(&[("extension.toml", head), ("themes/a.json", "{")]);
        assert!(
            matches!(&broken, Error::Unreadable(why) if why.starts_with("themes/a.json")),
            "{broken}"
        );
    }

    #[cfg(not(feature = "languages"))]
    #[test]
    fn without_languages_a_package_of_snippets_has_nothing_to_use() {
        let head = "id = \"a\"\nname = \"A\"\nversion = \"1\"\nsnippets = \"snippets/rust.json\"\n";
        let dir = folder(&[
            ("extension.toml", head),
            ("snippets/rust.json", r#"{"a": {"body": "x"}}"#),
        ]);
        let error = Package::read(&dir, None).unwrap().check().unwrap_err();
        assert!(matches!(error, Error::NothingUsable(kinds) if kinds == [Kind::Snippets]));
    }

    #[cfg(feature = "languages")]
    #[test]
    fn a_language_from_its_sources_needs_its_built_grammar() {
        let files = [
            (
                "extension.toml",
                "id = \"birch\"\nname = \"Birch\"\nversion = \"1\"\n[grammars.birch]\nrev = \"a\"\n",
            ),
            ("languages/birch/config.toml", "name = \"Birch\"\ngrammar = \"birch\"\n"),
        ];
        let dir = folder(&files);
        let package = Package::read(&dir, None).unwrap();
        assert!(matches!(package.check(), Err(Error::NotBuilt(files)) if files == ["grammars/birch.wasm"]));
        std::fs::create_dir(dir.join("grammars")).unwrap();
        std::fs::write(dir.join("grammars/birch.wasm"), "\0asm").unwrap();
        package.check().unwrap();
        assert_eq!(package.languages().unwrap().items[0].name, "Birch");
        assert!(package.grammar_file("birch").is_some() && package.grammar_file("../../x").is_none());
    }

    #[cfg(feature = "languages")]
    #[test]
    fn snippets_are_read_by_file() {
        let head = "id = \"a\"\nname = \"A\"\nversion = \"1\"\nsnippets = \"./snippets/rust.json\"\n";
        let dir = folder(&[
            ("extension.toml", head),
            ("snippets/rust.json", r#"{"a": {"body": "x"}}"#),
        ]);
        let package = Package::read(&dir, None).unwrap();
        package.check().unwrap();
        assert_eq!(package.snippets().unwrap().items.len(), 1);
    }
}
