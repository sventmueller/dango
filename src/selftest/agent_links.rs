//! A file an answer links opens in the editor once the link is clicked: the short answer of the stand-in links the
//! project's `README.md`, which nothing in the `agent-actions` scenario opened before.

use std::path::PathBuf;

use ide_ui_agent::AgentKey;

use super::agent::{controller_of, tab_of};
use super::agent_actions::{NAME, soon, stand_in};
use super::{check, give_up};
use crate::selftest::helpers::editor_in;

/// Clicks the link of the last answer once it shows and checks that the editor shows its file, then switches the sandbox.
pub(super) fn link(root: PathBuf, key: AgentKey) {
    let shown = move || {
        tab_of(key).is_some_and(|tab| {
            ide_ui_agent::probe::timeline(&tab)
                .visible_summaries()
                .iter()
                .any(|card| card.contains("README.md"))
        })
    };
    soon("the answer that links a file shows", shown, move || {
        let readme = root.join("README.md");
        let open = || controller_of(&root).is_some_and(|c| editor_in(&c, &readme).is_some());
        let before = open();
        let clicked = tab_of(key).and_then(|tab| ide_ui_agent::probe::timeline(&tab).click_link("README.md"));
        check(
            "a file an answer links opens in the editor",
            !before && open(),
            format!("open before {before}, clicked {clicked:?}"),
        );
        sandbox(root, key);
    });
}

/// The sandbox switch starts a resting session again with the sandbox on.
fn sandbox(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let _ = std::fs::remove_file(stand_in().dir.join("args.txt"));
    tab.toggle_sandbox();
    soon(
        "the session starts again with the sandbox",
        move || !stand_in().args().is_empty() && tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).is_live()),
        move || {
            let args = stand_in().args().join(" ");
            check(
                "switching the sandbox on restarts the resting session with it",
                args.contains("sandbox"),
                args,
            );
            super::agent_sessions::panel(root, key);
        },
    );
}
