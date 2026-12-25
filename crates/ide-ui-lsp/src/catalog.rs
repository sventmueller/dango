//! The languages of installed packages and the servers for them (E549): which file is in which, after the user's own
//! servers and the built-in languages, which keep their files.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use ide_core::settings::Settings;
use ide_extensions::{ExtensionId, Package, Support};
use ide_lsp::{CustomServer, Language, PackagedServer};
use regex::{Regex, RegexBuilder};

use crate::keys::{EXTENSION_LANGUAGES, EXTENSION_SERVER_CHOICE};

/// The most memory a package's pattern for first lines may take once compiled.
const LARGEST_PATTERN: usize = 1 << 20;

/// The server to start where a package brings several for the same language, by the package's id; without an entry
/// they all start, as they complete each other.
const PREFERRED: &[(&str, &str)] = &[
    ("elixir", "elixir-ls"),
    ("erlang", "erlang-ls"),
    ("kotlin", "kotlin-lsp"),
];

/// A server for a language and the protocol's id it knows the language by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Served {
    pub(crate) server: Arc<PackagedServer>,
    pub(crate) language_id: String,
}

/// A language of a package.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub(crate) package: Package,
    pub(crate) language: ide_extensions::Language,
    first_line: Option<Regex>,
    pub(crate) servers: Vec<Served>,
    /// The ids of all servers there are for it, whichever start.
    pub(crate) offered: Vec<String>,
}

/// What the user set for the languages of packages.
#[derive(Debug, Default)]
pub(crate) struct Wishes {
    /// The servers to use, by language.
    pub(crate) servers: BTreeMap<String, Vec<String>>,
    /// The languages that go before the built-in ones.
    pub(crate) first: Vec<String>,
}

impl Wishes {
    pub(crate) fn of(settings: &Settings) -> Wishes {
        Wishes {
            servers: settings.get(&EXTENSION_SERVER_CHOICE),
            first: settings.get(&EXTENSION_LANGUAGES),
        }
    }
}

impl Entry {
    /// The name its snippets go by, and the id servers know it by unless its package gives another.
    pub(crate) fn lower_name(&self) -> String {
        self.language.name.to_lowercase()
    }

    /// Its main server as other parts of the crate name languages.
    pub(crate) fn main(&self) -> Option<(Language, String)> {
        let served = self.servers.first()?;
        Some((Language::Packaged(served.server.clone()), served.language_id.clone()))
    }

    /// The servers beside the main one.
    pub(crate) fn beside(&self) -> Vec<(Language, String)> {
        let beside = self.servers.iter().skip(1);
        beside
            .map(|served| (Language::Packaged(served.server.clone()), served.language_id.clone()))
            .collect()
    }

    /// Whether the app serves all files of it itself.
    pub(crate) fn is_built_in(&self, custom: &[Arc<CustomServer>]) -> bool {
        let suffixes = &self.language.path_suffixes;
        !suffixes.is_empty()
            && suffixes.iter().all(|suffix| {
                let names = [suffix.clone(), format!("x.{suffix}")];
                names
                    .iter()
                    .any(|name| Language::detect(Path::new(name), custom).is_some())
            })
    }
}

/// The languages of the packages that are switched on.
#[derive(Debug, Default)]
pub(crate) struct Catalog {
    packages: Vec<Package>,
    entries: Vec<Entry>,
    first: Vec<String>,
}

impl Catalog {
    /// Reads the languages of `packages` from the disk.
    pub(crate) fn read(packages: &[Package], wishes: Wishes) -> Catalog {
        let mut packages = packages.to_vec();
        packages.sort_by(|one, other| one.manifest().id.cmp(&other.manifest().id));
        let entries = packages
            .iter()
            .flat_map(|package| languages(package).into_iter().map(move |language| (package, language)))
            .map(|(package, language)| Entry {
                first_line: language.first_line_pattern.as_deref().and_then(pattern),
                servers: chosen(&packages, package, &language.name, wishes.servers.get(&language.name)),
                offered: servers(&packages, package, &language.name)
                    .into_iter()
                    .map(|served| served.server.server.clone())
                    .collect(),
                package: package.clone(),
                language,
            })
            .collect();
        Catalog {
            packages,
            entries,
            first: wishes.first,
        }
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether the user wants the language `name` before the built-in ones.
    pub(crate) fn goes_first(&self, name: &str) -> bool {
        self.first.iter().any(|first| first == name)
    }

    /// The built-in language of `path` or the one of the user's own server, unless a package's goes before it.
    pub(crate) fn built_in(&self, path: &Path, custom: &[Arc<CustomServer>]) -> Option<(Language, String)> {
        let found = Language::detect(path, custom)?;
        let is_own = matches!(found.0, Language::Custom(_));
        let is_replaced = || {
            self.language_of(path, None)
                .is_some_and(|entry| self.goes_first(&entry.language.name))
        };
        (is_own || !is_replaced()).then_some(found)
    }

    /// The package `server` is from.
    pub(crate) fn package_of(&self, server: &PackagedServer) -> Option<&Package> {
        self.packages.iter().find(|package| {
            let manifest = package.manifest();
            manifest.id.as_str() == server.extension && manifest.version.as_str() == server.version
        })
    }

    /// The name of the package `id` as users read it.
    pub(crate) fn name_of(&self, id: &ExtensionId) -> String {
        let package = self.packages.iter().find(|package| package.manifest().id == *id);
        package.map_or_else(|| id.as_str().to_owned(), |package| package.manifest().name.clone())
    }

    /// The language of the file `path`: the one with the longest fitting end of its name, else the one whose pattern
    /// fits `first_line`.
    pub(crate) fn language_of(&self, path: &Path, first_line: Option<&str>) -> Option<&Entry> {
        let name = path.file_name()?.to_str()?;
        let mut best: Option<(usize, &Entry)> = None;
        for entry in &self.entries {
            let fitting = entry
                .language
                .path_suffixes
                .iter()
                .filter(|suffix| ends_in(name, suffix));
            if let Some(length) = fitting.map(String::len).max()
                && best.is_none_or(|(longest, _)| length > longest)
            {
                best = Some((length, entry));
            }
        }
        best.map(|(_, entry)| entry).or_else(|| {
            let line = first_line?;
            self.entries
                .iter()
                .find(|entry| entry.first_line.as_ref().is_some_and(|line_of| line_of.is_match(line)))
        })
    }
}

fn languages(package: &Package) -> Vec<ide_extensions::Language> {
    let id = package.manifest().id.as_str();
    match package.languages() {
        Ok(read) => {
            for problem in &read.problems {
                ide_core::diag::report(
                    "a language of an extension",
                    format!("{id}, {}: {}", problem.file, problem.why),
                );
            }
            read.items
        }
        Err(error) => {
            ide_core::diag::report("the languages of an extension", format!("{id}: {error}"));
            Vec::new()
        }
    }
}

fn pattern(text: &str) -> Option<Regex> {
    let built = RegexBuilder::new(text).size_limit(LARGEST_PATTERN).build();
    built
        .inspect_err(|error| ide_core::diag::report("a language's pattern for first lines", error))
        .ok()
}

/// Whether the file `name` is called `suffix` or ends in it after a dot.
fn ends_in(name: &str, suffix: &str) -> bool {
    let Some(start) = name.len().checked_sub(suffix.len()) else {
        return false;
    };
    !suffix.is_empty()
        && name.is_char_boundary(start)
        && name[start..].eq_ignore_ascii_case(suffix)
        && (start == 0 || name[..start].ends_with('.'))
}

/// The servers for the language `name` of the package `own`, its own before those of other packages.
fn servers(packages: &[Package], own: &Package, name: &str) -> Vec<Served> {
    let id = &own.manifest().id;
    let others = packages.iter().filter(|package| package.manifest().id != *id);
    std::iter::once(own)
        .chain(others)
        .flat_map(|package| servers_in(package, name))
        .collect()
}

/// Those of [`servers`] to start: the user's `choice`, else all but those another of the same package stands for.
fn chosen(packages: &[Package], own: &Package, name: &str, choice: Option<&Vec<String>>) -> Vec<Served> {
    let mut all = servers(packages, own, name);
    if let Some(choice) = choice {
        let place = |served: &Served| choice.iter().position(|server| *server == served.server.server);
        all.retain(|served| place(served).is_some());
        all.sort_by_key(place);
        return all;
    }
    for (package, preferred) in PREFERRED {
        let is_theirs = |served: &Served| served.server.extension == *package;
        let is_preferred = |served: &Served| is_theirs(served) && served.server.server == *preferred;
        if all.iter().any(is_preferred) {
            all.retain(|served| !is_theirs(served) || is_preferred(served));
        }
    }
    all
}

/// The servers of `package` for the language `name`, if the app can run its code.
fn servers_in(package: &Package, name: &str) -> Vec<Served> {
    let manifest = package.manifest();
    if package.code_file().is_none() || package.support() != Support::Works {
        return Vec::new();
    }
    manifest
        .language_servers
        .iter()
        .filter(|(_, server)| server.languages.iter().any(|language| language == name))
        .map(|(id, server)| Served {
            server: Arc::new(PackagedServer {
                extension: manifest.id.as_str().to_owned(),
                version: manifest.version.as_str().to_owned(),
                server: id.clone(),
                language: server.languages.first().map_or(name, String::as_str).to_owned(),
            }),
            language_id: match server.language_ids.get(name) {
                Some(id) => id.clone(),
                None => name.to_lowercase(),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests;
