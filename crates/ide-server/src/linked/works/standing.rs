//! How the work of another server stands: its state alone, never a word of what was done.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ide_companion::Status;
use ide_factory::OrderId;
use ide_leitstand::wire::{Call, OrderStanding, OrderState};
use ide_peering::taken::Entry;
use ide_peering::wire::{Stage, Standing, TOO_MUCH};
use ide_server_cloud::view;
use ide_wire::Refusal;

use super::{change, find, go_on, no_book, now, unkept};
use crate::hub::Hub;
use crate::linked_book::Key;
use crate::sessions;

/// How long the factory may take to say how an order stands.
const LOOKING: Duration = Duration::from_secs(5);

pub(super) fn look(hub: &Arc<Hub>, key: &Key) -> Result<Standing, Refusal> {
    let Some(entry) = find(hub, key) else {
        let looked = hub.links().taken().ok_or_else(no_book)?.look(&key.0, &key.1, now());
        let too_much = || Refusal::coded(TOO_MUCH, "it asked about too much that never came here");
        return looked.map_err(|error| unkept(&error))?.ok_or_else(too_much);
    };
    let stage = stage_of(hub, key, &entry);
    if stage != entry.stage {
        change(hub, key, |entry| entry.stage = stage);
    }
    Ok(Standing {
        id: key.1.clone(),
        stage: find(hub, key).map_or(stage, |entry| entry.stage),
    })
}

fn stage_of(hub: &Arc<Hub>, key: &Key, entry: &Entry) -> Stage {
    // Whoever has it in hand says what becomes of it.
    if entry.stage.is_over() || hub.links().is_in_hand(key) {
        return entry.stage;
    }
    if entry.stage == Stage::Asked {
        return Stage::Lapsed;
    }
    if entry.is_unbegun() {
        go_on(hub, key.clone());
        return entry.stage;
    }
    match (&entry.tab, &entry.order) {
        (Some(tab), _) => of_tab(hub, tab),
        (None, Some(order)) => match hub.tabs().find(&entry.project) {
            Some(workspace) => of_order(hub, workspace.folder, order),
            None => Some(Stage::Stopped),
        },
        (None, None) => None,
    }
    .unwrap_or(entry.stage)
}

/// None while nobody can tell.
fn of_tab(hub: &Hub, tab: &str) -> Option<Stage> {
    let Some((_, tab)) = hub.tabs().tab(tab) else {
        return Some(Stage::Stopped);
    };
    let Some(session) = tab.session.filter(|_| !tab.stopped) else {
        return Some(Stage::Waiting);
    };
    let works = sessions::works(hub.agents(), session)?;
    let agent = sessions::agent(hub.agents(), session)?;
    Some(match view::status(&agent.thread) {
        Status::Waiting => Stage::Waiting,
        Status::Running => Stage::Running,
        Status::Failed => Stage::Failed,
        _ if works => Stage::Running,
        _ if agent.thread.entries(&ide_thread::Lane::Main).is_empty() => Stage::Failed,
        _ => Stage::Done,
    })
}

/// None while nobody can tell.
pub(super) fn of_order(hub: &Hub, root: PathBuf, order: &str) -> Option<Stage> {
    let call = Call::OrderStates {
        root,
        orders: vec![OrderId(order.to_owned())],
    };
    let states: Option<Vec<OrderState>> = hub.factory().ask(call, LOOKING)?;
    Some(match states?.first().map(|state| state.standing) {
        Some(OrderStanding::Working) => Stage::Running,
        Some(OrderStanding::Question | OrderStanding::Acceptance) => Stage::Waiting,
        Some(OrderStanding::Done) => Stage::Done,
        Some(OrderStanding::Failed) => Stage::Failed,
        Some(OrderStanding::Aborted) | None => Stage::Stopped,
    })
}
