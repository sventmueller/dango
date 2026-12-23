//! A factory that runs nothing: it answers every call, so the server offers the add-on of the orders.

use ide_server::factory::{Answer, Factory};
use ide_wire::Content;

/// What the factory says to a call.
pub(crate) const HEARD: &str = "heard";

pub(crate) struct StandIn;

impl Factory for StandIn {
    fn call(&self, _call: ide_leitstand::wire::Call, answer: Answer) {
        answer(Content::of(HEARD).ok());
    }

    fn client_left(&self, _client: u64) {}
}
