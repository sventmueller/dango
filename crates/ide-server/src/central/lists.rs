//! The threads and orders of all visible projects in one list, for the tab “Aufgaben” (docs/phase-43.md, E622).

use ide_central::overview;
use ide_central::wire::Tasks;
use ide_wire::Refusal;

use super::gather;
use crate::hub::Hub;
use crate::tools::for_central;

/// The list as the server stands now; empty while the central workspace is off.
pub(super) fn tasks(hub: &Hub) -> Result<Tasks, Refusal> {
    if !hub.central().is_on() {
        return Ok(Tasks::default());
    }
    let (projects, facts) = gather::facts(hub)?;
    let is_given = |tab: &str| for_central::led(hub, tab).is_some();
    Ok(overview::tasks(&projects, &facts, &is_given))
}
