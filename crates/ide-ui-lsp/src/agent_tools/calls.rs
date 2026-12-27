//! The callers and callees of a function, from the first server of its file that offers the call hierarchy.

use std::collections::BTreeMap;
use std::sync::Arc;

use ide_agent_core::language::{Call, Cancellation, LanguageError, Reply};
use ide_lsp::{Calls, HierarchyItem, Neighbour, Server};
use ide_ui_common::util::main_soon;

use super::gather::Gather;
use super::{ask_first, failed, place};
use crate::held::agent_actions::Found;

/// Asks for the calls of the function at `found`, in `direction`.
pub(super) fn ask(found: Found, direction: Calls, cancel: &Cancellation, reply: Reply<Vec<Call>>) {
    let there = cancel.clone();
    ask_first(
        found,
        cancel,
        reply,
        |server, uri, position, done| {
            let asked = server.clone();
            server.prepare_call_hierarchy(uri, position, move |answer| {
                done(answer.map(|items| (asked, items)));
            })
        },
        move |found, answer, reply| match answer {
            Ok((_, items)) if items.is_empty() => reply(Err(LanguageError::Failed(
                "the language server knows no function there".into(),
            ))),
            Ok((server, items)) => neighbours(found, &server, &items, direction, &there, reply),
            Err(error) => reply(Err(failed(&error))),
        },
    );
}

/// Asks `server` for the calls of each of `items`, usually one, and answers with all.
fn neighbours(
    found: &Arc<Found>,
    server: &Server,
    items: &[HierarchyItem],
    direction: Calls,
    cancel: &Cancellation,
    reply: Reply<Vec<Call>>,
) {
    let there = found.clone();
    let gather = Gather::new(items.len(), move |answers| {
        main_soon(move || reply(gathered(&there, answers)));
    });
    for item in items {
        let answered = gather.clone();
        match server.calls(item, direction, move |answer| answered.add(answer)) {
            Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
            Err(error) => gather.add(Err(error)),
        }
    }
}

/// The calls in `answers` as the agent reads them; the first error where nothing was found.
fn gathered(found: &Found, answers: Vec<Result<Vec<Neighbour>, ide_lsp::Error>>) -> Result<Vec<Call>, LanguageError> {
    let mut calls = Vec::new();
    let mut first_error = None;
    let mut texts = BTreeMap::new();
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
                    place: place(&found.paths, &found.servers, &mut texts, &item.uri, start)?,
                    name: item.name,
                    // `ide_lsp` keeps the server's detail to itself.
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

#[cfg(test)]
mod tests {
    use super::super::tests::{LIB, add_slot, at, found, inner, project, starting_server};
    use super::*;
    use crate::LspState;
    use crate::held::servers::State;

    #[test]
    fn an_error_shows_only_where_no_server_answer_named_a_call() {
        let (_scratch, root, real) = project("agent-calls", LIB);
        let state = LspState::default();
        let server = State::Running(starting_server());
        add_slot(&state, &root, ide_lsp::Language::Rust, server);
        let found = found(&inner(&root, 1), &state, &at(&real, 1, Some("total")), LIB);
        assert_eq!(
            gathered(&found, vec![Ok(Vec::new())]),
            Ok(Vec::new()),
            "nobody calls it"
        );
        assert_eq!(
            gathered(&found, vec![Ok(Vec::new()), Err(ide_lsp::Error::Cancelled)]),
            Err(LanguageError::Cancelled)
        );
    }
}
