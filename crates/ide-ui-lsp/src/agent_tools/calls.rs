//! The callers and callees of a function, from the first server of its file that offers the call hierarchy.

use std::sync::Arc;

use ide_agent_core::language::{Call, Cancellation, LanguageError, Reply};
use ide_lsp::agent::{self, Gather, Lines, failed};
use ide_lsp::{Calls, HierarchyItem, Server};
use ide_ui_common::util::main_soon;

use super::{ask_first, place};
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
        main_soon(move || {
            let mut lines = Lines::new(&there.servers);
            reply(agent::calls(answers, |target, start| {
                place(&there.paths, &mut lines, target, start)
            }));
        });
    });
    for item in items {
        let answered = gather.clone();
        match server.calls(item, direction, move |answer| answered.add(answer)) {
            Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
            Err(error) => gather.add(Err(error)),
        }
    }
}
