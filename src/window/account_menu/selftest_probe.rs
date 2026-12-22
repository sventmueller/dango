//! Self-test hooks of the toolbar's account menu.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSMenu, NSMenuItem};

use super::{Harness, Kind, Pick};
use crate::agent_accounts;
use crate::window::WindowController;

/// The titles of the account menu of `controller` as it opens, the entries of its submenus after a `›`; every login's
/// usage counts as just read, so opening it asks no agent.
pub(crate) fn account_menu_titles(controller: &WindowController) -> Vec<String> {
    let accounts = &controller.ivars().accounts;
    let agents = accounts.ivars().cx.agent();
    for harness in Harness::ALL {
        for account in agent_accounts::all(harness).iter().filter(|a| a.kind == Kind::Login) {
            ide_ui_agent::learn_usage(agents, &account.usage_key(), None);
        }
    }
    let menu = NSMenu::new(controller.mtm());
    accounts.fill(&menu);
    titles(&menu, "")
}

fn titles(menu: &NSMenu, before: &str) -> Vec<String> {
    let mut all = Vec::new();
    for item in menu.itemArray().iter() {
        all.push(format!("{before}{}", item.title()));
        if let Some(submenu) = item.submenu() {
            all.extend(titles(&submenu, &format!("{} › ", item.title())));
        }
    }
    all
}

/// Picks the first account of the opened menu to run new sessions with; its title, if the menu lists one.
pub(crate) fn use_first_account(controller: &WindowController) -> Option<String> {
    let accounts = &controller.ivars().accounts;
    let menu = NSMenu::new(controller.mtm());
    accounts.fill(&menu);
    let item: Retained<NSMenuItem> = menu
        .itemArray()
        .iter()
        .find(|item| item.action() == Some(objc2::sel!(ideUseClaudeAccount:)))?;
    accounts.pick(&item, Pick::Use);
    Some(item.title().to_string())
}
