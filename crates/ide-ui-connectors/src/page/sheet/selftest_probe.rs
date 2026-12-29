//! What the self-test does with the sheet that connects a service.

use ide_connectors::wire::Step;

use super::ConnectSheet;

impl ConnectSheet {
    pub(crate) fn answered(&self, step: Step) {
        self.step(step);
    }
}
