//! The step of the `agent` scenario for the toolbar's account menu (E238).

use ide_session::accounts::Harness;
use splat_i18n::t;

use super::agent::NAME;
use super::check;
use crate::window::WindowController;

/// The account menu lists Claude's accounts with what adds and renames them, and picking the own login keeps it the
/// one new sessions run with.
pub(super) fn run(controller: &WindowController) {
    let titles = crate::window::account_menu::opened(controller);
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
                .any(|title| title == &format!("{} › {}", t("Umbenennen"), own.name)),
        format!("{NAME}: {titles:?}"),
    );
    let picked = crate::window::account_menu::use_first(controller);
    let active = crate::agent_accounts::active(Harness::Claude);
    check(
        "picking an account in the menu has new sessions run with it",
        picked.as_deref() == Some(active.name.as_str()),
        format!("{picked:?} → {}", active.name),
    );
}
