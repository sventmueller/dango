//! The agents tab's switch for several accounts per agent.

use ide_core::settings::Settings;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSSwitch, NSView};
use splat_i18n::t;

use super::AgentsSettings;
use crate::form::{self, Row};

/// The switch for several accounts per agent (E238), with what it offers; its action goes to `target`.
pub(super) fn views(target: &AgentsSettings) -> [Retained<NSView>; 2] {
    let mtm = target.mtm();
    let on = Settings::load_user().get(crate::host::host().agent_accounts());
    let switch = form::switch(mtm, target, sel!(ideAgentsAccountsToggled:), on);
    let row = Row::new(mtm, t("Mehrere Konten verwenden"), &switch).detail(
        mtm,
        t(
            "Zeigt in der Symbolleiste ein Kontomenü, mit dem du für Claude und Codex zwischen dem eigenen Login, weiteren Abos und API-Schlüsseln wechselst. Neue Threads laufen mit dem gewählten Konto.",
        ),
    );
    [form::heading(mtm, t("Konten")), form::grid(mtm, &[row])]
}

/// Keeps the switch's state, which `sender` shows; one that could not be kept goes back to the setting's.
pub(super) fn toggled(sender: Option<&AnyObject>) {
    let on = form::is_on(sender);
    let key = crate::host::host().agent_accounts();
    let written = Settings::load_user().set(key, &on);
    if !ide_ui_common::unsaved::kept("saving whether to use several accounts", written)
        && let Some(switch) = sender.and_then(|sender| sender.downcast_ref::<NSSwitch>())
    {
        form::set_on(switch, Settings::load_user().get(key));
    }
}
