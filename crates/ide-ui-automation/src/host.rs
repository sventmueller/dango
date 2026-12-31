//! The app as the Automation panel reaches it (E99): the server that runs a window's workspace, and the tabs
//! that a run leads to; the rest of a window it reaches through `ide_ui_common`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ide_automations::Run;
use ide_automations::wire::{AutomationList, Call, ProjectOrders, RunList, Targets};
use ide_connectors::wire::{Call as ServicesCall, Connected, List, Models};
use ide_core::explain::Explained;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2_foundation::NSUUID;
use splat_i18n::t;

use crate::services::Services;

/// The workspace of a window on the server that runs its automations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The added server's key; none for this Mac's.
    pub server: Option<String>,
    pub workspace: String,
}

/// What a server answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    List(AutomationList),
    Runs(RunList),
    Run(Run),
    Project(ProjectOrders),
    Targets(Targets),
}

/// Hears a server's answer, or why there is none.
pub type Then = Box<dyn FnOnce(Result<Answer, Explained>)>;

/// The servers that run automations.
pub trait ServerHost {
    /// Where `workspace` is listed; none while its server does not know it.
    fn place(&self, workspace: WorkspaceId) -> Option<Place>;
    /// Why the server of `place` keeps no automations; none where it does or is not reached yet.
    fn refuses(&self, place: &Place) -> Option<String>;
    /// Asks the server off the main thread.
    fn ask(&self, place: &Place, call: Call, then: Then);
}

/// What a server answers about its connected services.
#[derive(Debug, Clone, PartialEq)]
pub enum ServicesAnswer {
    List(List),
    Look(Box<Connected>),
    Models(Models),
}

/// Hears it, or why there is none.
pub type ServicesThen = Box<dyn FnOnce(Result<ServicesAnswer, Explained>)>;

/// The services a server connects, which an automation can use.
pub trait ServicesHost {
    /// Why the server of `place` connects none; none where it does or is not reached yet.
    fn refuses_services(&self, place: &Place) -> Option<String>;
    /// The folder of the project of `place`, as its server names it.
    fn project(&self, place: &Place) -> Option<PathBuf>;
    /// Asks the server off the main thread.
    fn ask_services(&self, place: &Place, call: ServicesCall, then: ServicesThen);
    /// Shows the settings of the services and models of `server`, none for this Mac's.
    fn show_services(&self, server: Option<&str>);
}

/// What a run leads to in its window.
pub trait OpenHost {
    /// Shows the tab the server knows as `tab`; whether `workspace` has it.
    fn show_tab(&self, workspace: WorkspaceId, tab: &str) -> bool;
    /// Shows the tab of the order `order`; whether it opened.
    fn show_order(&self, workspace: WorkspaceId, order: &str) -> bool;
    /// Opens the page `url` in the browser tab of `workspace`.
    fn show_page(&self, workspace: WorkspaceId, url: &str);
}

/// What the Automation panel needs of the app.
pub trait Host: ServerHost + ServicesHost + OpenHost {}

ide_ui_common::host_slot! {
    /// Makes `host` the app the Automation panel belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first Automation panel";
}

/// Why the agents of `place`, whose server `listed` its automations, use no connected services in a session.
pub(crate) fn no_services(place: &Place, listed: &AutomationList) -> Option<String> {
    let older = || t("Dieser Server ist zu alt dafür. Aktualisiere ihn.").to_owned();
    (host().refuses_services(place)).or_else(|| (!listed.sessions).then(older))
}

type Read = Box<dyn FnOnce(Result<Services, Explained>)>;

/// Reads what the server of `place` has connected, with the actions of the connections `looked`.
pub(crate) fn read_services(place: Place, looked: Vec<String>, then: Read) {
    let on = place.clone();
    let listed = move |answer| match answer {
        Ok(ServicesAnswer::List(list)) => {
            let next = place.clone();
            let modelled = move |answer| match answer {
                Ok(ServicesAnswer::Models(models)) => {
                    let services = Services {
                        connections: list.connections,
                        models: models.models,
                        actions: BTreeMap::new(),
                    };
                    look_on(next, looked, services, then);
                }
                Ok(_) => then(Err(unexpected())),
                Err(why) => then(Err(why)),
            };
            host().ask_services(&place, ServicesCall::Models {}, Box::new(modelled));
        }
        Ok(_) => then(Err(unexpected())),
        Err(why) => then(Err(why)),
    };
    host().ask_services(&on, ServicesCall::List {}, Box::new(listed));
}

pub(crate) fn unexpected() -> Explained {
    Explained(t("Der Server hat etwas anderes geantwortet als erwartet.").to_owned())
}

/// Looks at the connections `left` one after another; one that is gone or fails is left out.
fn look_on(place: Place, mut left: Vec<String>, mut services: Services, then: Read) {
    let Some(id) = left.pop() else {
        return then(Ok(services));
    };
    let next = place.clone();
    let looked = move |answer| {
        if let Ok(ServicesAnswer::Look(looked)) = answer {
            services.actions.insert(looked.listed.id, looked.actions);
        }
        look_on(next, left, services, then);
    };
    host().ask_services(&place, ServicesCall::Look { id }, Box::new(looked));
}

/// An id for a new automation or a run.
pub(crate) fn new_id() -> String {
    NSUUID::UUID().UUIDString().to_string()
}
