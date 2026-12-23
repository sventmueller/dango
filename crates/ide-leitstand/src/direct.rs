//! The runtime's answers that take more than one of its functions, typed: `wire::Served` puts them into JSON for the
//! clients of a server, and an app that runs the orders itself takes them as they are.

use std::path::Path;

use ide_factory::options::NewOrder;
use ide_factory::{OrderId, Refusal};
use ide_leitstand_wire::{Notices, not_now};

use crate::Host;
use crate::api::Command;

/// A window shows `root`: its factory starts, or hears that it has a window, where the user trusts the folder.
pub fn attach(cx: &dyn Host, root: &Path) {
    let leitstand = cx.leitstand();
    if leitstand.bridge.services().is_trusted(root) {
        leitstand.attached(cx, root);
    }
}

/// What the user should know about `root` beyond its orders.
pub fn notices(cx: &dyn Host, root: &Path) -> Notices {
    let leitstand = cx.leitstand();
    Notices {
        errors: leitstand.errors(root),
        loosenings: leitstand.pending_loosenings(root),
        problems: leitstand.restore_problems(root),
    }
}

/// Starts `order` in `root`; its id, or that the folder has no factory.
pub fn new_order(cx: &dyn Host, root: &Path, order: NewOrder) -> Result<OrderId, Vec<Refusal>> {
    let started = cx.leitstand().command(cx, root, Command::New(order));
    started.ok_or_else(not_now)
}

/// Carries out the user's `command` as they mean it ([`crate::Leitstand::confirming_gates`]); what the step refused.
pub fn command(cx: &dyn Host, root: &Path, command: Command) -> Vec<Refusal> {
    let leitstand = cx.leitstand();
    let command = leitstand.confirming_gates(root, command);
    leitstand.command(cx, root, command);
    leitstand.refusals(root)
}

/// The specification of `order` as the factory holds it, from which its file is written after the step's log.
pub fn spec(cx: &dyn Host, root: &Path, order: &OrderId) -> Option<String> {
    (cx.leitstand())
        .with_order(root, order, |o| o.review().spec().map(str::to_string))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Leitstand;

    #[test]
    fn continue_stays_itself_unless_its_order_waits_for_changed_gate_commands() {
        let leitstand = Leitstand::default();
        let root = Path::new("/no/such/folder");
        let id = OrderId("o-1".into());
        for command in [Command::Continue(id.clone()), Command::Abort(id)] {
            assert_eq!(leitstand.confirming_gates(root, command.clone()), command);
        }
    }
}
