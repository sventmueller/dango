//! Who rewrites a passage (E572): the settings that name the model and keep the consent, and the question for that
//! consent.

use ide_core::settings::{Declared, Key, Sharing};
use ide_ui_common::alert::{Alert, Role, first};
use ide_writer::{ModelChoice, Purpose, Words};
use objc2::MainThreadOnly;
use objc2_app_kit::NSWindow;
use splat_i18n::{t, tf};

pub use ide_ui_git::message::source::Providers;

/// The settings this module declares, for the app's registry of every setting.
pub const SETTINGS: &[Declared] = &[MODEL.declared(), CONSENT.declared()];

/// The model the user chose for rewriting; `claude -p` when none is chosen.
pub const MODEL: Key<Option<ModelChoice>> = Key::user("rewriteModel", Sharing::Shared, || None);
pub use ide_writer::consent::REWRITING as CONSENT;
/// The middle model `claude` knows by this alias.
pub const CLAUDE_MODEL: &str = "sonnet";

/// An answer has room for the longest passage that is rewritten, `ide_writer::rewrite::LONGEST`.
const MAX_TOKENS: u64 = 16 * 1024;

pub(crate) const PURPOSE: Purpose = Purpose {
    model: MODEL,
    consent: CONSENT,
    system: ide_writer::rewrite::SYSTEM,
    max_tokens: MAX_TOKENS,
    claude_model: CLAUDE_MODEL,
    label: "rewrite",
    words,
};

fn words() -> Words {
    Words {
        provider_gone: t(
            "Den Anbieter zum Umschreiben gibt es nicht mehr. Wähle einen in den Einstellungen unter „Agenten“.",
        ),
        key_missing: t(
            "Der Anbieter zum Umschreiben braucht einen Schlüssel; trag ihn in den Einstellungen unter „Eigener Agent“ ein.",
        ),
        no_model: t(
            "Kein Modell zum Umschreiben: Wähle eines in den Einstellungen unter „Agenten“ oder installiere claude.",
        ),
    }
}

/// Takes back the consent of every provider.
pub fn revoke_all() {
    ide_ui_common::unsaved::kept("taking back the consent for rewriting", PURPOSE.revoke_all());
}

/// Asks once whether `provider` outside the Mac may get text to rewrite, naming what goes there (E101); `then` runs when
/// the user allows it.
pub(super) fn ask_consent(window: &NSWindow, provider: &str, then: impl FnOnce() + 'static) {
    Alert::new(window.mtm(), &tf("Text zum Umschreiben an {} senden?", &[provider]))
        .informative(&tf(
            "Zum Umschreiben gehen an {}: deine Anweisung, die Auswahl, bis zu 200 Zeilen davor und danach, die Sprache und der Pfad der Datei im Projekt. Mit jeder weiteren Anweisung gehen auch die bisherigen und der letzte Vorschlag dorthin. Vorher prüft gitleaks diesen Text auf Secrets; bei einem Fund geht nichts hinaus. Die Erlaubnis lässt sich in den Einstellungen unter „Agenten“ zurücknehmen.",
            &[provider],
        ))
        .button(t("Erlauben"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .sheet(window, move |response| {
            if first(response) {
                then();
            }
        });
}
