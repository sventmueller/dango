//! What the servers know about a symbol, a type and a file, without changing anything.

use std::collections::BTreeMap;
use std::sync::Arc;

use ide_agent_core::language::{At, Cancellation, Entry, LanguageError, Location, Reply, Type};
use ide_lsp::lsp_types::{DocumentSymbol, LocationLink, Position, Range, Uri};
use ide_lsp::{Hover, Neighbour, Server, Ticket, Types};
use ide_ui_common::util::main_soon;

use super::gather::Gather;
use super::symbols::kind_name;
use super::{Done, Inner, ask_first, failed, located, place};
use crate::held::agent_actions::Found;

/// Asks a server for places about a symbol.
type AskPlaces = fn(&Server, &Uri, Position, Done<Vec<LocationLink>>) -> Result<Ticket, ide_lsp::Error>;

/// Asks the first server of `at`'s file that offers it for places with `ask`.
pub(super) fn places(inner: &Arc<Inner>, at: At, cancel: &Cancellation, reply: Reply<Vec<Location>>, ask: AskPlaces) {
    let there = cancel.clone();
    inner.on_main(at, cancel, reply, move |_, found, reply| {
        ask_first(
            found,
            &there,
            reply,
            move |server, uri, position, done: Done<Vec<(Uri, Position)>>| {
                let targets = |links: Vec<LocationLink>| {
                    let targets = links.into_iter();
                    targets
                        .map(|l| (l.target_uri, l.target_selection_range.start))
                        .collect()
                };
                ask(server, uri, position, Box::new(move |answer| done(answer.map(targets))))
            },
            |found, answer, reply| reply(located(found, answer)),
        );
    });
}

type Said = (usize, Result<Option<Hover>, ide_lsp::Error>);

/// Asks every server of the file for what it says about the symbol at `found`.
pub(super) fn hover(found: &Found, cancel: &Cancellation, reply: Reply<Option<String>>) {
    let gather = Gather::new(found.servers.len(), move |answers| reply(joined(answers)));
    for (at, server) in found.servers.iter().enumerate() {
        let answered = gather.clone();
        match server.hover(&found.uri, found.range.start, move |answer| answered.add((at, answer))) {
            Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
            Err(error) => gather.add((at, Err(error))),
        }
    }
}

/// The texts of `answers`, the main server's first; an error only where no server answered at all.
fn joined(mut answers: Vec<Said>) -> Result<Option<String>, LanguageError> {
    answers.sort_by_key(|(at, _)| *at);
    let (mut texts, mut first_error, mut answered) = (Vec::new(), None, false);
    for (_, answer) in answers {
        match answer {
            Ok(hover) => {
                answered = true;
                let text = hover.map(|hover| hover.markdown.trim().to_string()).unwrap_or_default();
                if !text.is_empty() && !texts.contains(&text) {
                    texts.push(text);
                }
            }
            Err(error) => first_error = first_error.or(Some(error)),
        }
    }
    match first_error {
        Some(error) if !answered => Err(failed(&error)),
        _ => Ok((!texts.is_empty()).then(|| texts.join("\n\n---\n\n"))),
    }
}

/// Asks for the types next to the one at `found`, in `direction`.
pub(super) fn types(found: Found, direction: Types, cancel: &Cancellation, reply: Reply<Vec<Type>>) {
    let there = cancel.clone();
    ask_first(
        found,
        cancel,
        reply,
        |server, uri, position, done| {
            let asked = server.clone();
            server.prepare_type_hierarchy(uri, position, move |answer| {
                done(answer.map(|items| (asked, items)));
            })
        },
        move |found, answer, reply| {
            let (server, items) = match answer {
                Ok((_, items)) if items.is_empty() => {
                    let why = "the language server knows no type there".into();
                    return reply(Err(LanguageError::Failed(why)));
                }
                Ok(answer) => answer,
                Err(error) => return reply(Err(failed(&error))),
            };
            let from = found.clone();
            let gather = Gather::new(items.len(), move |answers| {
                main_soon(move || reply(neighbours(&from, answers)));
            });
            for item in &items {
                let answered = gather.clone();
                match server.types(item, direction, move |answer| answered.add(answer)) {
                    Ok(ticket) => there.on_cancel(move || ticket.cancel()),
                    Err(error) => gather.add(Err(error)),
                }
            }
        },
    );
}

/// The types in `answers` as the agent reads them; the first error where nothing was found.
fn neighbours(found: &Found, answers: Vec<Result<Vec<Neighbour>, ide_lsp::Error>>) -> Result<Vec<Type>, LanguageError> {
    let (mut types, mut first_error, mut texts) = (Vec::new(), None, BTreeMap::new());
    for answer in answers {
        match answer {
            Ok(neighbours) => types.extend(neighbours.into_iter().filter_map(|neighbour| {
                let item = neighbour.item;
                let start = item.selection_range.start;
                Some(Type {
                    place: place(&found.paths, &found.servers, &mut texts, &item.uri, start)?,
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

/// Asks for the symbols of the file of `found`.
pub(super) fn outline(found: Found, cancel: &Cancellation, reply: Reply<Vec<Entry>>) {
    ask_first(
        found,
        cancel,
        reply,
        |server, uri, _, done| server.document_symbols(uri, done),
        |_, answer, reply| {
            reply(answer.map_err(|error| failed(&error)).map(|symbols| {
                let mut entries = Vec::new();
                nested(symbols, 0, &mut entries);
                entries
            }));
        },
    );
}

/// Adds `symbols`, which `depth` others contain, to `entries`, each before those it contains.
fn nested(symbols: Vec<DocumentSymbol>, depth: usize, entries: &mut Vec<Entry>) {
    for symbol in symbols {
        entries.push(Entry {
            name: symbol.name,
            kind: kind_name(symbol.kind).to_string(),
            detail: symbol.detail.filter(|detail| !detail.trim().is_empty()),
            lines: lines(symbol.range),
            depth,
        });
        nested(symbol.children.unwrap_or_default(), depth + 1, entries);
    }
}

/// The first and last line `range` has text on, counted from 1.
fn lines(range: Range) -> (u32, u32) {
    let (first, last) = (range.start.line, range.end.line);
    let last = if range.end.character == 0 && last > first {
        last - 1
    } else {
        last
    };
    (first.saturating_add(1), last.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_outline_nests_and_ends_on_the_last_line_with_text() {
        let range = |from: u32, to: u32, character: u32| json!({"start": {"line": from, "character": 0}, "end": {"line": to, "character": character}});
        let symbols: Vec<DocumentSymbol> = serde_json::from_value(json!([
            {"name": "Order", "kind": 23, "range": range(0, 4, 0), "selectionRange": range(0, 0, 5), "children": [
                {"name": "total", "detail": "u32", "kind": 8, "range": range(1, 1, 9), "selectionRange": range(1, 1, 5)},
            ]},
            {"name": "main", "detail": " ", "kind": 12, "range": range(5, 6, 1), "selectionRange": range(5, 5, 4)},
        ]))
        .unwrap();
        let mut entries = Vec::new();
        nested(symbols, 0, &mut entries);
        let told: Vec<_> = entries
            .iter()
            .map(|e| (e.name.as_str(), e.kind.as_str(), e.detail.as_deref(), e.lines, e.depth))
            .collect();
        assert_eq!(
            told,
            [
                ("Order", "struct", None, (1, 4), 0),
                ("total", "field", Some("u32"), (2, 2), 1),
                ("main", "function", None, (6, 7), 0),
            ]
        );
    }

    #[test]
    fn what_several_servers_say_comes_once_with_the_main_one_first() {
        let said = |text: &str| {
            Ok(Some(Hover {
                markdown: text.into(),
                range: None,
            }))
        };
        assert_eq!(
            joined(vec![(2, said("fn a()")), (1, said("a lint")), (0, said(" fn a()\n"))]),
            Ok(Some("fn a()\n\n---\n\na lint".into()))
        );
        let silent = || Err(ide_lsp::Error::Unsupported("textDocument/hover"));
        assert_eq!(
            joined(vec![(0, Ok(None)), (1, silent())]),
            Ok(None),
            "one had nothing to say"
        );
        assert!(joined(vec![(0, silent())]).is_err(), "none answers hovers");
    }
}
