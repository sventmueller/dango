//! The step of the `agent` scenario for the toolbar's account menu (E238).

use ide_session::accounts::Harness;
use splat_i18n::t;

use super::agent::NAME;
use super::check;
use crate::window::WindowController;

/// The account menu lists Claude's accounts with what adds, renames and switches them, and picking the own login keeps it the
/// one new sessions run with.
pub(super) fn run(controller: &WindowController) {
    let titles = crate::probe::account_menu_titles(controller);
    let own = crate::agent_accounts::active(Harness::Claude);
    check(
        "the account menu lists Claude's accounts with what adds and renames them",
        titles
            .iter()
            .any(|title| title == crate::agent_accounts::agent_name(Harness::Claude))
            && titles.iter().any(|t| t == &own.name)
            && titles.iter().any(|title| title == t("Claude-Abo anmelden …"))
            && titles.iter().any(|title| title == t("API-Schlüssel hinzufügen …"))
            && titles
                .iter()
                .any(|title| title == t("Abo am Limit automatisch wechseln"))
            && titles
                .iter()
                .any(|title| title == &format!("{} › {}", t("Umbenennen"), own.name)),
        format!("{NAME}: {titles:?}"),
    );
    let picked = crate::probe::use_first_account(controller);
    let active = crate::agent_accounts::active(Harness::Claude);
    check(
        "picking an account in the menu has new sessions run with it",
        picked.as_deref() == Some(active.name.as_str()),
        format!("{picked:?} → {}", active.name),
    );
}
