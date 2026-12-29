//! What a client may do with orders that read connected services (docs/phase-42.md, E617): one that does not know the
//! services neither changes nor starts such an order, and only the start in the user's own app says that they agree.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_factory::services::OrderServices;
use ide_leitstand::Command;
use ide_leitstand::model::detail::Detail;
use ide_leitstand::model::draft::Draft;
use ide_leitstand::wire::{Call, Event};
use ide_server_common::seats::Seats;
use ide_wire::{Content, Refusal, Reply, refusal};
use splat_i18n::t;

use super::dispatch::{aside, or_gone};
use crate::agents::Told;
use crate::hub::Hub;
use crate::limited::order::{self, Unfit};

const NOT_TAKEN: &str = "the factory did not take the call";

/// Which client asks.
#[derive(Debug, Clone, Copy)]
pub(super) struct By {
    /// Whether it knows connected services, so it does not lose what it cannot show.
    pub(super) knows: bool,
    /// Whether it is the user's own app, whose start is the user's word.
    pub(super) proven: bool,
}

/// What has to happen before the factory gets a call.
#[derive(Debug)]
enum First {
    Nothing,
    /// The server marks what the user agrees to with it.
    Agree,
    /// The factory says whether what the call touches reads services; the client must not touch it then.
    Look(Box<Call>),
    Refuse(&'static str),
}

fn outdated() -> &'static str {
    t("Dieser Auftrag nutzt verbundene Dienste. Aktualisiere die App, um ihn zu ändern oder zu starten.")
}

fn agree(draft: &mut Draft, mark: &str) {
    *draft = std::mem::take(draft).agreed(mark);
}

/// What `call` of the client `by` needs, without what it claims that the user agreed to.
fn first(call: &mut Call, by: By) -> First {
    if matches!(call, Call::OrderFrom { .. }) {
        return First::Refuse("only the server itself takes orders from another one");
    }
    let names = match call {
        Call::New { order, .. } => order.services.is_some(),
        Call::StartDraft { draft, .. } | Call::SaveDraft { draft, .. } => draft.services().is_some(),
        Call::Command {
            command: Command::New(order),
            ..
        } => order.services.is_some(),
        _ => false,
    };
    if !by.knows {
        return match looks_at(call) {
            _ if names => First::Refuse(outdated()),
            Some(look) => First::Look(Box::new(look)),
            None => First::Nothing,
        };
    }
    if !names {
        return First::Nothing;
    }
    match call {
        Call::SaveDraft { draft, .. } => {
            agree(draft, "");
            First::Nothing
        }
        Call::StartDraft { draft, .. } if !draft.is_single() => {
            agree(draft, "");
            First::Nothing
        }
        Call::New { .. } | Call::StartDraft { .. } if by.proven => First::Agree,
        // A command makes an order past the calls that carry the user's word.
        _ => First::Refuse(t(
            "Einen Auftrag mit verbundenen Diensten startest du in der App auf deinem Mac.",
        )),
    }
}

/// The question whose answer tells whether `call` changes or starts an order with services; none for one that changes
/// nothing, ends an order or lets all paused ones go on, whose services the user agreed to before.
fn looks_at(call: &Call) -> Option<Call> {
    match call {
        Call::SaveDraft { root, .. } | Call::StartDraft { root, .. } => Some(Call::Drafts(root.clone())),
        Call::Command { root, command, .. } => match command {
            Command::Abort(_) | Command::Delete(_) | Command::DiffOpened(_) => None,
            command => Some(Call::Detail {
                root: root.clone(),
                order: command.order()?.clone(),
            }),
        },
        _ => None,
    }
}

/// Whether `found`, the answer to what [`looks_at`] asks for `call`, reads services; an answer nobody can read counts
/// as one that does.
fn reads(call: &Call, found: &Content) -> bool {
    match call {
        Call::SaveDraft { draft, .. } | Call::StartDraft { draft, .. } => {
            found.read::<Option<Vec<Draft>>>().map_or(true, |kept| {
                let mut kept = kept.into_iter().flatten();
                kept.any(|kept| kept.id() == draft.id() && kept.services().is_some())
            })
        }
        _ => (found.read::<Option<Detail>>()).map_or(true, |detail| detail.is_some_and(|d| d.services().is_some())),
    }
}

/// Sets the server's mark of what the user agreed to with `call`; the error is why there is none.
fn mark(call: &mut Call, agreement: impl Fn(&Path, &OrderServices) -> Result<String, Unfit>) -> Result<(), Unfit> {
    match call {
        Call::New { root, order, .. } => {
            if let Some(services) = &mut order.services {
                services.agreed = agreement(root, services)?;
            }
        }
        Call::StartDraft { root, draft, .. } => {
            if let Some(services) = draft.services() {
                let mark = agreement(root, services)?;
                agree(draft, &mark);
            }
        }
        _ => {}
    }
    Ok(())
}

/// Hands `call` of the client `by` to the factory once nothing speaks against it.
pub(super) fn call(hub: &Arc<Hub>, seats: &Seats, mut call: Call, by: By, answer: Told) {
    match first(&mut call, by) {
        First::Nothing => hub.factory().call(call, or_gone(NOT_TAKEN, answer)),
        First::Refuse(why) => answer(Reply::refused_as(refusal::FAILED, why)),
        First::Look(look) => {
            let served = Arc::clone(hub);
            // Asked in the order the calls came, so a draft is kept as it was saved last.
            let found = move |found: Option<Content>| match found {
                Some(found) if reads(&call, &found) => answer(Reply::refused_as(refusal::FAILED, outdated())),
                _ => served.factory().call(call, or_gone(NOT_TAKEN, answer)),
            };
            hub.factory().call(*look, Box::new(found));
        }
        First::Agree => {
            let served = Arc::clone(hub);
            aside(seats, "server-order-services", answer, move || start(&served, call));
        }
    }
}

/// Marks what the user agreed to and has the factory start it; a draft that cannot start hears why as from the factory.
fn start(hub: &Hub, mut call: Call) -> Reply {
    let agreement = |root: &Path, services: &OrderServices| order::agreement(hub, root, services);
    if let Err(why) = mark(&mut call, agreement) {
        let why = why.to_string();
        return match call {
            Call::StartDraft { root, draft, .. } => not_started(hub, root, &draft, why),
            _ => Reply::Refused(Refusal::coded(refusal::FAILED, why)),
        };
    }
    let (tell, told) = std::sync::mpsc::channel();
    let tell = move |answer| {
        let _gone = tell.send(answer);
    };
    hub.factory().call(call, Box::new(tell));
    // The factory answers or lets go of the call; giving up before would tell of an order that starts as lost.
    match told.recv().ok().flatten() {
        Some(answer) => Reply::Answer(Some(answer)),
        None => Reply::refused_as(refusal::GONE, NOT_TAKEN),
    }
}

fn not_started(hub: &Hub, root: PathBuf, draft: &Draft, why: String) -> Reply {
    hub.factory_event(&Event::DraftStarted {
        root,
        draft: draft.id().to_owned(),
        outcome: Err(vec![why]),
    });
    Reply::Answer(Content::of(&()).ok())
}

#[cfg(test)]
mod tests;
