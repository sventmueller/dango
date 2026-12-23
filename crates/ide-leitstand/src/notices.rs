//! Notifications of orders (E175, I9): when one waits, failed, is ready for acceptance, spent its budget or was taken
//! over; the app's host posts them, none during self-tests (R12), and no number on the Dock icon (E72).

use ide_factory::effect::Notice;
use splat_i18n::t;

/// What the notification about `notice` says.
pub(super) fn body(notice: Notice) -> &'static str {
    match notice {
        Notice::Waiting => t("Der Auftrag wartet auf dich."),
        Notice::Failed => t("Eine Station des Auftrags ist gescheitert."),
        Notice::ReadyForAcceptance => t("Der Prüfbericht ist bereit zur Abnahme."),
        Notice::BudgetSpent => t("Das Budget ist aufgebraucht; der Auftrag pausiert."),
        Notice::Done => t("Der Auftrag ist übernommen."),
    }
}

/// What is shown for an order in lists of what runs: the question before quitting, the activity view.
pub(super) fn order_name(title: &str) -> String {
    splat_i18n::tf("Auftrag „{}“", &[title])
}
