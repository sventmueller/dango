//! A file an answer links opens in the editor once the link is clicked: the short answer of the stand-in links the
//! project's `README.md`, which nothing in the `agent-actions` scenario opened before.

use std::path::PathBuf;

use ide_ui_agent::AgentKey;

use super::agent::{controller_of, tab_of};
use super::agent_actions::soon;
use super::check;

/// Clicks the link of the last answer once it shows and checks that the editor shows its file, then goes on with
/// `then`.
pub(super) fn link(root: PathBuf, key: AgentKey, then: impl FnOnce(PathBuf, AgentKey) + 'static) {
    let shown = move || {
        tab_of(key).is_some_and(|tab| {
            tab.timeline()
                .visible_summaries()
                .iter()
                .any(|card| card.contains("README.md"))
        })
    };
    soon("the answer that links a file shows", shown, move || {
        let readme = root.join("README.md");
        let open = || controller_of(&root).is_some_and(|c| crate::editor::editor_for(&c, &readme).is_some());
        let before = open();
        let clicked = tab_of(key).and_then(|tab| tab.timeline().click_link("README.md"));
        check(
            "a file an answer links opens in the editor",
            !before && open(),
            format!("open before {before}, clicked {clicked:?}"),
        );
        then(root, key);
    });
}
