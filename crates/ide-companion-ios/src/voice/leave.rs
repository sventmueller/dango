//! Whether what may be private is read aloud in a conversation with the central agent (docs/phase-43.md, E633): the
//! text goes to OpenAI for that, a second provider, so the user is asked once and can change it in the settings.

use std::rc::Rc;

use objc2_foundation::{NSString, NSUserDefaults};
use objc2_ui_kit::{UIAlertActionStyle, UIView};
use splat_i18n::t;

use super::{Hub, present};
use crate::speech::realtime::Room;

const KEY: &str = "voice.hub-reads-private";

/// Whether the user decided already.
pub(super) fn is_decided() -> bool {
    let defaults = NSUserDefaults::standardUserDefaults();
    defaults.objectForKey(&NSString::from_str(KEY)).is_some()
}

/// Whether the user allowed it; not while they have not decided.
pub(crate) fn is_given() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(KEY))
}

pub(crate) fn set(given: bool) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(given, &NSString::from_str(KEY));
}

/// Asks over `from`, and begins the conversation with the key `secret` once the user chose.
pub(super) fn ask(hub: &Rc<Hub>, from: &UIView, secret: String) {
    let alert = hub.failure(
        t("Persönliches vorlesen?"),
        t(
            "Antworten der Zentrale können Inhalte aus deinen Nachrichten, Mails und Kalendern enthalten. Zum Vorlesen gehen sie an OpenAI. Du kannst das in den Einstellungen ändern.",
        ),
    );
    for (title, given) in [(t("Vorlesen"), true), (t("Nur am Bildschirm zeigen"), false)] {
        let (me, secret) = (Rc::downgrade(hub), secret.clone());
        let choice = hub.action(title, UIAlertActionStyle::Default, move || {
            set(given);
            if let Some(hub) = me.upgrade() {
                hub.begin(secret.clone(), Room::Hub);
            }
        });
        alert.addAction(&choice);
    }
    alert.addAction(&hub.action(t("Abbrechen"), UIAlertActionStyle::Cancel, || {}));
    present(from, &alert);
}
