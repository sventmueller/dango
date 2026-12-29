//! The desks of a folder's builders: when each opens, takes requests and ends with its order.

use std::path::{Path, PathBuf};

use ide_factory::effect::{AppEffect, CheckEffect, OperationEffect, ScanRange, SessionEffect};
use ide_factory::{Effect, OrderId};

use super::desk::{self, Checks, Desk, note};
use super::job::Place;
use super::state::Folders;
use super::store;

impl Folders {
    /// The folder where the builder of `order` asks for checks, once the user confirmed the project's check commands.
    pub(super) fn desk_folder(&self, root: &Path, order: &OrderId) -> Option<PathBuf> {
        let folders = self.borrow();
        let folder = folders.get(root)?;
        let rules = folder.factory.rules();
        (rules.has_gates() && rules.gates_confirmed()).then(|| store::desk(&folder.project, order))
    }

    /// A builder session of `order` started, which asks at `place`.
    pub(super) fn open_desk(&self, order: &OrderId, place: Place, login: Vec<(String, String)>, title: &str) {
        let mut folders = self.borrow_mut();
        let Some(folder) = folders.get_mut(&place.root) else {
            return;
        };
        let earlier = folder.work.desks.remove(order);
        if let Some(desk) = desk::start(place, login, title.to_string()) {
            folder.work.desks.insert(order.clone(), desk);
        }
        if let Some(earlier) = earlier {
            earlier.end();
        }
    }

    /// A turn of the builder of `order` begins: its desk takes requests for the current checks, and its prompt ends with
    /// what this returns.
    pub(super) fn take_checks(&self, root: &Path, order: &OrderId) -> Option<String> {
        let folders = self.borrow();
        let folder = folders.get(root)?;
        let desk = folder.work.desks.get(order)?;
        let rules = folder.factory.rules();
        let checks: Checks = rules
            .gates_for(folder.factory.order(order)?.risk())
            .iter()
            .map(|gate| (gate.name.clone(), rules.gate_run(&gate.run)))
            .collect();
        if checks.is_empty() || !rules.gates_confirmed() {
            return None;
        }
        let note = note(&desk.folder, &checks);
        desk.open(checks);
        Some(note)
    }

    pub(super) fn desk(&self, root: &Path, order: &OrderId) -> Option<Desk> {
        self.borrow().get(root)?.work.desks.get(order).cloned()
    }

    /// Closes the desk of an order whose turn is over or stops with `effect`, and ends it with the order's worktree.
    pub(super) fn close_desk(&self, root: &Path, effect: &Effect) {
        let Some(order) = effect.order() else { return };
        match effect {
            Effect::Check(
                CheckEffect::ScanSecrets {
                    range: ScanRange::Pending { .. },
                    ..
                }
                | CheckEffect::CompareRefs { .. },
            )
            | Effect::Session(SessionEffect::StopTurn { .. } | SessionEffect::EndSession { .. }) => {
                if let Some(desk) = self.desk(root, order) {
                    desk.close();
                }
            }
            Effect::Operation(OperationEffect::RemoveWorktree { .. }) | Effect::App(AppEffect::DeleteOrder { .. }) => {
                if let Some(desk) = self.desk(root, order) {
                    desk.end();
                }
            }
            _ => {}
        }
    }

    /// The app quits: every desk ends, and with it the checks that run.
    pub(super) fn end_desks(&self) {
        for folder in self.borrow().values() {
            for desk in folder.work.desks.values() {
                desk.end();
            }
        }
    }
}
