//! Which agents the menu of new tabs offers, as the switches of the agents' lines show and store it.

use ide_core::settings::Settings;
use ide_ui_agent::Agent;
use objc2::rc::Retained;
use objc2_app_kit::NSSwitch;

use crate::form;
use crate::keys::AGENTS_OFFERED;
use crate::model::agents::offering;

/// Whether new tabs offer the agent `id`, as the settings are now.
pub(super) fn offered(id: &str) -> bool {
    let chosen = Settings::load_user().get(&AGENTS_OFFERED).get(id).copied();
    chosen.unwrap_or_else(|| by_default(id))
}

fn by_default(id: &str) -> bool {
    Agent::of_thread(id).offered_by_default()
}

/// Stores whether new tabs offer the agent `id`; the menus follow through `settings::on_change`.
pub(super) fn toggled(id: &str, on: bool) {
    let mut settings = Settings::load_user();
    let offers = offering(settings.get(&AGENTS_OFFERED), id, on, by_default(id));
    ide_ui_common::unsaved::kept("settings", settings.set(&AGENTS_OFFERED, &offers));
}

pub(super) fn show(switches: &[(String, Retained<NSSwitch>)]) {
    for (id, switch) in switches {
        form::set_on(switch, offered(id));
    }
}
