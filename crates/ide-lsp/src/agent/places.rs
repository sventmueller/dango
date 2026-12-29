//! The places servers name, with the lines of the files they hold.

use std::collections::BTreeMap;

use ide_agent_core::language::{Call, LanguageError, Location, Type};
use lsp_types::{Position, Uri};

use super::failed;
use super::read::kind_name;
use crate::{Error, Neighbour, Server, uri};

/// Reads the lines of places from the texts `servers` hold, each text once.
pub struct Lines<'a> {
    servers: &'a [Server],
    /// The texts looked up so far, by the files' names.
    texts: BTreeMap<String, Option<String>>,
}

impl<'a> Lines<'a> {
    pub fn new(servers: &'a [Server]) -> Lines<'a> {
        Lines {
            servers,
            texts: BTreeMap::new(),
        }
    }

    /// `position` in `target`, its path as the servers name it and with its line where one of them holds the file;
    /// `None` where `target` is no file.
    pub fn place(&mut self, target: &Uri, position: Position) -> Option<Location> {
        let path = uri::to_path(target)?;
        let servers = self.servers;
        let text = self
            .texts
            .entry(target.as_str().to_string())
            .or_insert_with(|| servers.iter().find_map(|server| server.text(target)));
        let line = text.as_deref().and_then(|text| {
            text.lines()
                .nth(usize::try_from(position.line).ok()?)
                .map(str::to_string)
        });
        Some(Location {
            path,
            line: position.line.saturating_add(1),
            utf16: position.character,
            text: line,
        })
    }
}

/// The calls in `answers`, whose places `place` reads; the first error where nothing was found.
pub fn calls(
    answers: Vec<Result<Vec<Neighbour>, Error>>,
    mut place: impl FnMut(&Uri, Position) -> Option<Location>,
) -> Result<Vec<Call>, LanguageError> {
    let mut calls = Vec::new();
    let mut first_error = None;
    for answer in answers {
        match answer {
            Ok(neighbours) => calls.extend(neighbours.into_iter().filter_map(|neighbour| {
                let mut lines: Vec<u32> = neighbour
                    .calls
                    .iter()
                    .map(|range| range.start.line.saturating_add(1))
                    .collect();
                lines.sort_unstable();
                lines.dedup();
                let item = neighbour.item;
                let start = item.selection_range.start;
                Some(Call {
                    place: place(&item.uri, start)?,
                    name: item.name,
                    // The client keeps the server's detail to itself.
                    detail: None,
                    calls: lines,
                })
            })),
            Err(error) => first_error = first_error.or(Some(error)),
        }
    }
    match first_error {
        Some(error) if calls.is_empty() => Err(failed(&error)),
        _ => Ok(calls),
    }
}

/// The types in `answers`, whose places `place` reads; the first error where nothing was found.
pub fn types(
    answers: Vec<Result<Vec<Neighbour>, Error>>,
    mut place: impl FnMut(&Uri, Position) -> Option<Location>,
) -> Result<Vec<Type>, LanguageError> {
    let (mut types, mut first_error) = (Vec::new(), None);
    for answer in answers {
        match answer {
            Ok(neighbours) => types.extend(neighbours.into_iter().filter_map(|neighbour| {
                let item = neighbour.item;
                let start = item.selection_range.start;
                Some(Type {
                    place: place(&item.uri, start)?,
                    name: item.name,
                    kind: kind_name(item.kind).to_string(),
                })
            })),
            Err(error) => first_error = first_error.or(Some(error)),
        }
    }
    match first_error {
        Some(error) if types.is_empty() => Err(failed(&error)),
        _ => Ok(types),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_shows_only_where_no_server_answer_named_a_call() {
        let nowhere = |_: &Uri, _: Position| None;
        assert_eq!(calls(vec![Ok(Vec::new())], nowhere), Ok(Vec::new()), "nobody calls it");
        assert_eq!(
            calls(vec![Ok(Vec::new()), Err(Error::Cancelled)], nowhere),
            Err(LanguageError::Cancelled)
        );
        assert_eq!(
            types(vec![Err(Error::Cancelled)], nowhere),
            Err(LanguageError::Cancelled)
        );
    }
}
