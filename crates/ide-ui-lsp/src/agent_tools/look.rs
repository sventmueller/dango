//! What the servers know about a symbol, a type and a file, without changing anything.

use std::sync::Arc;

use ide_agent_core::language::{At, Cancellation, Entry, LanguageError, Location, Reply, Type};
use ide_lsp::agent::{self, Gather, Lines, failed};
use ide_lsp::lsp_types::{LocationLink, Position, Uri};
use ide_lsp::{Server, Ticket, Types};
use ide_ui_common::util::main_soon;

use super::{Done, Inner, ask_first, located, place};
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

/// Asks every server of the file for what it says about the symbol at `found`.
pub(super) fn hover(found: &Found, cancel: &Cancellation, reply: Reply<Option<String>>) {
    let gather = Gather::new(found.servers.len(), move |answers| reply(agent::hover(answers)));
    for (at, server) in found.servers.iter().enumerate() {
        let answered = gather.clone();
        match server.hover(&found.uri, found.range.start, move |answer| answered.add((at, answer))) {
            Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
            Err(error) => gather.add((at, Err(error))),
        }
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
                main_soon(move || {
                    let mut lines = Lines::new(&from.servers);
                    reply(agent::types(answers, |target, start| {
                        place(&from.paths, &mut lines, target, start)
                    }));
                });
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

/// Asks for the symbols of the file of `found`.
pub(super) fn outline(found: Found, cancel: &Cancellation, reply: Reply<Vec<Entry>>) {
    ask_first(
        found,
        cancel,
        reply,
        |server, uri, _, done| server.document_symbols(uri, done),
        |_, answer, reply| {
            reply(answer.map(agent::outline).map_err(|error| failed(&error)));
        },
    );
}
