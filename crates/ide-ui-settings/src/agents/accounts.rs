//! The agents tab's switch for several accounts per agent.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::NSView;
use splat_i18n::t;

use super::AgentsSettings;
use crate::form;
use ide_ui_common::util::{ns, set_action};

/// The switch for several accounts per agent (E238), with what it offers; its action goes to `target`.
pub(super) fn views(target: &AgentsSettings) -> [Retained<NSView>; 3] {
    let mtm = target.mtm();
    // SAFETY: The checkbox sends its action to this object, which answers it, set right below.
    let checkbox = unsafe {
        objc2_app_kit::NSButton::checkboxWithTitle_target_action(&ns(t("Mehrere Konten verwenden")), None, None, mtm)
    };
    set_action(&checkbox, target, sel!(ideAgentsAccountsToggled:));
    let on = ide_core::settings::Settings::load_user().get(crate::host::host().agent_accounts());
    checkbox.setState(if on {
        objc2_app_kit::NSControlStateValueOn
    } else {
        objc2_app_kit::NSControlStateValueOff
    });
    [
        form::heading(mtm, t("Konten")),
        checkbox.into_super().into_super(),
        form::note(
            mtm,
            t(
                "Zeigt in der Symbolleiste ein Kontomenü, mit dem du für Claude und Codex zwischen dem eigenen Login, weiteren Abos und API-Schlüsseln wechselst. Neue Threads laufen mit dem gewählten Konto.",
            ),
        ),
    ]
}

/// Keeps the switch's state, which `sender` shows.
pub(super) fn toggled(sender: Option<&AnyObject>) {
    let on = sender
        .and_then(|s| s.downcast_ref::<objc2_app_kit::NSButton>())
        .is_some_and(|b| b.state() == objc2_app_kit::NSControlStateValueOn);
    let key = crate::host::host().agent_accounts();
    if let Err(why) = ide_core::settings::Settings::load_user().set(key, &on) {
        eprintln!("agent accounts: {why}");
    }
}
