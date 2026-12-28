//! Removing an agent the app installed, once the user agreed.

use std::rc::Rc;

use dispatch2::MainThreadBound;
use ide_acp::register::{self, PRESETS};
use ide_core::explain::Explained;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::util::main_on_run_loop;
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use splat_i18n::{t, tf};

use super::found::Found;
use super::register_window::refresh_register;
use super::{AgentsSettings, installs, states};
use crate::state::State;

/// The place of the agent at `n` of those installed from the registry, which count on after the presets.
pub(super) fn place_of_installed(n: usize) -> isize {
    isize::try_from(PRESETS.len() + n).unwrap_or(-1)
}

/// The id and the name of the agent whose button has the tag `place`.
pub(super) fn agent_at(place: usize, found: &Found) -> Option<(String, String)> {
    match PRESETS.get(place) {
        Some(preset) => Some((preset.id.to_string(), states::title(preset))),
        None => {
            let (id, name, _) = found.installed.get(place - PRESETS.len())?;
            Some((id.clone(), name.clone()))
        }
    }
}

/// The name of the agent `id` of the registry.
pub(super) fn name_of(id: &str) -> String {
    if let Some(preset) = register::preset(id) {
        return states::title(preset);
    }
    let register = ide_session::install::cached_register();
    let name = register.and_then(|(register, _)| register.entry(id).map(|entry| entry.name.clone()));
    name.unwrap_or_else(|| id.to_string())
}

fn confirmed(mtm: MainThreadMarker, name: &str) -> bool {
    first(
        Alert::new(mtm, &tf("{} deinstallieren?", &[name]))
            .informative(t(
                "Alle Versionen, die diese App installiert hat, werden gelöscht. Threads, die gerade darüber laufen, können abbrechen. Anmeldung und Einstellungen des Agenten bleiben erhalten.",
            ))
            .button(t("Deinstallieren"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain)
            .run_modal(),
    )
}

/// Removes the agent `id`, called `name`, after the user agreed, showing in the tab that it runs.
pub(super) fn remove(state: &Rc<State>, target: &AgentsSettings, id: &str, name: &str) {
    let mtm = target.mtm();
    let progress = &state.agent_registry.progress;
    if progress.borrow().contains_key(id) || !confirmed(mtm, name) {
        return;
    }
    progress
        .borrow_mut()
        .insert(id.to_string(), tf("{} wird deinstalliert …", &[name]));
    target.show(state);
    refresh_register(state, target);
    let shared = MainThreadBound::new((target.retain(), Rc::downgrade(state)), mtm);
    let (gone, called) = (id.to_string(), name.to_string());
    let started = ide_ui_common::util::spawn("acp-remove", move || {
        let result = installs().remove(&gone).map_err(|error| Explained(error.to_string()));
        main_on_run_loop(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let (tab, state) = shared.get(mtm);
            if let Some(state) = state.upgrade() {
                ended(&state, tab, &gone, &called, result);
            }
        });
    });
    if let Err(why) = started {
        ended(state, target, id, name, Err(why));
    }
}

/// The removal of `id` ended with `result`.
fn ended(state: &State, target: &AgentsSettings, id: &str, name: &str, result: Result<(), Explained>) {
    state.agent_registry.progress.borrow_mut().remove(id);
    if let Err(why) = result {
        Alert::new(target.mtm(), &tf("{} wurde nicht deinstalliert", &[name]))
            .informative(&why.0)
            .run_modal();
    }
    ide_ui_agent::agents_changed(&ide_ui_agent::state());
    target.changed(state);
    refresh_register(state, target);
}
