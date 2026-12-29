//! What the servers found in a project-wide symbol search: put together, ordered and cut.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ide_agent_core::language::LanguageError;

use super::failed;
use crate::symbol_search::{is_dependency, rank};
use crate::{Error, ProjectSymbol, Server, uri};

/// Symbols one answer lists at most.
const LIMIT: usize = 100;

/// A symbol a search found, with the server that knows more about it.
#[derive(Clone)]
pub struct FoundSymbol {
    pub symbol: ProjectSymbol,
    pub path: PathBuf,
    /// Whether it belongs to other people's code, such as a standard library or an installed package.
    pub dependency: bool,
    pub server: Server,
}

/// What one server found.
pub type Answer = Result<Vec<FoundSymbol>, Error>;

/// The `symbols` that `server` found and that lie in files, for a search in `folder`.
pub fn of_server(server: &Server, folder: &Path, symbols: Vec<ProjectSymbol>) -> Vec<FoundSymbol> {
    symbols
        .into_iter()
        .filter_map(|symbol| {
            let path = uri::to_path(&symbol.uri)?;
            Some(FoundSymbol {
                dependency: is_dependency(&path, folder),
                path,
                symbol,
                server: server.clone(),
            })
        })
        .collect()
}

/// All that `answers` hold; the first error where they hold nothing.
pub fn merged(answers: Vec<Answer>) -> Result<Vec<FoundSymbol>, LanguageError> {
    let mut found = Vec::new();
    let mut first_error = None;
    for answer in answers {
        match answer {
            Ok(symbols) => found.extend(symbols),
            Err(error) => first_error = first_error.or(Some(error)),
        }
    }
    match first_error {
        Some(error) if found.is_empty() => Err(failed(&error)),
        _ => Ok(found),
    }
}

/// The best matches for `query` among `found`, each once, the project's own before those of its dependencies.
pub fn best(mut found: Vec<FoundSymbol>, query: &str) -> Vec<FoundSymbol> {
    let mut seen = HashSet::new();
    found.retain(|found| {
        let start = found
            .symbol
            .range
            .map(|range| (range.start.line, range.start.character));
        seen.insert((found.path.clone(), start, found.symbol.name.clone()))
    });
    let lowered = query.to_lowercase();
    found.sort_by_cached_key(|found| order(&found.symbol.name, found.dependency, query, &lowered));
    found.truncate(LIMIT);
    found
}

/// Where a symbol `name` stands among the matches for `query`, which is `lowered` without capitals.
fn order(name: &str, dependency: bool, query: &str, lowered: &str) -> (bool, u8, usize) {
    (dependency, rank(name, query, lowered), name.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_projects_symbols_come_before_better_matches_of_its_dependencies() {
        let mut found = vec![
            ("parse", true),
            ("reparse", false),
            ("Parse", false),
            ("parse_all", false),
        ];
        found.sort_by_key(|(name, dependency)| order(name, *dependency, "parse", "parse"));
        let names: Vec<&str> = found.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Parse", "parse_all", "reparse", "parse"]);
    }

    #[test]
    fn an_error_shows_only_where_no_server_found_a_symbol() {
        assert!(merged(vec![Ok(Vec::new())]).is_ok_and(|found| found.is_empty()));
        let failed = merged(vec![Ok(Vec::new()), Err(Error::Cancelled)]);
        assert_eq!(failed.err(), Some(LanguageError::Cancelled));
    }
}
