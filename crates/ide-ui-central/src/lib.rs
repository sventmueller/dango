//! What the app shows of the central workspace (docs/phase-43.md, E620–E631): the conversation in its fixed tab, the
//! overview in the sidebar, the tabs of a draft, of every project's tasks and of the automations, what the
//! central agent remembers, and the page of the settings, whose parts the first set-up shows too. What an entry says is
//! `ide_central::model`'s; where it opens and what the server answers is the app's, which this crate reaches through its [`Host`].

mod automations;
mod away;
mod buttons;
mod draft;
mod focus;
mod host;
mod log;
mod memory;
mod overview;
mod plans;
#[cfg(feature = "selftest")]
pub mod probe;
mod settings;
mod sheet;
mod tabs;
mod talk;
mod written;

pub use automations::AutomationsView;
pub use draft::{DraftCommand, DraftView, can, perform};
pub use host::{Away, Host, Then, install};
pub use overview::OverviewView;
pub use settings::CentralPage;
pub use tabs::{is_kept, open_draft, open_plans, open_tasks, reopen};
pub use talk::HubView;
pub use talk::opened::sweep as sweep_opened;

/// The notification of [`changed`].
const CHANGED: &str = "ide.central.changed";

/// Has every overview and the settings' page follow what the app knows now.
pub fn changed() {
    ide_ui_common::util::post(CHANGED);
}

/// The notification of [`front_changed`].
const FRONT_CHANGED: &str = "ide.central.front.changed";

/// Has every overview follow whether the conversation is in front in its window.
pub fn front_changed() {
    ide_ui_common::util::post(FRONT_CHANGED);
}

/// The notification of [`talk_changed`].
const TALK_CHANGED: &str = "ide.central.talk.changed";

/// Has every view of the conversation follow what the app keeps of it now.
pub fn talk_changed() {
    ide_ui_common::util::post(TALK_CHANGED);
}

/// The notification of [`memory_changed`].
const MEMORY_CHANGED: &str = "ide.central.memory.changed";

/// Has the notes that show be read anew.
pub fn memory_changed() {
    ide_ui_common::util::post(MEMORY_CHANGED);
}

/// The notification of [`drafts_changed`].
const DRAFTS_CHANGED: &str = "ide.central.drafts.changed";

/// Has every draft that shows be read anew.
pub fn drafts_changed() {
    ide_ui_common::util::post(DRAFTS_CHANGED);
}

/// The notification of [`plans_changed`].
const PLANS_CHANGED: &str = "ide.central.plans.changed";

/// Has the automations that show be read anew.
pub fn plans_changed() {
    ide_ui_common::util::post(PLANS_CHANGED);
}
