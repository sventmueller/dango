//! Notifications of orders (E175, I9): when one waits, failed, is ready for acceptance, spent its budget or was taken
//! over; none during self-tests (R12), and no number on the Dock icon (E72).

use std::path::Path;

use ide_factory::OrderId;
use ide_factory::effect::Notice;
use ide_ui_common::notify::{self, Message};
use splat_i18n::t;

use crate::context::AppContext;
use crate::window::workspaces;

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

/// Posts the notification about `notice` for the order `order` of `root` titled `title`, unless the user looks at the
/// order's tab.
pub(super) fn post(cx: &AppContext, root: &Path, order: &OrderId, title: String, notice: Notice) {
    let window = cx.windows().find(|window| window.project().as_deref() == Some(root));
    if let Some(window) = &window
        && !notify::app_in_background()
        && window.window().is_some_and(|window| window.isKeyWindow())
        && window.selected_tab().is_some()
        && window.selected_tab() == window.tab_with_key(&ide_ui_factory::order_tab_key(order))
    {
        return;
    }
    let workspace = window.map_or_else(
        || ide_workspaces::windows::title(None, Some(root), t("Ohne Ordner")),
        |window| workspaces::title_of(&window),
    );
    let message = Message {
        title: workspace,
        subtitle: title,
        body: body(notice).to_string(),
    };
    notify::post(&format!("order-{order}"), &message);
}
