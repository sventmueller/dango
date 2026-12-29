//! What the server knows of a thread or an order beside the iPhone's snapshot, for the overview of the central workspace
//! and for what another server sees.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use ide_central::overview::{Fact, Facts};
use ide_central::wire::WaitsFor;
use ide_companion::Status;
use ide_core::clock::now_ms;
use ide_factory::panel::{Panel, Row};
use ide_factory::{Condition, Station, WaitReason};
use ide_leitstand::wire::Call;
use ide_server_cloud::view;
use ide_thread::{EntryKind, Thread};

use crate::factory::WAIT;
use crate::hub::Hub;

fn seconds(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH).ok().map(|since| since.as_secs())
}

pub(crate) fn of_thread(thread: &Thread) -> Fact {
    if view::status(thread) != Status::Waiting {
        return Fact {
            why: WaitsFor::Unknown,
            since: thread.working_since().and_then(seconds),
        };
    }
    let first = thread.pending_requests().into_iter().min_by_key(|entry| entry.at);
    Fact {
        why: match first.map(|entry| &entry.kind) {
            Some(EntryKind::PermissionRequest(_) | EntryKind::PlanApproval(_)) => WaitsFor::Approval,
            _ => WaitsFor::Question,
        },
        since: first.and_then(|entry| seconds(entry.at)),
    }
}

/// Adds what the factory of `folder` knows of the orders of `workspace`.
pub(crate) fn of_orders(hub: &Hub, (workspace, folder): (&str, &Path), facts: &mut Facts) {
    let panel: Option<Option<Panel>> = hub.factory().ask(Call::Panel(folder.to_path_buf()), WAIT);
    let Some(panel) = panel.flatten() else { return };
    for row in panel.groups().iter().flat_map(|(_, rows)| rows) {
        (facts.orders).insert((workspace.to_owned(), row.id().to_string()), of_order(row));
    }
}

fn of_order(row: &Row) -> Fact {
    let Condition::Waiting(reason) = row.condition() else {
        let runs = *row.condition() == Condition::Running && row.station() != Station::Done;
        return Fact {
            why: WaitsFor::Unknown,
            since: runs.then(|| now_ms().saturating_sub(row.runtime_ms()) / 1000),
        };
    };
    Fact {
        why: match reason {
            WaitReason::Acceptance => WaitsFor::Acceptance,
            WaitReason::SpecApproval
            | WaitReason::LateSpecApproval
            | WaitReason::AgentConfigChanged { .. }
            | WaitReason::RefsChanged { .. }
            | WaitReason::GateCommandsChanged => WaitsFor::Approval,
            _ => WaitsFor::Question,
        },
        since: row.waiting_since().map(|since| since / 1000),
    }
}
