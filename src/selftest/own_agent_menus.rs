//! The end of the `own-agent` scenario: the composer's menus of the own agent's tab, the endpoint's models and the
//! effort levels, the profile and the approval modes, as picking from them changes the pills.

use std::path::PathBuf;
use std::time::Duration;

use super::agent::tab_of;
use super::agent_actions::{index_of, titles};
use super::{check, finish, give_up, give_up_saying, helpers};
use ide_ui_agent::AgentKey;
use ide_ui_agent::probe::TabMenu;

const NAME: &str = "own-agent";

fn soon(what: &'static str, ready: impl Fn() -> bool + 'static, then: impl FnOnce() + 'static) {
    helpers::wait_within(Duration::from_secs(10), ready, move |ok| {
        if ok {
            then();
        } else {
            give_up_saying(NAME, what, "waited in vain");
        }
    });
}

/// Picks from the menus of the tab `key`, whose model is `model`, then ends the scenario.
pub(crate) fn run(_root: PathBuf, key: AgentKey, model: &'static str) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let slash = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Slash);
    check(
        "the own agent's slash menu offers compacting and the work view",
        titles(&slash) == ["/compact", "/tasks"],
        format!("{:?}", titles(&slash)),
    );
    let menu = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Model);
    let shown = titles(&menu);
    let at = |title: &str| index_of(&menu, title).and_then(|n| menu.itemAtIndex(n));
    check(
        "the model menu lists the endpoint's models, the one in use ticked, then the effort levels",
        at(model).is_some_and(|i| i.state() == objc2_app_kit::NSControlStateValueOn)
            && shown.iter().any(|t| t == "Denktiefe")
            && shown.iter().any(|t| t == "Wie der Anbieter")
            && shown.last().map(String::as_str) == Some("max"),
        format!("{shown:?}"),
    );
    if let Some(high) = index_of(&menu, "high") {
        menu.performActionForItemAtIndex(high);
    }
    let menu = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Model);
    if let Some(same) = index_of(&menu, model) {
        menu.performActionForItemAtIndex(same);
    }
    soon(
        "the effort reaches the pill",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).pills().0 == format!("{model} · high")),
        move || {
            check("a picked effort shows in the model pill", true, "");
            modes(key);
        },
    );
}

fn modes(key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let menu = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Mode);
    check(
        "the mode menu offers the profiles, then the approval modes",
        titles(&menu)
            == [
                "Nur fragen",
                "Schreiben",
                "",
                "Manuell",
                "Änderungen erlauben",
                "Alles erlauben",
            ],
        format!("{:?}", titles(&menu)),
    );
    menu.performActionForItemAtIndex(0);
    let asking = ide_ui_agent::probe::tab(&tab).pills().1;
    let menu = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Mode);
    let locked = (3..6).all(|n| menu.itemAtIndex(n).is_some_and(|i| !i.isEnabled()));
    menu.performActionForItemAtIndex(1);
    let menu = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Mode);
    menu.performActionForItemAtIndex(5);
    check(
        "asking only shows in the pill and locks the approval modes; writing again allows everything",
        asking == "Nur fragen" && locked && ide_ui_agent::probe::tab(&tab).pills().1 == "Alles erlauben",
        format!(
            "{asking}, locked {locked}, {}",
            ide_ui_agent::probe::tab(&tab).pills().1
        ),
    );
    finish(NAME);
}
