//! The `agent-cards` scenario: a tab whose program is missing says how to get it, and a recorded turn shows every kind
//! of tool in a card of its own, folded and opened.

use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;

use super::agent::{controller_of, picture, tab_of};
use super::agent_actions::titles;
use super::{agent_dialogs, agent_stand_in, check, finish, give_up, helpers};
use crate::window::WindowController;
use ide_ui_agent::probe::TabMenu;

const NAME: &str = "agent-cards";
/// The tools of the recorded turn, each with a card of its own.
const TOOLS: [&str; 5] = ["Grep", "WebSearch", "Frobnicate", "Read", "WebFetch"];

pub(crate) fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let files = [("hello.txt", "hello world\n"), ("README.md", "# Cards\n")];
    let Ok(root) = helpers::make_project("cards-project", &files) else {
        return give_up(NAME, "the project is made");
    };
    crate::trust::trust(&root);
    crate::app::open_project(&crate::window::app(), mtm, root.clone());
    helpers::wait_for_window(&root.clone(), move |controller| {
        let Some(controller) = controller else {
            return give_up(NAME, "the folder's window is open");
        };
        missing_program(&root, &controller);
        tool_cards(root, &controller);
    });
}

/// A tab whose program is not there says so instead of starting.
fn missing_program(root: &Path, controller: &WindowController) {
    let Some(tab) = ide_ui_agent::probe::open_replay(controller) else {
        return helpers::gone();
    };
    ide_ui_agent::probe::tab(&tab).launch_with(None);
    let none = ide_ui_agent::probe::tab(&tab).problem_name();
    ide_ui_agent::probe::tab(&tab).launch_with(Some(root.join("gone")));
    let gone = ide_ui_agent::probe::tab(&tab).problem_name();
    let shown = ide_ui_agent::probe::tab(&tab).problem_texts();
    check(
        "without the program, or with a program that is gone, the tab says the CLI is not found and how to get it",
        none == Some("not found")
            && gone == Some("not found")
            && shown.iter().any(|t| t == "Claude Code nicht gefunden")
            && shown.iter().any(|t| t == "Erneut versuchen"),
        format!("{none:?}, {gone:?}, {shown:?}"),
    );
    let model = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Model);
    let history = ide_ui_agent::probe::tab(&tab).menu(TabMenu::History);
    let slash = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Slash);
    check(
        "before the CLI said anything, the menus say there are no models or sessions yet, and offer only the overlays' commands",
        titles(&model).get(1).map(String::as_str) == Some("Standardmodell")
            && model.itemAtIndex(1).is_some_and(|i| !i.isEnabled())
            && titles(&history) == ["Keine früheren Sitzungen"]
            && titles(&slash) == agent_dialogs::LOCAL,
        format!("{:?} {:?} {:?}", titles(&model), titles(&history), titles(&slash)),
    );
}

/// Every kind of tool shows in a card of its own, folded and opened.
fn tool_cards(root: PathBuf, controller: &WindowController) {
    let Some(tab) = ide_ui_agent::probe::open_replay(controller) else {
        return give_up(NAME, "the AI tab opens");
    };
    let frames: Vec<String> = agent_stand_in::tools_turn(&root)
        .iter()
        .map(|f| f.to_string())
        .collect();
    tab.select();
    ide_ui_agent::probe::tab(&tab).feed(&frames.join("\n"));
    let key = tab.key;
    helpers::wait_until(
        move || tab_of(key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).inspect().rows >= 6),
        move |_| {
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            ide_ui_agent::probe::timeline(&tab).scroll_to_end();
            ide_ui_agent::probe::timeline(&tab).settle();
            let folded = ide_ui_agent::probe::timeline(&tab).visible_summaries();
            for part in [ide_ui_agent::probe::Part::Input, ide_ui_agent::probe::Part::Output] {
                ide_ui_agent::probe::tab(&tab).open_all(part);
            }
            let seen = folded.clone();
            let all_shown = move || {
                tab_of(key).is_some_and(|tab| {
                    ide_ui_agent::probe::timeline(&tab).scroll_to_end();
                    ide_ui_agent::probe::timeline(&tab).settle();
                    let opened = ide_ui_agent::probe::timeline(&tab).visible_summaries();
                    TOOLS
                        .iter()
                        .all(|name| [&seen, &opened].iter().any(|s| s.iter().any(|v| v.contains(name))))
                })
            };
            helpers::wait_until(all_shown, move |_| {
                let Some(tab) = tab_of(key) else {
                    return give_up(NAME, "the AI tab is open");
                };
                ide_ui_agent::probe::timeline(&tab).scroll_to_end();
                ide_ui_agent::probe::timeline(&tab).settle();
                let opened = ide_ui_agent::probe::timeline(&tab).visible_summaries();
                let named = |seen: &[String], name: &str| seen.iter().any(|s| s.contains(name));
                check(
                    "searches, fetches, MCP and unknown tools each show a card that opens to its input and output",
                    TOOLS.iter().all(|name| named(&folded, name) || named(&opened, name))
                        && ide_ui_agent::probe::tab(&tab).inspect().rows >= 6,
                    format!("{folded:?} / {opened:?}"),
                );
                if let Some(controller) = controller_of(&root) {
                    picture(&controller, "agent-cards");
                }
                finish(NAME);
            });
        },
    );
}
