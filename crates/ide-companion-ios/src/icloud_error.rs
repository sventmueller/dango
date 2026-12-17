//! What an iCloud error means for the user (E422): a wait CloudKit asks for, a full storage and a missing account are
//! named as such instead of as a request that was not taken.

use ide_cloud::{Cause, CloudError};
use splat_i18n::{t, tf};

/// Why iCloud did not take a request, in the user's words.
pub(crate) fn say(error: &CloudError) -> String {
    match error.cause() {
        Cause::Throttled {
            retry_after: Some(seconds),
        } => tf(
            "iCloud nimmt gerade keine Anfragen an. Neuer Versuch in {} s.",
            &[&seconds.ceil().max(1.0).to_string()],
        ),
        Cause::Throttled { retry_after: None } => t("iCloud nimmt gerade keine Anfragen an.").to_owned(),
        Cause::QuotaFull => t("Dein iCloud-Speicher ist voll.").to_owned(),
        Cause::NoAccount => t("Auf diesem iPhone ist kein iCloud-Konto verfügbar.").to_owned(),
        Cause::Offline => t("Keine Verbindung zu iCloud.").to_owned(),
        Cause::Other => tf("iCloud hat abgelehnt: {}", &[error.description()]),
    }
}

/// The fixed word the diagnostic log notes for `error`.
pub(crate) fn word(error: &CloudError) -> &'static str {
    match error.cause() {
        Cause::Throttled { .. } => "icloud-throttled",
        Cause::QuotaFull => "icloud-quota-full",
        Cause::NoAccount => "icloud-no-account",
        Cause::Offline => "icloud-offline",
        Cause::Other => "icloud-failed",
    }
}
